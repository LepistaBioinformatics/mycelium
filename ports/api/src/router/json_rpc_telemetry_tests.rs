//! What a `jsonRpc` decision leaves behind: span attributes, log lines and
//! counters. The global subscriber and meter can only be set once, so the
//! checks run alone in a child process of this test binary.

use super::{
    http_test_support::{api_config, fingerprint, memory_gate, PEER},
    json_rpc_test_support::{
        rpc_app, rpc_route, rpc_service, start_recording_downstream,
    },
};

use actix_web::{http::header, test::TestRequest};
use myc_core::domain::dtos::{
    rate_limit::rate_limit_mode::RateLimitMode, security_group::SecurityGroup,
};
use opentelemetry_sdk::metrics::{
    data::{AggregatedMetrics, MetricData},
    InMemoryMetricExporter, PeriodicReader, SdkMeterProvider,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fmt::Debug,
    sync::{Arc, Mutex},
};
use tracing::{
    field::{Field, Visit},
    span::{Attributes, Id, Record},
    Event, Level, Subscriber,
};
use tracing_subscriber::{layer::Context, prelude::*, Layer};

const CHILD: &str = "MYC_JSON_RPC_TELEMETRY_CHILD";
const POLICY_SPAN: &str = "enforce_json_rpc_policy";

type Fields = HashMap<String, String>;

#[derive(Default)]
struct Recorded {
    spans: HashMap<u64, Fields>,
    warnings: Vec<Fields>,
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Recorded>>);

impl Capture {
    fn take(&self) -> (Vec<Fields>, Vec<Fields>) {
        let mut recorded = self.0.lock().unwrap();
        let spans = recorded.spans.drain().map(|(_, fields)| fields);
        let spans = spans.collect();

        (spans, std::mem::take(&mut recorded.warnings))
    }
}

struct CollectInto<'a>(&'a mut Fields);

impl Visit for CollectInto<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_string(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0
            .insert(field.name().to_string(), format!("{value:?}"));
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_new_span(&self, attrs: &Attributes, id: &Id, _: Context<S>) {
        if attrs.metadata().name() != POLICY_SPAN {
            return;
        }
        let mut fields = Fields::new();
        attrs.record(&mut CollectInto(&mut fields));
        self.0.lock().unwrap().spans.insert(id.into_u64(), fields);
    }

    fn on_record(&self, id: &Id, values: &Record, _: Context<S>) {
        if let Some(fields) =
            self.0.lock().unwrap().spans.get_mut(&id.into_u64())
        {
            values.record(&mut CollectInto(fields));
        }
    }

    fn on_event(&self, event: &Event, _: Context<S>) {
        let metadata = event.metadata();
        if *metadata.level() != Level::WARN
            || !metadata.target().contains("json_rpc")
        {
            return;
        }
        let mut fields = Fields::new();
        event.record(&mut CollectInto(&mut fields));
        self.0.lock().unwrap().warnings.push(fields);
    }
}

fn post(body: String) -> TestRequest {
    TestRequest::post()
        .uri("/svc/rpc")
        .peer_addr(PEER.parse().unwrap())
        .insert_header((header::CONTENT_TYPE, "application/json"))
        .set_payload(body)
}

fn call(id: Value, method: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method })
}

/// The `json_rpc.decisions` series: labels and value.
fn decisions(exporter: &InMemoryMetricExporter) -> Vec<(Fields, u64)> {
    let exported = exporter.get_finished_metrics().unwrap();
    let last = exported.last().unwrap();
    let metric = last
        .scope_metrics()
        .flat_map(|scope| scope.metrics())
        .find(|metric| metric.name() == "json_rpc.decisions")
        .unwrap();
    let AggregatedMetrics::U64(MetricData::Sum(sum)) = metric.data() else {
        panic!("not a counter");
    };

    sum.data_points()
        .map(|point| {
            let labels = point
                .attributes()
                .map(|kv| (kv.key.to_string(), kv.value.to_string()))
                .collect();
            (labels, point.value())
        })
        .collect()
}

#[actix_web::test]
async fn telemetry_of_json_rpc_decisions() {
    if std::env::var_os(CHILD).is_none() {
        return run_alone();
    }
    let exporter = InMemoryMetricExporter::default();
    let provider = SdkMeterProvider::builder()
        .with_reader(PeriodicReader::builder(exporter.clone()).build())
        .build();
    opentelemetry::global::set_meter_provider(provider.clone());
    let capture = Capture::default();
    tracing::subscriber::set_global_default(
        tracing_subscriber::registry().with(capture.clone()),
    )
    .unwrap();

    let (port, _) = start_recording_downstream().await;
    let policy = json!({ "maxBatchSize": 1000, "methods": [
        { "method": "user.get" },
        { "method": "user.*" },
        { "method": "open.*" },
        { "method": "secret", "group": "authenticated" },
    ]});
    let route = rpc_route(SecurityGroup::Public, policy);
    let services = rpc_service(port, vec![route]);
    let app = rpc_app!(
        api_config(services.clone()),
        services,
        None,
        memory_gate(RateLimitMode::Enforce)
    );
    macro_rules! send {
        ($body:expr) => {{
            fingerprint(&app, post($body.to_string()).to_request()).await;
            capture.take()
        }};
    }

    // ? Span of a call matched exactly
    let (spans, warnings) = send!(call(json!(7), "user.get"));
    let span = &spans[0];
    assert_eq!(span["rpc.system.name"], "jsonrpc");
    assert_eq!(span["jsonrpc.protocol.version"], "2.0");
    assert_eq!(span["rpc.method"], "user.get");
    assert_eq!(span["jsonrpc.request.id"], "7");
    assert_eq!(span["myc.json_rpc.calls"], "1");
    assert_eq!(span["myc.json_rpc.rule"], "user.get");
    assert_eq!(span["myc.json_rpc.outcome"], "allowed");
    assert!(!span.contains_key("error.type"));
    assert!(warnings.is_empty());

    // ? A prefix match keeps the free name out of `rpc.method`
    let (spans, _) = send!(call(json!(1), "user.list"));
    assert_eq!(spans[0]["rpc.method"], "_OTHER");
    assert_eq!(spans[0]["rpc.method_original"], "user.list");
    assert_eq!(spans[0]["myc.json_rpc.rule"], "user.*");

    // ? A refused batch: one line, whatever its size
    let mut calls = vec![call(json!(0), "open.a"); 999];
    calls.push(call(json!("a\nb"), "nothing"));
    let (spans, warnings) = send!(Value::Array(calls));
    assert_eq!(spans[0]["myc.json_rpc.calls"], "1000");
    assert_eq!(spans[0]["myc.json_rpc.outcome"], "denied");
    assert_eq!(spans[0]["rpc.status_code"], "-32001");
    assert!(!spans[0].contains_key("rpc.method"));
    assert_eq!(warnings.len(), 1);

    let body = call(json!("a\nb"), "secret");
    let (_, warnings) = send!(body);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].values().all(|value| !value.contains('\n')));

    // ? A thousand names under one rule are one series
    let names = (0..1000).map(|n| call(json!(n), &format!("open.{n}")));
    send!(Value::Array(names.collect()));
    provider.force_flush().unwrap();
    let series = decisions(&exporter);
    let open: Vec<_> = series
        .iter()
        .filter(|(labels, _)| {
            labels["rule"] == "open.*" && labels["outcome"] == "allowed"
        })
        .collect();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].1, 1000);
    // 1 + 1 + 1000 + 1 + 1000 calls in all
    assert_eq!(series.iter().map(|(_, value)| value).sum::<u64>(), 2003);
}

/// Run this same test by itself, with the child marker set.
fn run_alone() {
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["telemetry_of_json_rpc_decisions", "--test-threads=1"])
        .env(CHILD, "1")
        .status()
        .unwrap();

    assert!(status.success());
}

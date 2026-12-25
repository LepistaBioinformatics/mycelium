use myc_core::domain::dtos::route::Route;
use mycelium_base::dtos::Parent;
use opentelemetry::{global, metrics::Counter, KeyValue};
use std::sync::LazyLock;

/// Built on the first JSON-RPC request, never otherwise.
static DECISIONS: LazyLock<Counter<u64>> = LazyLock::new(|| {
    global::meter("mycelium.json_rpc")
        .u64_counter("json_rpc.decisions")
        .build()
});

/// Count `calls` equal calls. Every label comes from the configuration, never from the
/// name the client sent.
pub(super) fn count_calls(
    route: &Route,
    rule: &str,
    outcome: &'static str,
    reason: &'static str,
    calls: u64,
) {
    let service = match &route.service {
        Parent::Record(service) => service.name.clone(),
        Parent::Id(id) => id.to_string(),
    };

    DECISIONS.add(
        calls,
        &[
            KeyValue::new("service", service),
            KeyValue::new("route", route.path.clone()),
            KeyValue::new("rule", rule.to_string()),
            KeyValue::new("outcome", outcome),
            KeyValue::new("reason", reason),
        ],
    );
}

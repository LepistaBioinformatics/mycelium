//! Regression: with no limit declared, the gateway answers exactly as it did
//! before rate limiting existed.
//!
//! The golden file was recorded from the build without the `rate-limit`
//! feature. Both builds must reproduce it. To record it again, run the test
//! of the build without the feature with `MYC_REGEN_GOLDEN=1`.

use super::http_test_support::*;
use crate::rate_limit::{McpLoopbackProof, RateLimitGate};
use actix_web::test::TestRequest;
use myc_core::domain::dtos::security_group::SecurityGroup;
use serde_json::{json, Value};
use std::path::PathBuf;

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/router/golden/no_limit_responses.json")
}

fn request(method: &str, path: &str, headers: &[(&str, &str)]) -> TestRequest {
    let mut req = match method {
        "POST" => TestRequest::post(),
        _ => TestRequest::get(),
    }
    .uri(path)
    .peer_addr(PEER.parse().unwrap());
    for (name, value) in headers {
        req = req.insert_header((*name, *value));
    }

    req
}

#[actix_web::test]
async fn a_gateway_without_limits_registers_no_rate_limit_metrics() {
    use crate::rate_limit::rate_limit_metrics::CONSTRUCTED;

    // Sanity: building a limiter does create metric instruments, so the
    // counter is able to see them.
    let before_limiter = CONSTRUCTED.with(|count| count.get());
    let _limited = memory_gate(myc_core::domain::dtos::rate_limit::rate_limit_mode::RateLimitMode::Enforce);
    assert!(CONSTRUCTED.with(|count| count.get()) > before_limiter);

    // The battery of a gateway without limits must not create any.
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, None)],
    )];
    let app = gateway_app!(
        services,
        RateLimitGate::disabled(),
        McpLoopbackProof::generate()
    );
    let before_battery = CONSTRUCTED.with(|count| count.get());
    for _ in 0..3 {
        fingerprint(&app, request("GET", "/svc/ok", &[]).to_request()).await;
    }
    assert_eq!(CONSTRUCTED.with(|count| count.get()), before_battery);
}

#[actix_web::test]
async fn responses_without_limits_match_the_golden_file() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![
            route("/ok", SecurityGroup::Public, None),
            route("/merged", SecurityGroup::Public, None),
            route("/flaky", SecurityGroup::Public, None),
            route("/protected", SecurityGroup::Protected, None),
        ],
    )];
    let app = gateway_app!(
        services,
        RateLimitGate::disabled(),
        McpLoopbackProof::generate()
    );

    let battery: [(&str, &str, &str, &[(&str, &str)]); 8] = [
        ("ok", "GET", "/svc/ok", &[]),
        ("merged", "GET", "/svc/merged", &[]),
        ("flaky", "GET", "/svc/flaky", &[]),
        ("method_refused", "POST", "/svc/ok", &[]),
        ("unknown_service", "GET", "/nope/ok", &[]),
        ("protected_without_token", "GET", "/svc/protected", &[]),
        (
            "forwarded_for",
            "GET",
            "/svc/ok",
            &[("x-forwarded-for", "10.1.1.1")],
        ),
        (
            "internal_headers_from_a_remote_peer",
            "GET",
            "/svc/ok",
            &[
                ("x-mycelium-rate-limit-client-ip", "10.9.9.9"),
                ("x-mycelium-rate-limit-proof", "00"),
            ],
        ),
    ];

    let mut recorded = Vec::new();
    for (label, method, path, headers) in battery {
        let (status, body, headers) =
            fingerprint(&app, request(method, path, headers).to_request())
                .await;
        recorded.push(json!({
            "label": label,
            "status": status.as_u16(),
            "body": String::from_utf8_lossy(&body),
            "headers": headers
                .iter()
                .map(|(name, value)| json!([name, String::from_utf8_lossy(value)]))
                .collect::<Vec<Value>>(),
        }));
    }
    let recorded = Value::Array(recorded);

    if std::env::var("MYC_REGEN_GOLDEN").is_ok() {
        std::fs::create_dir_all(golden_path().parent().unwrap()).unwrap();
        std::fs::write(
            golden_path(),
            serde_json::to_string_pretty(&recorded).unwrap(),
        )
        .unwrap();
        return;
    }

    let golden: Value =
        serde_json::from_str(&std::fs::read_to_string(golden_path()).unwrap())
            .unwrap();
    assert_eq!(recorded, golden);
}

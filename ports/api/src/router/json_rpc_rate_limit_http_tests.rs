//! The rate limit of `jsonRpc` routes: each call spends one unit, and only
//! requests the policy lets through spend anything.

use super::{
    http_test_support::{
        api_config_with_rate_limit, gate_over, memory_gate, send, DownStore,
        PEER,
    },
    json_rpc_test_support::{
        rpc_app, rpc_route, rpc_service, start_recording_downstream, EMAIL,
    },
};
use crate::middleware::interactive_credential_test_fixtures::internal_bearer;

use actix_web::{
    http::{header, StatusCode},
    test::{self, TestRequest},
};
use myc_core::domain::dtos::{
    rate_limit::rate_limit_mode::{RateLimitFailureMode, RateLimitMode},
    security_group::SecurityGroup,
};
use myc_http_tools::Profile;
use serde_json::{json, Value};
use std::sync::Arc;

fn post(body: String) -> TestRequest {
    TestRequest::post()
        .uri("/svc/rpc")
        .peer_addr(PEER.parse().unwrap())
        .insert_header((header::CONTENT_TYPE, "application/json"))
        .set_payload(body)
}

fn calls(count: usize) -> String {
    calls_to("ping", count)
}

fn calls_to(method: &str, count: usize) -> String {
    let calls: Vec<Value> = (0..count)
        .map(|id| json!({ "jsonrpc": "2.0", "id": id, "method": method }))
        .collect();

    Value::Array(calls).to_string()
}

/// `POST /svc/rpc`, ten calls a day for the whole route unless `$burst` says
/// otherwise. The caller signs in as a user with an empty profile.
macro_rules! limited_gateway {
    ($gate:expr) => {
        limited_gateway!($gate, 10, json!({}))
    };
    ($gate:expr, $burst:expr, $rate_limit:expr) => {{
        let (port, downstream) = start_recording_downstream().await;
        let policy = json!({ "maxBodyBytes": 65_536, "methods": [
            { "method": "ping" },
            { "method": "whoami", "group": "authenticated" },
            { "method": "notes", "group": "protected" },
            {
                "method": "admin",
                "group": { "protectedByRoles": [{ "name": "admin" }] }
            },
        ]});
        let mut route = rpc_route(SecurityGroup::Public, policy);
        route.rate_limit = serde_json::from_value(json!({
            "requests": $burst, "periodSecs": 86_400, "burst": $burst
        }))
        .unwrap();
        let services = rpc_service(port, vec![route]);
        let config = api_config_with_rate_limit(services.clone(), $rate_limit);
        let app =
            rpc_app!(config, services, Some(&Profile::default()), $gate);
        (app, downstream)
    }};
}

macro_rules! status {
    ($app:expr, $body:expr) => {
        send(&$app, post($body).to_request()).await.0
    };
}

#[actix_web::test]
async fn each_call_of_a_batch_spends_one_unit() {
    let (app, downstream) =
        limited_gateway!(memory_gate(RateLimitMode::Enforce));

    assert_eq!(status!(app, calls(5)), StatusCode::OK);
    assert_eq!(status!(app, calls(5)), StatusCode::OK);
    assert_eq!(status!(app, calls(1)), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(downstream.requests().len(), 2);
}

#[actix_web::test]
async fn a_429_answers_every_call_and_keeps_the_quota_headers() {
    let (app, _) = limited_gateway!(memory_gate(RateLimitMode::Enforce));
    assert_eq!(status!(app, calls(10)), StatusCode::OK);

    let response =
        test::try_call_service(&app, post(calls(2)).to_request()).await;
    let response = response.unwrap();

    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
    assert!(response.headers().contains_key("ratelimit"));
    let body: Value = test::read_body_json(response).await;
    let codes: Vec<_> = body
        .as_array()
        .unwrap()
        .iter()
        .map(|answer| answer["error"]["code"].as_i64())
        .collect();
    assert_eq!(codes, [Some(-32029), Some(-32029)]);
}

/// Each refusal, for an anonymous caller and for one who signed in.
#[actix_web::test]
async fn refused_requests_spend_nothing() {
    let (app, downstream) =
        limited_gateway!(memory_gate(RateLimitMode::Enforce));
    let bearer = format!("Bearer {}", internal_bearer(EMAIL));
    let signed_in = |body: String| {
        post(body).insert_header((header::AUTHORIZATION, bearer.clone()))
    };
    let call = |method: &str| {
        json!({ "jsonrpc": "2.0", "id": 1, "method": method }).to_string()
    };
    let refused = [
        (post("{nope".into()), StatusCode::BAD_REQUEST),
        (post(call("whoami")), StatusCode::UNAUTHORIZED),
        (signed_in(call("admin")), StatusCode::FORBIDDEN),
        (signed_in(call("unknown")), StatusCode::NOT_FOUND),
        (post(" ".repeat(65_537)), StatusCode::PAYLOAD_TOO_LARGE),
    ];

    for (request, expected) in refused {
        assert_eq!(send(&app, request.to_request()).await.0, expected);
    }
    assert!(downstream.requests().is_empty());

    // The quota of each caller is still whole.
    assert_eq!(status!(app, calls(10)), StatusCode::OK);
    let whole = signed_in(calls_to("notes", 10)).to_request();
    assert_eq!(send(&app, whole).await.0, StatusCode::OK);
}

#[actix_web::test]
async fn a_batch_spends_what_its_calls_would_alone() {
    let gate = || memory_gate(RateLimitMode::Enforce);
    let (batched, _) = limited_gateway!(gate(), 60, json!({}));
    let (single, _) = limited_gateway!(gate(), 60, json!({}));

    assert_eq!(status!(batched, calls(50)), StatusCode::OK);
    for _ in 0..50 {
        assert_eq!(status!(single, calls(1)), StatusCode::OK);
    }

    assert_eq!(status!(batched, calls(11)), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(status!(single, calls(11)), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(status!(batched, calls(10)), StatusCode::OK);
    assert_eq!(status!(single, calls(10)), StatusCode::OK);
}

/// It runs before the body is read, so it cannot know the calls.
#[actix_web::test]
async fn the_client_ip_barrier_counts_a_batch_once() {
    let limits = json!({
        "perClientIp": { "requests": 2, "periodSecs": 86_400 }
    });
    let (app, _) =
        limited_gateway!(memory_gate(RateLimitMode::Enforce), 60, limits);

    assert_eq!(status!(app, calls(20)), StatusCode::OK);
    assert_eq!(status!(app, calls(20)), StatusCode::OK);
    assert_eq!(status!(app, calls(1)), StatusCode::TOO_MANY_REQUESTS);
}

#[actix_web::test]
async fn an_open_limiter_without_backend_still_counts_every_call() {
    let gate = gate_over(
        Arc::new(DownStore),
        RateLimitMode::Enforce,
        RateLimitFailureMode::Open,
    );
    let (app, _) = limited_gateway!(gate);

    assert_eq!(status!(app, calls(6)), StatusCode::OK);
    assert_eq!(status!(app, calls(6)), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(status!(app, calls(4)), StatusCode::OK);
}

#[actix_web::test]
async fn a_closed_limiter_without_backend_answers_in_json_rpc() {
    let gate = gate_over(
        Arc::new(DownStore),
        RateLimitMode::Enforce,
        RateLimitFailureMode::Closed,
    );
    let (app, _) = limited_gateway!(gate);

    let response =
        test::try_call_service(&app, post(calls(1)).to_request()).await;
    let response = response.unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = test::read_body_json(response).await;
    assert_eq!(body[0]["error"]["code"], -32030);
}

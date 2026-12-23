//! HTTP-level tests of the rate limit steps, through the real router.
//!
//! Compiled only with the `rate-limit` feature: without it there is no
//! limiter to test.

use super::http_test_support::gateway_app_with_config;
use super::http_test_support::*;
use crate::rate_limit::{rate_limit_fixtures::policy, McpLoopbackProof};
use actix_web::{
    http::StatusCode,
    test::{self, TestRequest},
};
use myc_core::domain::dtos::{
    rate_limit::{
        rate_limit_mode::{RateLimitFailureMode, RateLimitMode},
        route_rate_limit::RouteRateLimit,
    },
    route_retry_policy::RouteRetryPolicy,
    security_group::SecurityGroup,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[actix_web::test]
async fn the_call_over_the_route_limit_gets_429_with_retry_after() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, limit_per_minute(2))],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (first, first_headers) = send(&app, get("/svc/ok").to_request()).await;
    let (second, _) = send(&app, get("/svc/ok").to_request()).await;
    let (third, third_headers) = send(&app, get("/svc/ok").to_request()).await;

    assert_eq!(first, StatusCode::OK);
    assert!(first_headers.contains_key("ratelimit-policy"));
    assert_eq!(second, StatusCode::OK);
    assert_eq!(third, StatusCode::TOO_MANY_REQUESTS);
    let retry: u64 = third_headers
        .get("retry-after")
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(retry >= 1);
}

#[actix_web::test]
async fn a_downstream_503_retried_by_the_gateway_spends_one_unit() {
    let (port, hits) = start_downstream().await;
    let mut flaky = route("/flaky", SecurityGroup::Public, limit_per_minute(1));
    flaky.retry = Some(RouteRetryPolicy {
        max_attempts: 3,
        base_delay_ms: 1,
        max_delay_ms: 2,
        retry_on_status: vec![503],
        retry_non_idempotent: false,
    });
    let services = vec![service(port, vec![flaky])];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (first, _) = send(&app, get("/svc/flaky").to_request()).await;
    let (second, _) = send(&app, get("/svc/flaky").to_request()).await;

    assert_eq!(hits.flaky.load(Ordering::SeqCst), 3);
    assert_eq!(first, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(second, StatusCode::TOO_MANY_REQUESTS);
}

#[actix_web::test]
async fn forged_forwarded_for_from_an_untrusted_peer_does_not_change_the_bucket(
) {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, limit_per_minute(1))],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (first, _) = send(
        &app,
        get("/svc/ok")
            .insert_header(("x-forwarded-for", "10.1.1.1"))
            .to_request(),
    )
    .await;
    let (second, _) = send(
        &app,
        get("/svc/ok")
            .insert_header(("x-forwarded-for", "10.2.2.2"))
            .to_request(),
    )
    .await;

    assert_eq!(first, StatusCode::OK);
    assert_eq!(second, StatusCode::TOO_MANY_REQUESTS);
}

#[actix_web::test]
async fn refusals_before_the_route_step_spend_no_route_budget() {
    // A method the route does not accept is refused before the rate limit
    // step (which runs after the security group), so it spends nothing.
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, limit_per_minute(1))],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (refused_once, _) = send(
        &app,
        TestRequest::post()
            .uri("/svc/ok")
            .peer_addr(PEER.parse().unwrap())
            .to_request(),
    )
    .await;
    let (refused_twice, _) = send(
        &app,
        TestRequest::post()
            .uri("/svc/ok")
            .peer_addr(PEER.parse().unwrap())
            .to_request(),
    )
    .await;
    let (allowed, _) = send(&app, get("/svc/ok").to_request()).await;

    assert_eq!(refused_once, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(refused_twice, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(allowed, StatusCode::OK);
}

#[actix_web::test]
async fn a_protected_route_without_a_token_is_401_and_spends_no_budget() {
    // The security group refuses before the rate limit step, so the route
    // budget is not spent: two 401s, never a 429.
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route(
            "/protected",
            SecurityGroup::Protected,
            limit_per_minute(1),
        )],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (first, _) = send(&app, get("/svc/protected").to_request()).await;
    let (second, _) = send(&app, get("/svc/protected").to_request()).await;

    assert_eq!(first, StatusCode::UNAUTHORIZED);
    assert_eq!(second, StatusCode::UNAUTHORIZED);
}

#[actix_web::test]
async fn closed_failure_mode_answers_503_and_never_reaches_the_downstream() {
    let (port, hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, limit_per_minute(5))],
    )];
    let gate = gate_over(
        Arc::new(DownStore),
        RateLimitMode::Enforce,
        RateLimitFailureMode::Closed,
    );
    let app = gateway_app!(services, gate, McpLoopbackProof::generate());

    let (status, _) = send(&app, get("/svc/ok").to_request()).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(hits.total.load(Ordering::SeqCst), 0);
}

#[actix_web::test]
async fn internal_loopback_headers_never_reach_the_downstream() {
    let (port, _hits) = start_downstream().await;
    let proof = McpLoopbackProof::generate();
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, None)],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        proof.clone()
    );

    // From a remote peer, even with a proof of its own: never attested.
    let (status, headers) = send(
        &app,
        get("/svc/ok")
            .insert_header(("x-mycelium-rate-limit-client-ip", "10.9.9.9"))
            .insert_header((
                "x-mycelium-rate-limit-proof",
                proof.header_value(),
            ))
            .to_request(),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(!headers.contains_key("x-saw-internal"));
}

#[actix_web::test]
async fn the_downstream_ratelimit_header_is_kept_next_to_the_gateway_one() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route(
            "/merged",
            SecurityGroup::Public,
            limit_per_minute(10),
        )],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (status, headers) = send(&app, get("/svc/merged").to_request()).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get_all("ratelimit").count(), 2);
    assert!(headers.contains_key("ratelimit-policy"));
}

#[actix_web::test]
async fn shadow_mode_never_refuses() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, limit_per_minute(1))],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Shadow),
        McpLoopbackProof::generate()
    );

    for _ in 0..4 {
        let (status, headers) = send(&app, get("/svc/ok").to_request()).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!headers.contains_key("ratelimit-policy"));
    }
}

#[actix_web::test]
async fn the_client_ip_barrier_refuses_before_routing() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, None)],
    )];
    let config = api_config_with_rate_limit(
        services.clone(),
        serde_json::json!({ "perClientIp": { "requests": 2, "periodSecs": 60 } }),
    );
    let app = gateway_app_with_config!(
        config,
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (first, _) = send(&app, get("/svc/ok").to_request()).await;
    let (second, _) = send(&app, get("/svc/ok").to_request()).await;
    let (third, _) = send(&app, get("/svc/ok").to_request()).await;

    assert_eq!(first, StatusCode::OK);
    assert_eq!(second, StatusCode::OK);
    assert_eq!(third, StatusCode::TOO_MANY_REQUESTS);
}

#[actix_web::test]
async fn a_401_spends_the_client_ip_barrier() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![
            route("/protected", SecurityGroup::Protected, None),
            route("/ok", SecurityGroup::Public, None),
        ],
    )];
    let config = api_config_with_rate_limit(
        services.clone(),
        serde_json::json!({ "perClientIp": { "requests": 2, "periodSecs": 60 } }),
    );
    let app = gateway_app_with_config!(
        config,
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    let (first, _) = send(&app, get("/svc/protected").to_request()).await;
    let (second, _) = send(&app, get("/svc/protected").to_request()).await;
    let (third, _) = send(&app, get("/svc/ok").to_request()).await;

    assert_eq!(first, StatusCode::UNAUTHORIZED);
    assert_eq!(second, StatusCode::UNAUTHORIZED);
    assert_eq!(third, StatusCode::TOO_MANY_REQUESTS);
}

#[actix_web::test]
async fn an_unlimited_route_stays_out_of_its_service_budget() {
    let (port, _hits) = start_downstream().await;
    let mut svc = service(
        port,
        vec![route(
            "/ok",
            SecurityGroup::Public,
            Some(RouteRateLimit::Unlimited),
        )],
    );
    svc.rate_limit = Some(policy(1, 1));
    let services = vec![svc];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );

    for _ in 0..3 {
        let (status, _) = send(&app, get("/svc/ok").to_request()).await;
        assert_eq!(status, StatusCode::OK);
    }
}

#[actix_web::test]
async fn open_mode_with_a_broken_store_limits_locally() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, limit_per_minute(1))],
    )];
    let gate = gate_over(
        Arc::new(DownStore),
        RateLimitMode::Enforce,
        RateLimitFailureMode::Open,
    );
    let app = gateway_app!(services, gate, McpLoopbackProof::generate());

    let (first, _) = send(&app, get("/svc/ok").to_request()).await;
    let (second, _) = send(&app, get("/svc/ok").to_request()).await;

    assert_eq!(first, StatusCode::OK);
    assert_eq!(second, StatusCode::TOO_MANY_REQUESTS);
}

#[actix_web::test]
async fn the_429_body_carries_the_native_code() {
    let (port, _hits) = start_downstream().await;
    let services = vec![service(
        port,
        vec![route("/ok", SecurityGroup::Public, limit_per_minute(1))],
    )];
    let app = gateway_app!(
        services,
        memory_gate(RateLimitMode::Enforce),
        McpLoopbackProof::generate()
    );
    let _ = send(&app, get("/svc/ok").to_request()).await;

    let refused =
        test::try_call_service(&app, get("/svc/ok").to_request()).await;
    let body = match refused {
        Ok(response) => test::read_body(response).await,
        Err(err) => actix_web::body::to_bytes(err.error_response().into_body())
            .await
            .unwrap(),
    };

    assert!(String::from_utf8_lossy(&body).contains("\"code\":\"MYC00046\""));
}

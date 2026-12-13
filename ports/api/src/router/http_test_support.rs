//! Shared fixtures of the router HTTP tests: a downstream server, an
//! in-memory catalog, the gateway app built with `gateway_app!`, and a
//! response fingerprint. Used by the rate limit tests and the regression.
//! HTTP-level tests of the rate limit steps, through the real router.
//!
//! Each test starts a downstream server on a free port, mounts the gateway
//! router over an in-memory service catalog, and sends requests through
//! `actix_web::test`. The limiter uses the in-memory store unless a test
//! needs a failing one.

// The rate limit helpers are compiled only with the feature; their imports
// are then unused in the build without it.
#![cfg_attr(not(feature = "rate-limit"), allow(unused_imports))]

use crate::{
    models::api_config::ApiConfig,
    rate_limit::resilient_rate_limit_store::ResilientRateLimitStore,
    rate_limit::{rate_limit_fixtures::policy, RateLimitGate, RateLimiter},
};

use actix_web::{
    body::MessageBody,
    dev::{Service, ServiceResponse},
    http::{header::HeaderMap, StatusCode},
    test::{self, TestRequest},
    web, App, HttpRequest, HttpResponse, HttpServer,
};
use async_trait::async_trait;
use myc_core::domain::{
    dtos::{
        health_check_info::HealthStatus,
        http::{HttpMethod, Protocol},
        rate_limit::{
            backend_timeout::BackendTimeout,
            consume_outcome::ConsumeOutcome,
            consume_request::ConsumeRequest,
            rate_limit_key_prefix::RateLimitKeyPrefix,
            rate_limit_keying::RateLimitKeying,
            rate_limit_mode::{
                RateLimitFailureMode, RateLimitHeadersMode, RateLimitMode,
            },
            rate_limit_resilience::RateLimitResilience,
            route_rate_limit::RouteRateLimit,
            subject_hashing_key::SubjectHashingKey,
        },
        route::Route,
        security_group::SecurityGroup,
        service::{Service as ServiceDto, ServiceHost},
    },
    entities::RateLimitStore,
};
use myc_mem_db::repositories::{
    MemDbAppModule, MemDbPoolProvider, MemDbPoolProviderParameters,
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use uuid::Uuid;

pub(super) const PEER: &str = "198.51.100.9:4000";

/// Counts what the downstream service received.
#[derive(Clone, Default)]
pub(super) struct Hits {
    pub(super) total: Arc<AtomicUsize>,
    pub(super) flaky: Arc<AtomicUsize>,
}

/// Answers `/ok`, `/flaky` (503) and `/merged` (its own `RateLimit`). It also
/// reports whether any internal `x-mycelium-rate-limit-*` header got through.
pub(super) async fn downstream(
    hits: web::Data<Hits>,
    req: HttpRequest,
) -> HttpResponse {
    hits.total.fetch_add(1, Ordering::SeqCst);
    let leaked = req
        .headers()
        .keys()
        .any(|name| name.as_str().starts_with("x-mycelium-rate-limit"));
    let mut response = match req.path() {
        "/flaky" => {
            hits.flaky.fetch_add(1, Ordering::SeqCst);
            HttpResponse::ServiceUnavailable().finish()
        }
        "/merged" => HttpResponse::Ok()
            .insert_header(("ratelimit", "\"downstream\";r=5"))
            .finish(),
        _ => HttpResponse::Ok().finish(),
    };
    if leaked {
        response.headers_mut().insert(
            actix_web::http::header::HeaderName::from_static("x-saw-internal"),
            actix_web::http::header::HeaderValue::from_static("yes"),
        );
    }
    response
}

pub(super) async fn start_downstream() -> (u16, Hits) {
    let hits = Hits::default();
    let shared = hits.clone();
    let server = HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(shared.clone()))
            .default_service(web::to(downstream))
    })
    .workers(1)
    .bind(("127.0.0.1", 0))
    .unwrap();
    let port = server.addrs()[0].port();
    tokio::spawn(server.run());

    (port, hits)
}

pub(super) fn service(port: u16, routes: Vec<Route>) -> ServiceDto {
    ServiceDto {
        id: Uuid::new_v4(),
        name: "svc".into(),
        host: ServiceHost::Host(format!("127.0.0.1:{port}")),
        protocol: Protocol::Http,
        routes,
        health_status: HealthStatus::Unknown,
        health_check_path: "/health".into(),
        rate_limit: None,
        discoverable: None,
        service_type: None,
        is_context_api: None,
        capabilities: None,
        description: None,
        openapi_path: None,
        secrets: None,
        allowed_sources: None,
        proxy_address: None,
        notifications: None,
    }
}

pub(super) fn route(
    path: &str,
    group: SecurityGroup,
    limit: Option<RouteRateLimit>,
) -> Route {
    let mut route = Route::new(
        None,
        service(0, vec![]),
        group,
        vec![HttpMethod::Get],
        path.into(),
        None,
        None,
        None,
        None,
    );
    route.rate_limit = limit;
    route
}

#[cfg(feature = "rate-limit")]
/// Like `api_config`, with the `[api.rateLimit]` section given as JSON.
pub(super) fn api_config_with_rate_limit(
    services: Vec<ServiceDto>,
    rate_limit: serde_json::Value,
) -> ApiConfig {
    let mut api: ApiConfig = serde_json::from_value(serde_json::json!({
        "logging": {},
        "rateLimit": rate_limit,
    }))
    .unwrap();
    api.services = services;
    api
}

pub(super) fn api_config(services: Vec<ServiceDto>) -> ApiConfig {
    let mut api: ApiConfig =
        serde_json::from_value(serde_json::json!({ "logging": {} })).unwrap();
    api.services = services;
    api
}

pub(super) fn mem_module(services: Vec<ServiceDto>) -> MemDbAppModule {
    MemDbAppModule::builder()
        .with_component_parameters::<MemDbPoolProvider>(
            MemDbPoolProviderParameters {
                services_db: Arc::new(Mutex::new(services)),
                callbacks_db: Arc::new(Mutex::new(vec![])),
                engines: Arc::new(Mutex::new(vec![])),
                mode: Arc::new(Mutex::new(Default::default())),
            },
        )
        .build()
}

pub(super) fn gate_over(
    store: Arc<dyn RateLimitStore>,
    mode: RateLimitMode,
    failure_mode: RateLimitFailureMode,
) -> RateLimitGate {
    let resilience = RateLimitResilience {
        failure_mode,
        backend_timeout: BackendTimeout::default(),
    };
    RateLimitGate::enabled(RateLimiter::new(
        mode,
        RateLimitKeying {
            key_prefix: RateLimitKeyPrefix::default(),
            ..RateLimitKeying::default()
        },
        RateLimitHeadersMode::Draft,
        SubjectHashingKey::new(1, [5; 32]),
        ResilientRateLimitStore::new(store, &resilience),
    ))
}

pub(super) fn memory_gate(mode: RateLimitMode) -> RateLimitGate {
    gate_over(
        Arc::new(myc_mem_db::rate_limit::MemoryRateLimitStore::new()),
        mode,
        RateLimitFailureMode::Open,
    )
}

#[cfg(feature = "rate-limit")]
/// Every call fails, as a store that is down does.
pub(super) struct DownStore;

#[cfg(feature = "rate-limit")]
#[async_trait]
impl RateLimitStore for DownStore {
    async fn consume(
        &self,
        _: &ConsumeRequest,
    ) -> Result<ConsumeOutcome, MappedErrors> {
        Err(fetching_err("store is down"))
    }

    fn backend_name(&self) -> &'static str {
        "down"
    }
}

#[cfg(feature = "rate-limit")]
pub(super) async fn send<S, R, B>(app: &S, req: R) -> (StatusCode, HeaderMap)
where
    S: Service<R, Response = ServiceResponse<B>, Error = actix_web::Error>,
    B: MessageBody,
{
    match test::try_call_service(app, req).await {
        Ok(response) => (response.status(), response.headers().clone()),
        Err(err) => {
            let response = err.error_response();
            (response.status(), response.headers().clone())
        }
    }
}

#[cfg(feature = "rate-limit")]
pub(super) fn get(path: &str) -> TestRequest {
    TestRequest::get()
        .uri(path)
        .peer_addr(PEER.parse().unwrap())
}

macro_rules! gateway_app {
    ($services:expr, $gate:expr, $proof:expr) => {{
        let config =
            $crate::router::http_test_support::api_config($services.clone());
        actix_web::test::init_service(
            actix_web::App::new()
                .app_data(actix_web::web::Data::new(awc::Client::default()))
                .app_data(actix_web::web::Data::new(config))
                .app_data(actix_web::web::Data::new(
                    $crate::router::http_test_support::mem_module($services),
                ))
                .app_data(actix_web::web::Data::new(
                    myc_http_tools::models::ProfileSigningState::Disabled,
                ))
                .app_data(actix_web::web::Data::new(
                    $crate::router::http_test_support::auth_config(),
                ))
                .app_data(actix_web::web::Data::new($gate))
                .app_data(actix_web::web::Data::new($proof))
                .default_service(actix_web::web::to(
                    $crate::router::route_request,
                )),
        )
        .await
    }};
}

/// No identity provider configured: a token cannot be verified, so the
/// protected routes refuse it.
pub(super) fn auth_config() -> myc_http_tools::models::auth_config::AuthConfig {
    serde_json::from_value(serde_json::json!({})).unwrap()
}

#[cfg(feature = "rate-limit")]
pub(super) fn limit_per_minute(requests: u32) -> Option<RouteRateLimit> {
    Some(RouteRateLimit::Limited(policy(requests, requests)))
}

/// Status, body and headers of a response, with the `date` header dropped
/// (it changes on every call). Gateway refusals are fingerprinted too.
pub(super) async fn fingerprint<S, R, B>(
    app: &S,
    req: R,
) -> (StatusCode, Vec<u8>, Vec<(String, Vec<u8>)>)
where
    S: Service<R, Response = ServiceResponse<B>, Error = actix_web::Error>,
    B: MessageBody,
{
    let (status, headers, body) = match test::try_call_service(app, req).await {
        Ok(response) => {
            let status = response.status();
            let headers = response.headers().clone();
            (status, headers, test::read_body(response).await.to_vec())
        }
        Err(err) => {
            let response = err.error_response();
            let status = response.status();
            let headers = response.headers().clone();
            let body = actix_web::body::to_bytes(response.into_body())
                .await
                .unwrap_or_default();
            (status, headers, body.to_vec())
        }
    };
    let headers = headers
        .iter()
        .filter(|(name, _)| name.as_str() != "date")
        .map(|(name, value)| {
            (name.as_str().to_string(), value.as_bytes().to_vec())
        })
        .collect::<Vec<_>>();
    // `HeaderMap` iterates in no fixed order: sort so the fingerprint is stable.
    let mut headers = headers;
    headers.sort();

    (status, body, headers)
}

pub(super) use gateway_app;

#[cfg(feature = "rate-limit")]
/// Builds the app from an explicit config, for tests that declare limits.
macro_rules! gateway_app_with_config {
    ($config:expr, $services:expr, $gate:expr, $proof:expr) => {{
        actix_web::test::init_service(
            actix_web::App::new()
                .app_data(actix_web::web::Data::new(awc::Client::default()))
                .app_data(actix_web::web::Data::new($config))
                .app_data(actix_web::web::Data::new(
                    $crate::router::http_test_support::mem_module($services),
                ))
                .app_data(actix_web::web::Data::new(
                    myc_http_tools::models::ProfileSigningState::Disabled,
                ))
                .app_data(actix_web::web::Data::new(
                    $crate::router::http_test_support::auth_config(),
                ))
                .app_data(actix_web::web::Data::new($gate))
                .app_data(actix_web::web::Data::new($proof))
                .default_service(actix_web::web::to(
                    $crate::router::route_request,
                )),
        )
        .await
    }};
}
#[cfg(feature = "rate-limit")]
pub(super) use gateway_app_with_config;

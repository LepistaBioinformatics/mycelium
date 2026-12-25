use crate::{
    models::api_config::ApiConfig,
    rate_limit::{
        enforce_verdict, resolve_rate_limit_client_ip, AppliedRateLimit,
        McpLoopbackProof, RateLimitGate, RateLimitTarget,
    },
};

use actix_web::HttpRequest;
use myc_core::domain::dtos::rate_limit::{
    rate_limit_subject::RateLimitSubject, request_weight::RequestWeight,
};
use myc_core::use_cases::gateway::rate_limit::resolve_applicable_limits::resolve_client_ip_limit;
use myc_http_tools::responses::GatewayError;
use std::net::{IpAddr, Ipv4Addr};

/// Step 0: the `perClientIp` barrier, counted for every call that reaches
/// the router, before routing and before any login.
#[tracing::instrument(name = "enforce_client_ip_rate_limit", skip_all)]
pub(super) async fn enforce_client_ip_rate_limit(
    req: &HttpRequest,
    gate: &RateLimitGate,
    api_config: &ApiConfig,
    proof: &McpLoopbackProof,
) -> Result<(), GatewayError> {
    let Some(limiter) = gate.limiter() else {
        return Ok(());
    };
    let limits = resolve_client_ip_limit(&api_config.rate_limit.limits);
    if limits.is_empty() {
        return Ok(());
    }

    let ip = resolve_rate_limit_client_ip(req, api_config, proof)
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let target = RateLimitTarget {
        service_name: "-".into(),
        route_path: None,
        route: None,
    };
    let verdict = limiter
        .check(
            &limits,
            &RateLimitSubject::ClientIp(ip),
            &target,
            RequestWeight::ONE,
        )
        .await
        .map_err(unavailable)?;

    let Some(verdict) = verdict else {
        return Ok(());
    };
    enforce_verdict(
        req,
        AppliedRateLimit {
            limits,
            verdict,
            headers: limiter.headers_mode(),
        },
    )
    .map(|_| ())
}

fn unavailable(
    err: mycelium_base::utils::errors::MappedErrors,
) -> GatewayError {
    tracing::error!("Rate limit check failed: {err}");

    GatewayError::ServiceUnavailable("Rate limit backend unavailable.".into())
}

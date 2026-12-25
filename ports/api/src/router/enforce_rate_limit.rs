use crate::{
    models::api_config::ApiConfig,
    rate_limit::{
        enforce_verdict, resolve_rate_limit_client_ip,
        resolve_rate_limit_subject, AppliedRateLimit, McpLoopbackProof,
        RateLimitGate, RateLimitTarget,
    },
};

use actix_web::HttpRequest;
use myc_core::domain::dtos::{
    callback::UserInfo,
    rate_limit::{
        request_weight::RequestWeight, route_fingerprint::RouteFingerprint,
    },
    route::Route,
    service::Service,
};
use myc_core::use_cases::gateway::rate_limit::resolve_applicable_limits::resolve_applicable_limits;
use myc_http_tools::responses::GatewayError;
use mycelium_base::{dtos::Parent, utils::errors::MappedErrors};
use std::net::{IpAddr, Ipv4Addr};

/// Step 7: the route and service budgets, once the caller is known.
///
/// Runs after the security group, so refusals before it (wrong origin,
/// wrong method, 401/403) never spend the route budget. Returns the applied
/// limits for the response headers, or `TooManyRequests`.
#[tracing::instrument(name = "enforce_rate_limit", skip_all)]
pub(super) async fn enforce_rate_limit(
    req: &HttpRequest,
    gate: &RateLimitGate,
    api_config: &ApiConfig,
    proof: &McpLoopbackProof,
    route: &Route,
    user_info: Option<&UserInfo>,
    weight: RequestWeight,
) -> Result<Option<AppliedRateLimit>, GatewayError> {
    let Some(limiter) = gate.limiter() else {
        return Ok(None);
    };
    let Parent::Record(service) = &route.service else {
        return Ok(None);
    };
    let limits = resolve_applicable_limits(
        route.rate_limit,
        service.rate_limit,
        &api_config.rate_limit.limits,
    );
    if limits.is_empty() {
        return Ok(None);
    }

    let ip = resolve_rate_limit_client_ip(req, api_config, proof)
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let subject = resolve_rate_limit_subject(user_info, ip);
    let target = route_target(service, route);

    let verdict = limiter
        .check(&limits, &subject, &target, weight)
        .await
        .map_err(unavailable)?;

    let Some(verdict) = verdict else {
        return Ok(None);
    };
    enforce_verdict(
        req,
        AppliedRateLimit {
            limits,
            verdict,
            headers: limiter.headers_mode(),
        },
    )
    .map(Some)
}

fn route_target(service: &Service, route: &Route) -> RateLimitTarget {
    RateLimitTarget {
        service_name: service.name.clone(),
        route_path: Some(route.path.clone()),
        route: Some(RouteFingerprint::new(
            &service.name,
            &route.path,
            &route.methods,
        )),
    }
}

fn unavailable(err: MappedErrors) -> GatewayError {
    tracing::error!("Rate limit check failed: {err}");

    GatewayError::ServiceUnavailable("Rate limit backend unavailable.".into())
}

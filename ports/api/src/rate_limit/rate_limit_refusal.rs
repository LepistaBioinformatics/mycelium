use super::{
    applied_rate_limit::AppliedRateLimit,
    format_rate_limit_headers::format_rate_limit_headers,
    rate_limit_log_field::RateLimitLogField,
};

use actix_web::{
    http::header::{HeaderName, HeaderValue},
    HttpMessage, HttpRequest,
};
use myc_core::domain::dtos::rate_limit::rate_limit_verdict::{
    RateLimitVerdict, RateLimitVerdictKind,
};
use myc_http_tools::{models::RateLimitRejection, responses::GatewayError};

/// Records the verdict for the access log and turns a refusal into the 429.
///
/// A refused request returns `Err(TooManyRequests)` with `Retry-After` and
/// the quota headers; an allowed one returns its applied limits, for the
/// response headers.
pub(crate) fn enforce_verdict(
    req: &HttpRequest,
    applied: AppliedRateLimit,
) -> Result<AppliedRateLimit, GatewayError> {
    req.extensions_mut()
        .insert(RateLimitLogField(verdict_label(&applied.verdict)));

    match applied.verdict.kind {
        RateLimitVerdictKind::Limited { retry_after_us } => {
            Err(refusal(&applied, retry_after_us))
        }
        _ => Ok(applied),
    }
}

fn refusal(applied: &AppliedRateLimit, retry_after_us: u64) -> GatewayError {
    let headers = format_rate_limit_headers(
        &applied.limits,
        &applied.verdict.locks,
        applied.headers,
    );

    GatewayError::TooManyRequests(RateLimitRejection::from_micros(
        retry_after_us,
        headers,
    ))
}

fn verdict_label(verdict: &RateLimitVerdict) -> &'static str {
    match verdict.kind {
        RateLimitVerdictKind::Allowed => "allowed",
        RateLimitVerdictKind::Limited { .. } => "limited",
        RateLimitVerdictKind::ShadowLimited => "shadow_limited",
    }
}

/// The response headers of an allowed request, when they apply.
pub(crate) fn allowed_headers(
    applied: &AppliedRateLimit,
) -> Vec<(HeaderName, HeaderValue)> {
    format_rate_limit_headers(
        &applied.limits,
        &applied.verdict.locks,
        applied.headers,
    )
}

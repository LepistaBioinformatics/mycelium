use super::rate_limit_policy::RateLimitPolicy;

use serde::Serialize;
use utoipa::ToSchema;

/// The global limits of `[api.rateLimit]`.
///
/// - `max`: hard ceiling applied to every limit (never shadow).
/// - `default`: budget for services that declare no `rateLimit`.
/// - `per_client_ip`: barrier counted before routing and login.
#[derive(Debug, Clone, Copy, Default, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GlobalRateLimits {
    pub max: Option<RateLimitPolicy>,
    pub default: Option<RateLimitPolicy>,
    pub per_client_ip: Option<RateLimitPolicy>,
}

use super::{
    backend_timeout::BackendTimeout, rate_limit_mode::RateLimitFailureMode,
};

use serde::Serialize;
use utoipa::ToSchema;

/// What happens when the rate limit backend is slow or unreachable.
#[derive(Debug, Clone, Default, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitResilience {
    pub failure_mode: RateLimitFailureMode,
    pub backend_timeout: BackendTimeout,
}

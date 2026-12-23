use super::{limit_scope::LimitScope, rate_limit_policy::RateLimitPolicy};

/// One limit that applies to a request, already clamped by the ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplicableLimit {
    pub scope: LimitScope,
    pub policy: RateLimitPolicy,
}

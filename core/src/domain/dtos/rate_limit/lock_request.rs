use super::{
    gcra_parameters::GcraParameters, limit_scope::LimitScope,
    rate_limit_key::RateLimitKey,
};

/// One limit to evaluate in an atomic consume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockRequest {
    pub key: RateLimitKey,
    pub gcra: GcraParameters,
    pub enforced: bool,
    pub scope: LimitScope,
}

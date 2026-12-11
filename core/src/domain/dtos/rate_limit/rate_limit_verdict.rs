use super::{
    consume_outcome::ConsumeOutcome,
    rate_limit_decision_source::RateLimitDecisionSource,
};

/// What the router must do with the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitVerdictKind {
    Allowed,
    Limited { retry_after_us: u64 },
    ShadowLimited,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitVerdict {
    pub kind: RateLimitVerdictKind,
    pub locks: ConsumeOutcome,
    pub source: RateLimitDecisionSource,
}

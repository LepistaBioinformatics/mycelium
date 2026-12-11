use myc_core::domain::dtos::rate_limit::{
    applicable_limits::ApplicableLimits, rate_limit_mode::RateLimitHeadersMode,
    rate_limit_verdict::RateLimitVerdict,
};

/// The limits a request was checked against, with their verdict and the
/// headers mode, kept until the response is built.
pub(crate) struct AppliedRateLimit {
    pub(crate) limits: ApplicableLimits,
    pub(crate) verdict: RateLimitVerdict,
    pub(crate) headers: RateLimitHeadersMode,
}

use super::{
    rate_limit_key_prefix::RateLimitKeyPrefix,
    route_fingerprint::RouteFingerprint, subject_tag::SubjectTag,
};

/// Everything a rate limit key is built from, except the scope and policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitKeyContext {
    pub prefix: RateLimitKeyPrefix,
    pub subject_tag: SubjectTag,
    pub key_version: u32,
    pub service_name: String,
    pub route: Option<RouteFingerprint>,
}

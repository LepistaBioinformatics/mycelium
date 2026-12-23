use super::rate_limit_key::RateLimitKey;

/// A TAT that a store must persist, expiring after `reset_us`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TatWrite {
    pub key: RateLimitKey,
    pub new_tat_us: u64,
    pub reset_us: u64,
}

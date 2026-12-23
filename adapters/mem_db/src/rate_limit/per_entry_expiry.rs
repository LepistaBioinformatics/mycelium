use moka::Expiry;
use std::time::{Duration, Instant};

/// A cached value together with the lifetime it was written with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedValue<V> {
    pub value: V,
    pub ttl: Duration,
}

/// Expires each entry after its own `ttl`, on create and on update.
pub struct PerEntryExpiry;

impl<V: Send + Sync + 'static> Expiry<String, TimedValue<V>>
    for PerEntryExpiry
{
    fn expire_after_create(
        &self,
        _key: &String,
        value: &TimedValue<V>,
        _created_at: Instant,
    ) -> Option<Duration> {
        Some(value.ttl)
    }

    fn expire_after_update(
        &self,
        _key: &String,
        value: &TimedValue<V>,
        _updated_at: Instant,
        _duration_until_expiry: Option<Duration>,
    ) -> Option<Duration> {
        Some(value.ttl)
    }
}

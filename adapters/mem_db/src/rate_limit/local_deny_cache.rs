use super::per_entry_expiry::{PerEntryExpiry, TimedValue};

use moka::sync::Cache;
use std::time::Duration;

const MAX_DENIALS: u64 = 100_000;

/// Remembers recent refusals for a while, so a backend outage does not turn
/// every refused caller into a backend round trip.
pub struct LocalDenyCache {
    denials: Cache<String, TimedValue<u64>>,
}

impl LocalDenyCache {
    pub fn new() -> Self {
        Self {
            denials: Cache::builder()
                .max_capacity(MAX_DENIALS)
                .expire_after(PerEntryExpiry)
                .build(),
        }
    }

    /// Denies `key` until `deny_until_us` (monotonic micros), for `ttl`.
    pub fn remember(&self, key: &str, deny_until_us: u64, ttl: Duration) {
        self.denials.insert(
            key.to_string(),
            TimedValue {
                value: deny_until_us,
                ttl,
            },
        );
    }

    /// Latest denial still in force at `now_us` among `keys`.
    pub fn deny_until<'a>(
        &self,
        keys: impl IntoIterator<Item = &'a str>,
        now_us: u64,
    ) -> Option<u64> {
        keys.into_iter()
            .filter_map(|key| self.denials.get(key))
            .map(|entry| entry.value)
            .filter(|until_us| *until_us > now_us)
            .max()
    }
}

impl Default for LocalDenyCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_latest_denial_in_force() {
        let cache = LocalDenyCache::new();
        cache.remember("a", 1_000_000, Duration::from_secs(60));
        cache.remember("b", 5_000_000, Duration::from_secs(60));

        assert_eq!(cache.deny_until(["a", "b", "c"], 0), Some(5_000_000));
        assert_eq!(cache.deny_until(["c"], 0), None);
    }

    #[test]
    fn expired_denials_are_not_reported() {
        let cache = LocalDenyCache::new();
        cache.remember("a", 1_000, Duration::from_secs(60));

        assert_eq!(cache.deny_until(["a"], 2_000), None);
    }
}

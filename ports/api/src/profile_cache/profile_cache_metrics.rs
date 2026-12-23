use super::{CacheLookup, ProfileEvictionReason};

use opentelemetry::{global, metrics::Counter, KeyValue};

const METER_NAME: &str = "mycelium.profile_cache";

/// Instruments of the profile cache. Labels never carry identities (e-mail,
/// account id or key), only the lookup outcome and the eviction reason.
#[derive(Clone)]
pub(crate) struct ProfileCacheMetrics {
    lookups: Counter<u64>,
    evicted_users: Counter<u64>,
    eviction_failures: Counter<u64>,
}

impl ProfileCacheMetrics {
    pub(crate) fn new() -> Self {
        let meter = global::meter(METER_NAME);

        Self {
            lookups: meter.u64_counter("profile_cache.lookups").build(),
            evicted_users: meter
                .u64_counter("profile_cache.evicted_users")
                .build(),
            eviction_failures: meter
                .u64_counter("profile_cache.eviction_failures")
                .build(),
        }
    }

    pub(crate) fn record_lookup(&self, lookup: &CacheLookup) {
        self.lookups
            .add(1, &[KeyValue::new("outcome", lookup.outcome_label())]);
    }

    /// Count the distinct users whose cached profiles turned stale
    pub(crate) fn record_eviction(
        &self,
        reason: ProfileEvictionReason,
        users: u64,
    ) {
        self.evicted_users.add(users, &[reason_label(reason)]);
    }

    /// Count the distinct users whose generation bump failed
    pub(crate) fn record_eviction_failure(
        &self,
        reason: ProfileEvictionReason,
        users: u64,
    ) {
        self.eviction_failures.add(users, &[reason_label(reason)]);
    }
}

fn reason_label(reason: ProfileEvictionReason) -> KeyValue {
    KeyValue::new("reason", reason.as_label())
}

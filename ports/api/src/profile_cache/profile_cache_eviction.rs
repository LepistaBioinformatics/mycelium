use super::{
    profile_generation_key_of_stored_email, CacheLookup, ProfileCacheMetrics,
    ProfileEvictionReason,
};
use crate::models::active_backend_modules::KVAppModule;

use myc_core::domain::entities::KVArtifactWrite;
use shaku::HasComponent;
use std::{collections::BTreeSet, sync::Arc};

/// The shortest life of a generation counter: one day
const MINIMUM_GENERATION_TTL: u64 = 86_400;

/// The profile cache settings of the process, and the eviction of users'
/// cached profiles
///
/// Built once at boot and shared by every worker.
pub(crate) struct ProfileCacheEviction {
    kv_module: Arc<KVAppModule>,
    profile_ttl: u64,
    generation_ttl: u64,
    metrics: ProfileCacheMetrics,
}

impl ProfileCacheEviction {
    pub(crate) fn new(kv_module: Arc<KVAppModule>, profile_ttl: u64) -> Self {
        Self {
            kv_module,
            profile_ttl,
            generation_ttl: generation_ttl_for(profile_ttl),
            metrics: ProfileCacheMetrics::new(),
        }
    }

    pub(crate) fn kv_module(&self) -> &KVAppModule {
        &self.kv_module
    }

    pub(crate) fn profile_ttl(&self) -> u64 {
        self.profile_ttl
    }

    pub(crate) fn generation_ttl(&self) -> u64 {
        self.generation_ttl
    }

    /// Count a lookup of the profile cache by its outcome
    pub(crate) fn record_lookup(&self, lookup: &CacheLookup) {
        self.metrics.record_lookup(lookup);
    }

    /// Turn every cached profile of these users stale, in one call (PCE-03)
    ///
    /// A failure is logged and swallowed: the mutation that asked for the
    /// eviction still succeeds, and `profileTtl` stays the bound (PCE-07).
    /// Both outcomes count the distinct users, by `reason`.
    #[tracing::instrument(name = "evict_cached_profiles", skip_all)]
    pub(crate) async fn evict(
        &self,
        emails: &[String],
        reason: ProfileEvictionReason,
    ) {
        let generation_keys = generation_keys_of(emails);
        let count = generation_keys.len();
        let users = count as u64;

        if count == 0 {
            return;
        }

        let kv_artifact_write: &dyn KVArtifactWrite =
            self.kv_module.resolve_ref();

        if let Err(err) = kv_artifact_write
            .bump_generations(generation_keys, self.generation_ttl)
            .await
        {
            tracing::error!(
                stage = "identity.profile.cache",
                outcome = "error",
                reason = reason.as_label(),
                count,
                "Unable to evict cached profiles: {err}"
            );

            self.metrics.record_eviction_failure(reason, users);

            return;
        }

        tracing::debug!(
            stage = "identity.profile.cache",
            outcome = "evicted",
            reason = reason.as_label(),
            count,
            "Cached profiles evicted"
        );

        self.metrics.record_eviction(reason, users);
    }
}

/// `max(24h, 2 × profileTtl)`: a counter outlives every entry that recorded
/// it (PCE-05)
fn generation_ttl_for(profile_ttl: u64) -> u64 {
    MINIMUM_GENERATION_TTL.max(profile_ttl.saturating_mul(2))
}

/// One generation key per distinct normalized email
fn generation_keys_of(emails: &[String]) -> Vec<String> {
    emails
        .iter()
        .map(|email| profile_generation_key_of_stored_email(email))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_ttl_is_at_least_one_day() {
        assert_eq!(generation_ttl_for(0), 86_400);
        assert_eq!(generation_ttl_for(60), 86_400);
        assert_eq!(generation_ttl_for(43_200), 86_400);
    }

    #[test]
    fn generation_ttl_doubles_long_profile_ttls() {
        assert_eq!(generation_ttl_for(43_201), 86_402);
        assert_eq!(generation_ttl_for(100_000), 200_000);
        assert_eq!(generation_ttl_for(u64::MAX), u64::MAX);
    }

    #[test]
    fn generation_keys_are_deduplicated_after_normalization() {
        let emails = vec![
            "user@example.com".to_string(),
            "User@Example.com".to_string(),
            " user@example.com ".to_string(),
            "other@example.com".to_string(),
        ];

        let keys = generation_keys_of(&emails);

        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|key| key.ends_with(":gen")));
    }

    #[test]
    fn no_emails_give_no_keys() {
        assert!(generation_keys_of(&[]).is_empty());
    }
}

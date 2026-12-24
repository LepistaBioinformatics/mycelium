use super::{
    emails_sharing_account_with, profile_generation_key_of_stored_email,
    CacheLookup, ProfileCacheMetrics, ProfileEvictionReason,
};
use crate::models::active_backend_modules::KVAppModule;

use myc_core::domain::entities::{KVArtifactWrite, ProfileSubjectsFetching};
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
    profile_subjects: Arc<dyn ProfileSubjectsFetching>,
    profile_ttl: u64,
    generation_ttl: u64,
    metrics: ProfileCacheMetrics,
}

impl ProfileCacheEviction {
    pub(crate) fn new(
        kv_module: Arc<KVAppModule>,
        profile_subjects: Arc<dyn ProfileSubjectsFetching>,
        profile_ttl: u64,
    ) -> Self {
        Self {
            kv_module,
            profile_subjects,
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

    /// Turn every cached profile of these users, and of every other address
    /// of their accounts, stale in one call (PCE-03, MAIL-08)
    ///
    /// A profile carries the access of every address of its account, so the
    /// subjects are expanded to them first; a failed expansion is logged and
    /// evicts the given emails only. A failure is logged and swallowed: the
    /// mutation that asked for the eviction still succeeds, and `profileTtl`
    /// stays the bound (PCE-07). Both outcomes count the distinct users, by
    /// `reason`.
    #[tracing::instrument(name = "evict_cached_profiles", skip_all)]
    pub(crate) async fn evict(
        &self,
        emails: &[String],
        reason: ProfileEvictionReason,
    ) {
        evict_through(
            self.kv_module.resolve_ref(),
            self.profile_subjects.as_ref(),
            emails,
            reason,
            self.generation_ttl,
            &self.metrics,
        )
        .await;
    }
}

async fn evict_through(
    kv_artifact_write: &dyn KVArtifactWrite,
    profile_subjects: &dyn ProfileSubjectsFetching,
    emails: &[String],
    reason: ProfileEvictionReason,
    generation_ttl: u64,
    metrics: &ProfileCacheMetrics,
) {
    if emails.is_empty() {
        return;
    }

    let emails = emails_sharing_account_with(profile_subjects, emails).await;
    let generation_keys = generation_keys_of(&emails);
    let count = generation_keys.len();
    let users = count as u64;

    if let Err(err) = kv_artifact_write
        .bump_generations(generation_keys, generation_ttl)
        .await
    {
        tracing::error!(
            stage = "identity.profile.cache",
            outcome = "error",
            reason = reason.as_label(),
            count,
            "Unable to evict cached profiles: {err}"
        );

        metrics.record_eviction_failure(reason, users);

        return;
    }

    tracing::debug!(
        stage = "identity.profile.cache",
        outcome = "evicted",
        reason = reason.as_label(),
        count,
        "Cached profiles evicted"
    );

    metrics.record_eviction(reason, users);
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

    // ? -----------------------------------------------------------------------
    // ? Fan-out to every address of the account (MAIL-08)
    // ? -----------------------------------------------------------------------

    use async_trait::async_trait;
    use mycelium_base::{
        entities::CreateResponseKind,
        utils::errors::{fetching_err, MappedErrors},
    };
    use std::sync::Mutex;
    use uuid::Uuid;

    const ADDRESS_01: &str = "user-01@example.com";
    const ADDRESS_02: &str = "user-02@example.com";

    /// Records the generation keys it was asked to bump
    #[derive(Default)]
    struct RecordingWrite {
        bumped: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl KVArtifactWrite for RecordingWrite {
        async fn set_encoded_artifact(
            &self,
            _: String,
            _: String,
            _: u64,
        ) -> Result<CreateResponseKind<String>, MappedErrors> {
            unimplemented!()
        }

        async fn set_encoded_artifact_with_generation(
            &self,
            _: String,
            _: String,
            _: u64,
            _: String,
            _: u64,
        ) -> Result<CreateResponseKind<String>, MappedErrors> {
            unimplemented!()
        }

        async fn bump_generations(
            &self,
            generation_keys: Vec<String>,
            _: u64,
        ) -> Result<(), MappedErrors> {
            self.bumped.lock().unwrap().extend(generation_keys);

            Ok(())
        }
    }

    /// One account holding both addresses, or a failing lookup
    struct AccountSubjects {
        fails: bool,
    }

    #[async_trait]
    impl ProfileSubjectsFetching for AccountSubjects {
        async fn emails_of_account(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            unimplemented!()
        }

        async fn emails_of_guest_role(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            unimplemented!()
        }

        async fn emails_of_tenant_owners(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            unimplemented!()
        }

        async fn email_of_user(
            &self,
            _: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            unimplemented!()
        }

        async fn email_of_guest_user(
            &self,
            _: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            unimplemented!()
        }

        async fn emails_sharing_account_with(
            &self,
            emails: &[String],
        ) -> Result<Vec<String>, MappedErrors> {
            if self.fails {
                return fetching_err("lookup failed").as_error();
            }

            let mut sharing = emails.to_vec();
            sharing.extend([ADDRESS_01.to_string(), ADDRESS_02.to_string()]);

            Ok(sharing)
        }
    }

    async fn bumped_keys(fails: bool, emails: &[String]) -> Vec<String> {
        let write = RecordingWrite::default();

        evict_through(
            &write,
            &AccountSubjects { fails },
            emails,
            ProfileEvictionReason::Guest,
            86_400,
            &ProfileCacheMetrics::new(),
        )
        .await;

        let mut bumped = write.bumped.lock().unwrap().clone();
        bumped.sort();
        bumped
    }

    fn keys_of(emails: &[&str]) -> Vec<String> {
        let mut keys: Vec<String> = emails
            .iter()
            .map(|email| profile_generation_key_of_stored_email(email))
            .collect();
        keys.sort();
        keys
    }

    #[tokio::test]
    async fn evicting_one_address_bumps_every_address_of_its_account() {
        let bumped = bumped_keys(false, &[ADDRESS_01.to_string()]).await;

        assert_eq!(bumped, keys_of(&[ADDRESS_01, ADDRESS_02]));
    }

    #[tokio::test]
    async fn a_failed_expansion_still_bumps_the_given_addresses() {
        let bumped = bumped_keys(true, &[ADDRESS_01.to_string()]).await;

        assert_eq!(bumped, keys_of(&[ADDRESS_01]));
    }

    #[tokio::test]
    async fn no_addresses_bump_nothing() {
        assert!(bumped_keys(false, &[]).await.is_empty());
    }
}

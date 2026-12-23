use super::{cached_profile_payload::decode_cached_profile, ProfileCacheKeys};
use crate::models::active_backend_modules::KVAppModule;

use myc_core::domain::entities::KVArtifactRead;
use myc_http_tools::Profile;
use shaku::HasComponent;

/// The outcome of a profile cache read
///
/// `Miss` and `Stale` carry the generation observed by this read, before the
/// database is read; the entry written next must store it (PCE-04).
#[derive(Debug, PartialEq)]
pub(crate) enum CacheLookup {
    Hit(Profile),
    Miss { generation: u64 },
    Stale { generation: u64 },
    Unavailable,
}

impl CacheLookup {
    /// The generation a new entry may store; `None` when nothing may be
    /// cached
    pub(crate) fn observed_generation(&self) -> Option<u64> {
        match self {
            Self::Miss { generation } | Self::Stale { generation } => {
                Some(*generation)
            }
            Self::Hit(_) | Self::Unavailable => None,
        }
    }

    /// The value of the `outcome` label of the lookup counter
    pub(crate) fn outcome_label(&self) -> &'static str {
        match self {
            Self::Hit(_) => "hit",
            Self::Miss { .. } => "miss",
            Self::Stale { .. } => "stale",
            Self::Unavailable => "error",
        }
    }
}

/// Read the entry and the user's generation in one round trip (PCE-02)
#[tracing::instrument(name = "read_cached_profile", skip_all)]
pub(crate) async fn read_cached_profile(
    kv_module: &KVAppModule,
    keys: &ProfileCacheKeys,
) -> CacheLookup {
    let kv_artifact_read: &dyn KVArtifactRead = kv_module.resolve_ref();

    let read = kv_artifact_read
        .get_encoded_artifact_with_generation(
            keys.entry_key.to_owned(),
            keys.generation_key.to_owned(),
        )
        .await;

    match read {
        Ok((entry, generation)) => classify_cached_entry(entry, generation),
        Err(err) => {
            tracing::error!(
                stage = "identity.profile.cache",
                outcome = "error",
                "Profile cache unreadable: {err}"
            );

            CacheLookup::Unavailable
        }
    }
}

/// An entry is used only when it stores the current generation
fn classify_cached_entry(
    entry: Option<String>,
    generation: u64,
) -> CacheLookup {
    let Some(entry) = entry else {
        tracing::debug!(
            stage = "identity.profile.cache",
            cache_hit = false,
            outcome = "miss",
            "Profile cache: miss"
        );

        return CacheLookup::Miss { generation };
    };

    match decode_cached_profile(&entry) {
        Some((stored, profile)) if stored == generation => {
            tracing::debug!(
                stage = "identity.profile.cache",
                cache_hit = true,
                outcome = "hit",
                "Profile cache: hit"
            );

            CacheLookup::Hit(profile)
        }
        _ => {
            tracing::debug!(
                stage = "identity.profile.cache",
                cache_hit = false,
                outcome = "stale",
                "Profile cache: stale"
            );

            CacheLookup::Stale { generation }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_cache::cached_profile_payload::encode_cached_profile;
    use uuid::Uuid;

    fn profile() -> Profile {
        Profile::new(
            vec![],
            Uuid::from_u128(42),
            false,
            false,
            false,
            true,
            true,
            true,
            false,
            false,
            None,
            None,
            None,
        )
    }

    #[test]
    fn absent_entry_is_a_miss_with_the_observed_generation() {
        let lookup = classify_cached_entry(None, 4);

        assert_eq!(lookup, CacheLookup::Miss { generation: 4 });
        assert_eq!(lookup.observed_generation(), Some(4));
    }

    #[test]
    fn entry_with_the_current_generation_is_a_hit() {
        let entry = encode_cached_profile(4, &profile()).unwrap();
        let lookup = classify_cached_entry(Some(entry), 4);

        assert_eq!(lookup, CacheLookup::Hit(profile()));
        assert_eq!(lookup.observed_generation(), None);
    }

    #[test]
    fn entry_with_an_older_generation_is_stale() {
        let entry = encode_cached_profile(3, &profile()).unwrap();

        assert_eq!(
            classify_cached_entry(Some(entry), 4),
            CacheLookup::Stale { generation: 4 }
        );
    }

    #[test]
    fn entry_written_before_any_bump_turns_stale_on_the_first_bump() {
        let entry = encode_cached_profile(0, &profile()).unwrap();

        assert_eq!(
            classify_cached_entry(Some(entry), 1),
            CacheLookup::Stale { generation: 1 }
        );
    }

    #[test]
    fn undecodable_entry_is_stale() {
        let lookup = classify_cached_entry(Some("garbage".to_string()), 2);

        assert_eq!(lookup, CacheLookup::Stale { generation: 2 });
        assert_eq!(lookup.observed_generation(), Some(2));
    }

    #[test]
    fn unavailable_cache_allows_no_write() {
        assert_eq!(CacheLookup::Unavailable.observed_generation(), None);
    }

    #[test]
    fn every_lookup_has_its_outcome_label() {
        assert_eq!(CacheLookup::Hit(profile()).outcome_label(), "hit");
        assert_eq!(CacheLookup::Miss { generation: 1 }.outcome_label(), "miss");
        assert_eq!(
            CacheLookup::Stale { generation: 1 }.outcome_label(),
            "stale"
        );
        assert_eq!(CacheLookup::Unavailable.outcome_label(), "error");
    }
}

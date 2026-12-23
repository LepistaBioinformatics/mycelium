use super::{
    cached_profile_payload::encode_cached_profile, ProfileCacheEviction,
    ProfileCacheKeys,
};

use myc_core::domain::entities::KVArtifactWrite;
use myc_http_tools::Profile;
use shaku::HasComponent;

/// Store the profile with the generation observed before the database read
/// (PCE-04), and refresh the generation key's expiry (PCE-05)
///
/// Errors are logged: a profile that is not cached is read again next time.
#[tracing::instrument(name = "write_cached_profile", skip_all)]
pub(crate) async fn write_cached_profile(
    profile_cache: &ProfileCacheEviction,
    keys: &ProfileCacheKeys,
    generation: u64,
    profile: &Profile,
) {
    let payload = match encode_cached_profile(generation, profile) {
        Ok(payload) => payload,
        Err(err) => {
            tracing::error!("Unable to encode the profile to cache: {err}");

            return;
        }
    };

    let kv_artifact_write: &dyn KVArtifactWrite =
        profile_cache.kv_module().resolve_ref();

    if let Err(err) = kv_artifact_write
        .set_encoded_artifact_with_generation(
            keys.entry_key.to_owned(),
            payload,
            profile_cache.profile_ttl(),
            keys.generation_key.to_owned(),
            profile_cache.generation_ttl(),
        )
        .await
    {
        tracing::error!("Unable to cache the profile: {err}");
    }
}

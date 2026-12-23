use crate::models::active_backend_modules::KVAppModule;

use myc_core::domain::entities::{KVArtifactRead, KVArtifactWrite};
use shaku::HasComponent;

const WARMUP_ENTRY_KEY: &str = "v2:profile:{boot-warmup}:entry";
const WARMUP_GENERATION_KEY: &str = "v2:profile:{boot-warmup}:gen";

/// Open the KV connections of the read and write repositories at boot
///
/// The Redis repositories build their multiplexed connection on first use,
/// and its driver lives on the runtime that built it. Built here, on the main
/// runtime, it is not tied to the first actix worker that touches the cache.
/// The write never creates the generation key, and its entry expires in one
/// second. A failure is logged and the boot goes on: the connection is built
/// on first use instead.
#[tracing::instrument(name = "warm_profile_cache_connection", skip_all)]
pub(crate) async fn warm_profile_cache_connection(kv_module: &KVAppModule) {
    let kv_artifact_read: &dyn KVArtifactRead = kv_module.resolve_ref();

    if let Err(err) = kv_artifact_read
        .get_encoded_artifact_with_generation(
            WARMUP_ENTRY_KEY.to_string(),
            WARMUP_GENERATION_KEY.to_string(),
        )
        .await
    {
        tracing::warn!("Unable to warm the profile cache reads: {err}");
    }

    let kv_artifact_write: &dyn KVArtifactWrite = kv_module.resolve_ref();

    if let Err(err) = kv_artifact_write
        .set_encoded_artifact_with_generation(
            WARMUP_ENTRY_KEY.to_string(),
            "warmup".to_string(),
            1,
            WARMUP_GENERATION_KEY.to_string(),
            1,
        )
        .await
    {
        tracing::warn!("Unable to warm the profile cache writes: {err}");
    }
}

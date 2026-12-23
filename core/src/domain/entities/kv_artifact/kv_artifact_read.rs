use async_trait::async_trait;
use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};
use shaku::Interface;

#[async_trait]
pub trait KVArtifactRead: Interface + Send + Sync {
    async fn get_encoded_artifact(
        &self,
        key: String,
    ) -> Result<FetchResponseKind<String, String>, MappedErrors>;

    /// Reads an entry and a generation counter in one round trip.
    ///
    /// Returns the entry, if alive, and the generation. A missing or expired
    /// generation reads as 0; a generation that is not a number is an error.
    async fn get_encoded_artifact_with_generation(
        &self,
        key: String,
        generation_key: String,
    ) -> Result<(Option<String>, u64), MappedErrors>;
}

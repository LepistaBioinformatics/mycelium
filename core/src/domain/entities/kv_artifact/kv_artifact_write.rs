use async_trait::async_trait;
use mycelium_base::{
    entities::CreateResponseKind, utils::errors::MappedErrors,
};
use shaku::Interface;

#[async_trait]
pub trait KVArtifactWrite: Interface + Send + Sync {
    async fn set_encoded_artifact(
        &self,
        key: String,
        value: String,
        ttl: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors>;

    /// Stores an entry for `ttl` seconds and, when the generation key exists,
    /// pushes its expiry to `generation_ttl` seconds, in one round trip or
    /// one transaction.
    ///
    /// The generation key is never created here: only `bump_generations`
    /// creates it.
    async fn set_encoded_artifact_with_generation(
        &self,
        key: String,
        value: String,
        ttl: u64,
        generation_key: String,
        generation_ttl: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors>;

    /// Increments every generation key and sets its expiry to
    /// `generation_ttl` seconds, in one round trip or one statement.
    ///
    /// A missing or expired key is created at 1. An empty list returns
    /// without any I/O.
    async fn bump_generations(
        &self,
        generation_keys: Vec<String>,
        generation_ttl: u64,
    ) -> Result<(), MappedErrors>;
}

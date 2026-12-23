use super::build_artifact_connection::artifact_connection;

use async_trait::async_trait;
use myc_adapters_shared_lib::models::SharedClientProvider;
use myc_core::domain::entities::KVArtifactWrite;
use mycelium_base::{
    entities::CreateResponseKind,
    utils::errors::{creation_err, MappedErrors},
};
use redis::{aio::ConnectionManager, AsyncCommands};
use shaku::Component;
use std::sync::Arc;
use tokio::sync::OnceCell;

#[derive(Component)]
#[shaku(interface = KVArtifactWrite)]
pub struct KVArtifactWriteRepository {
    #[shaku(inject)]
    client: Arc<dyn SharedClientProvider>,

    #[shaku(default)]
    connection: OnceCell<ConnectionManager>,
}

impl KVArtifactWriteRepository {
    async fn connection(&self) -> Result<ConnectionManager, MappedErrors> {
        artifact_connection(
            &self.connection,
            self.client.get_redis_client().as_ref(),
        )
        .await
    }
}

#[async_trait]
impl KVArtifactWrite for KVArtifactWriteRepository {
    #[tracing::instrument(name = "set_encoded_artifact", skip_all)]
    async fn set_encoded_artifact(
        &self,
        key: String,
        value: String,
        ttl: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors> {
        let mut connection = self.connection().await?;

        let _: () =
            connection.set_ex(key, &value, ttl).await.map_err(|err| {
                tracing::error!("Error on set redis artifact: {err}");

                creation_err("Error on set redis artifact")
            })?;

        Ok(CreateResponseKind::Created(value))
    }

    /// `EXPIRE` on a missing key is a no-op, so the generation key is
    /// refreshed only when it exists (Redis 6.2 has no `EXPIRE XX`).
    #[tracing::instrument(
        name = "set_encoded_artifact_with_generation",
        skip_all
    )]
    async fn set_encoded_artifact_with_generation(
        &self,
        key: String,
        value: String,
        ttl: u64,
        generation_key: String,
        generation_ttl: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors> {
        let generation_ttl = expiry_seconds(generation_ttl)?;
        let mut connection = self.connection().await?;

        let _: () = redis::pipe()
            .atomic()
            .set_ex(&key, &value, ttl)
            .ignore()
            .expire(&generation_key, generation_ttl)
            .ignore()
            .query_async(&mut connection)
            .await
            .map_err(|err| {
                tracing::error!(
                    "Error on set redis artifact with generation: {err}"
                );

                creation_err("Error on set redis artifact with generation")
            })?;

        Ok(CreateResponseKind::Created(value))
    }

    #[tracing::instrument(name = "bump_generations", skip_all)]
    async fn bump_generations(
        &self,
        generation_keys: Vec<String>,
        generation_ttl: u64,
    ) -> Result<(), MappedErrors> {
        if generation_keys.is_empty() {
            return Ok(());
        }

        let generation_ttl = expiry_seconds(generation_ttl)?;
        let mut pipeline = redis::pipe();
        pipeline.atomic();
        for generation_key in &generation_keys {
            pipeline
                .incr(generation_key, 1)
                .ignore()
                .expire(generation_key, generation_ttl)
                .ignore();
        }

        let mut connection = self.connection().await?;
        let _: () =
            pipeline.query_async(&mut connection).await.map_err(|err| {
                tracing::error!("Error on bump redis generations: {err}");

                creation_err("Error on bump redis generations")
            })?;

        Ok(())
    }
}

fn expiry_seconds(ttl: u64) -> Result<i64, MappedErrors> {
    i64::try_from(ttl).map_err(|_| {
        creation_err(format!("Generation TTL out of range: {ttl}"))
    })
}

use super::build_artifact_connection::artifact_connection;

use async_trait::async_trait;
use myc_adapters_shared_lib::models::SharedClientProvider;
use myc_core::domain::entities::KVArtifactRead;
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use redis::{aio::ConnectionManager, AsyncCommands};
use shaku::Component;
use std::sync::Arc;
use tokio::sync::OnceCell;

#[derive(Component)]
#[shaku(interface = KVArtifactRead)]
pub struct KVArtifactReadRepository {
    #[shaku(inject)]
    client: Arc<dyn SharedClientProvider>,

    #[shaku(default)]
    connection: OnceCell<ConnectionManager>,
}

impl KVArtifactReadRepository {
    async fn connection(&self) -> Result<ConnectionManager, MappedErrors> {
        artifact_connection(
            &self.connection,
            self.client.get_redis_client().as_ref(),
        )
        .await
    }
}

#[async_trait]
impl KVArtifactRead for KVArtifactReadRepository {
    #[tracing::instrument(name = "get_encoded_artifact", skip_all)]
    async fn get_encoded_artifact(
        &self,
        key: String,
    ) -> Result<FetchResponseKind<String, String>, MappedErrors> {
        let mut connection = self.connection().await?;

        let value: Option<String> =
            connection.get(&key).await.map_err(|err| {
                tracing::error!("Error on get redis artifact: {err}");

                fetching_err("Error on get redis artifact")
            })?;

        match value {
            Some(value) => Ok(FetchResponseKind::Found(value)),
            None => Ok(FetchResponseKind::NotFound(Some(key))),
        }
    }

    #[tracing::instrument(
        name = "get_encoded_artifact_with_generation",
        skip_all
    )]
    async fn get_encoded_artifact_with_generation(
        &self,
        key: String,
        generation_key: String,
    ) -> Result<(Option<String>, u64), MappedErrors> {
        let mut connection = self.connection().await?;

        let (value, generation): (Option<String>, Option<String>) =
            redis::cmd("MGET")
                .arg(&key)
                .arg(&generation_key)
                .query_async(&mut connection)
                .await
                .map_err(|err| {
                    tracing::error!(
                        "Error on get redis artifact and generation: {err}"
                    );

                    fetching_err("Error on get redis artifact and generation")
                })?;

        Ok((value, parse_generation(generation)?))
    }
}

fn parse_generation(generation: Option<String>) -> Result<u64, MappedErrors> {
    let Some(generation) = generation else {
        return Ok(0);
    };

    generation.parse::<u64>().map_err(|err| {
        tracing::error!("Error on parse redis generation: {err}");

        fetching_err("Error on parse redis generation")
    })
}

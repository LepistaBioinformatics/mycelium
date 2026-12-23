use crate::{config::PgKvPoolProvider, schema::kv_artifact};

use async_trait::async_trait;
use diesel::{prelude::*, sql_query, sql_types::Text};
use myc_core::domain::{
    dtos::native_error_codes::NativeErrorCodes, entities::KVArtifactRead,
};
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{creation_err, fetching_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;

#[derive(Component)]
#[shaku(interface = KVArtifactRead)]
pub struct KVArtifactReadRepository {
    #[shaku(inject)]
    pub pool_provider: Arc<dyn PgKvPoolProvider>,
}

#[async_trait]
impl KVArtifactRead for KVArtifactReadRepository {
    #[tracing::instrument(name = "get_encoded_artifact", skip_all)]
    async fn get_encoded_artifact(
        &self,
        key: String,
    ) -> Result<FetchResponseKind<String, String>, MappedErrors> {
        let mut conn = self.pool_provider.get_pool().get().map_err(|e| {
            creation_err(format!("Failed to get DB connection: {e}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let found = kv_artifact::table
            .filter(kv_artifact::key.eq(&key))
            .filter(kv_artifact::expires_at.gt(chrono::Utc::now()))
            .select(kv_artifact::value)
            .first::<String>(&mut conn)
            .optional()
            .map_err(|e| {
                fetching_err(format!("Failed to fetch artifact: {e}"))
            })?;

        let Some(value) = found else {
            return Ok(FetchResponseKind::NotFound(Some(key)));
        };

        Ok(FetchResponseKind::Found(value))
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
        let mut conn = self.pool_provider.get_pool().get().map_err(|e| {
            creation_err(format!("Failed to get DB connection: {e}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let rows = sql_query(
            "SELECT key, value FROM kv_artifact \
             WHERE key IN ($1, $2) AND expires_at > now()",
        )
        .bind::<Text, _>(&key)
        .bind::<Text, _>(&generation_key)
        .load::<ArtifactRow>(&mut conn)
        .map_err(|e| {
            fetching_err(format!(
                "Failed to fetch artifact and generation: {e}"
            ))
        })?;

        let value_of = |wanted: &str| {
            rows.iter()
                .find(|row| row.key == wanted)
                .map(|row| row.value.to_owned())
        };

        Ok((value_of(&key), parse_generation(value_of(&generation_key))?))
    }
}

#[derive(QueryableByName)]
struct ArtifactRow {
    #[diesel(sql_type = Text)]
    key: String,

    #[diesel(sql_type = Text)]
    value: String,
}

fn parse_generation(generation: Option<String>) -> Result<u64, MappedErrors> {
    let Some(generation) = generation else {
        return Ok(0);
    };

    generation
        .parse::<u64>()
        .map_err(|e| fetching_err(format!("Failed to parse generation: {e}")))
}

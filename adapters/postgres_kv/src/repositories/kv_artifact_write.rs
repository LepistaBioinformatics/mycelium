use crate::{config::PgKvPoolProvider, schema::kv_artifact};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use diesel::{
    prelude::*,
    sql_query,
    sql_types::{Array, Double, Text},
};
use myc_core::domain::{
    dtos::native_error_codes::NativeErrorCodes, entities::KVArtifactWrite,
};
use mycelium_base::{
    entities::CreateResponseKind,
    utils::errors::{creation_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;

#[derive(Component)]
#[shaku(interface = KVArtifactWrite)]
pub struct KVArtifactWriteRepository {
    #[shaku(inject)]
    pub pool_provider: Arc<dyn PgKvPoolProvider>,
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
        let mut conn = self.pool_provider.get_pool().get().map_err(|e| {
            creation_err(format!("Failed to get DB connection: {e}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        upsert_artifact(&mut conn, &key, &value, ttl).map_err(|e| {
            creation_err(format!("Failed to set artifact: {e}"))
        })?;

        Ok(CreateResponseKind::Created(value))
    }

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
        let mut conn = self.pool_provider.get_pool().get().map_err(|e| {
            creation_err(format!("Failed to get DB connection: {e}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        conn.transaction::<_, diesel::result::Error, _>(|conn| {
            upsert_artifact(conn, &key, &value, ttl)?;

            // ? Refresh only a live generation: an expired row must not
            // ? come back to life with its old count
            sql_query(
                "UPDATE kv_artifact \
                 SET expires_at = now() + make_interval(secs => $2) \
                 WHERE key = $1 AND expires_at > now()",
            )
            .bind::<Text, _>(&generation_key)
            .bind::<Double, _>(generation_ttl as f64)
            .execute(conn)
        })
        .map_err(|e| {
            creation_err(format!("Failed to set artifact with generation: {e}"))
        })?;

        Ok(CreateResponseKind::Created(value))
    }

    #[tracing::instrument(name = "bump_generations", skip_all)]
    async fn bump_generations(
        &self,
        generation_keys: Vec<String>,
        generation_ttl: u64,
    ) -> Result<(), MappedErrors> {
        // ? ON CONFLICT cannot touch the same row twice in one statement
        let mut generation_keys = generation_keys;
        generation_keys.sort_unstable();
        generation_keys.dedup();

        if generation_keys.is_empty() {
            return Ok(());
        }

        let mut conn = self.pool_provider.get_pool().get().map_err(|e| {
            creation_err(format!("Failed to get DB connection: {e}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        sql_query(
            "INSERT INTO kv_artifact (key, value, expires_at) \
             SELECT k, '1', now() + make_interval(secs => $2) \
             FROM unnest($1::text[]) AS k \
             ON CONFLICT (key) DO UPDATE SET \
                 value = CASE WHEN kv_artifact.expires_at > now() \
                     THEN (kv_artifact.value::bigint + 1)::text \
                     ELSE '1' END, \
                 expires_at = excluded.expires_at",
        )
        .bind::<Array<Text>, _>(&generation_keys)
        .bind::<Double, _>(generation_ttl as f64)
        .execute(&mut conn)
        .map_err(|e| {
            creation_err(format!("Failed to bump generations: {e}"))
        })?;

        Ok(())
    }
}

/// Inserts the entry, or replaces its value and expiry when it exists.
fn upsert_artifact(
    conn: &mut PgConnection,
    key: &str,
    value: &str,
    ttl: u64,
) -> QueryResult<usize> {
    let expires_at = expires_at_from(Utc::now(), ttl);

    diesel::insert_into(kv_artifact::table)
        .values((
            kv_artifact::key.eq(key),
            kv_artifact::value.eq(value),
            kv_artifact::expires_at.eq(expires_at),
        ))
        .on_conflict(kv_artifact::key)
        .do_update()
        .set((
            kv_artifact::value.eq(value),
            kv_artifact::expires_at.eq(expires_at),
        ))
        .execute(conn)
}

fn expires_at_from(now: DateTime<Utc>, ttl: u64) -> DateTime<Utc> {
    now + Duration::seconds(ttl as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_at_from_adds_ttl_seconds_to_now() {
        let now = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap();

        let expires_at = expires_at_from(now, 60);

        assert_eq!(expires_at, now + Duration::seconds(60));
        assert_eq!((expires_at - now).num_seconds(), 60);
    }

    #[test]
    fn expires_at_from_zero_ttl_equals_now() {
        let now = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap();

        assert_eq!(expires_at_from(now, 0), now);
    }
}

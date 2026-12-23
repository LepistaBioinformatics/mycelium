//! Live tests of the Postgres artifact repositories' generation counters.
//!
//! They run only when `MYC_TEST_DATABASE_URL` is set. The `kv_artifact` table
//! is created when missing, as the migration `20260722_01_kv_artifact_cache`
//! does. Without the variable each test returns early.

use diesel::{
    r2d2::{ConnectionManager, Pool},
    sql_query,
    sql_types::{Double, Text},
    PgConnection, QueryableByName, RunQueryDsl,
};
use myc_core::domain::entities::{KVArtifactRead, KVArtifactWrite};
use myc_postgres_kv::{
    config::{DbPool, PgKvPoolProviderImpl, PgKvPoolProviderImplParameters},
    repositories::KVAppModule,
};
use shaku::HasComponent;
use std::sync::{Arc, Once};
use uuid::Uuid;

const ENTRY_TTL: u64 = 60;

const GENERATION_TTL: u64 = 600;

const KV_ARTIFACT_SCHEMA_SQL: &str = "CREATE TABLE IF NOT EXISTS kv_artifact (
    key        TEXT        PRIMARY KEY,
    value      TEXT        NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
)";

static SCHEMA: Once = Once::new();

/// `None` skips the test locally. In CI (`MYC_TEST_REQUIRE_LIVE` set) a
/// missing URL fails the test instead, so the job can never pass silently.
fn database_url() -> Option<String> {
    match std::env::var("MYC_TEST_DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) => {
            assert!(
                std::env::var_os("MYC_TEST_REQUIRE_LIVE").is_none(),
                "MYC_TEST_REQUIRE_LIVE is set but MYC_TEST_DATABASE_URL is not"
            );
            eprintln!("MYC_TEST_DATABASE_URL is not set: skipping");
            None
        }
    }
}

fn pool(url: &str) -> DbPool {
    let pool = Pool::builder()
        .max_size(2)
        .build(ConnectionManager::<PgConnection>::new(url))
        .unwrap();

    SCHEMA.call_once(|| {
        sql_query(KV_ARTIFACT_SCHEMA_SQL)
            .execute(&mut pool.get().unwrap())
            .unwrap();
    });

    pool
}

/// One repository instance, with its own pool, as the gateway builds it.
fn module(pool: DbPool) -> KVAppModule {
    KVAppModule::builder()
        .with_component_parameters::<PgKvPoolProviderImpl>(
            PgKvPoolProviderImplParameters { pool },
        )
        .build()
}

fn reader(module: &KVAppModule) -> Arc<dyn KVArtifactRead> {
    module.resolve()
}

fn writer(module: &KVAppModule) -> Arc<dyn KVArtifactWrite> {
    module.resolve()
}

/// Entry and generation keys unique to one test.
fn keys() -> (String, String) {
    let tag = Uuid::new_v4();

    (
        format!("test:profile:{{{tag}}}:entry"),
        format!("test:profile:{{{tag}}}:gen"),
    )
}

#[derive(QueryableByName)]
struct GenerationRow {
    #[diesel(sql_type = Text)]
    value: String,

    #[diesel(sql_type = Double)]
    ttl: f64,
}

/// The raw row of a key, alive or not, with its seconds to expiry.
fn raw_row(pool: &DbPool, key: &str) -> Option<GenerationRow> {
    sql_query(
        "SELECT value, \
         EXTRACT(EPOCH FROM expires_at - now())::double precision AS ttl \
         FROM kv_artifact WHERE key = $1",
    )
    .bind::<Text, _>(key)
    .get_result(&mut pool.get().unwrap())
    .ok()
}

#[tokio::test]
async fn a_bump_through_one_instance_is_read_through_another() {
    let Some(url) = database_url() else { return };
    let (entry, generation) = keys();
    let instance_a = module(pool(&url));
    let instance_b = module(pool(&url));

    writer(&instance_a)
        .set_encoded_artifact_with_generation(
            entry.clone(),
            "0.payload".into(),
            ENTRY_TTL,
            generation.clone(),
            GENERATION_TTL,
        )
        .await
        .unwrap();

    writer(&instance_b)
        .bump_generations(vec![generation.clone()], GENERATION_TTL)
        .await
        .unwrap();

    let read = reader(&instance_a)
        .get_encoded_artifact_with_generation(entry, generation)
        .await
        .unwrap();

    assert_eq!(read, (Some("0.payload".to_string()), 1));
}

#[tokio::test]
async fn a_bump_creates_the_generation_at_one_then_increments_it() {
    let Some(url) = database_url() else { return };
    let (entry, generation) = keys();
    let pool = pool(&url);
    let instance = module(pool.clone());

    for expected in [1, 2] {
        writer(&instance)
            .bump_generations(vec![generation.clone()], GENERATION_TTL)
            .await
            .unwrap();

        let read = reader(&instance)
            .get_encoded_artifact_with_generation(
                entry.clone(),
                generation.clone(),
            )
            .await
            .unwrap();

        assert_eq!(read, (None, expected));
    }

    let ttl = raw_row(&pool, &generation).unwrap().ttl;
    assert!(ttl > 0.0 && ttl <= GENERATION_TTL as f64, "ttl was {ttl}");
}

#[tokio::test]
async fn duplicate_keys_in_one_bump_count_once() {
    let Some(url) = database_url() else { return };
    let (entry, generation) = keys();
    let (other_entry, other_generation) = keys();
    let instance = module(pool(&url));

    writer(&instance)
        .bump_generations(
            vec![
                generation.clone(),
                other_generation.clone(),
                generation.clone(),
            ],
            GENERATION_TTL,
        )
        .await
        .unwrap();

    for (entry, generation) in
        [(entry, generation), (other_entry, other_generation)]
    {
        let read = reader(&instance)
            .get_encoded_artifact_with_generation(entry, generation)
            .await
            .unwrap();

        assert_eq!(read, (None, 1));
    }
}

#[tokio::test]
async fn a_bump_restarts_an_expired_generation_at_one() {
    let Some(url) = database_url() else { return };
    let (entry, generation) = keys();
    let pool = pool(&url);
    let instance = module(pool.clone());

    sql_query(
        "INSERT INTO kv_artifact (key, value, expires_at) \
         VALUES ($1, '7', now() - interval '1 second')",
    )
    .bind::<Text, _>(&generation)
    .execute(&mut pool.get().unwrap())
    .unwrap();

    writer(&instance)
        .bump_generations(vec![generation.clone()], GENERATION_TTL)
        .await
        .unwrap();

    let read = reader(&instance)
        .get_encoded_artifact_with_generation(entry, generation)
        .await
        .unwrap();

    assert_eq!(read, (None, 1));
}

#[tokio::test]
async fn a_write_refreshes_an_existing_generation_and_never_creates_one() {
    let Some(url) = database_url() else { return };
    let (entry, generation) = keys();
    let (missing_entry, missing_generation) = keys();
    let pool = pool(&url);
    let instance = module(pool.clone());

    writer(&instance)
        .bump_generations(vec![generation.clone()], 100)
        .await
        .unwrap();

    writer(&instance)
        .set_encoded_artifact_with_generation(
            entry,
            "1.payload".into(),
            ENTRY_TTL,
            generation.clone(),
            GENERATION_TTL,
        )
        .await
        .unwrap();

    let row = raw_row(&pool, &generation).unwrap();
    assert!(row.ttl > 100.0, "ttl was {}", row.ttl);
    assert_eq!(row.value, "1");

    writer(&instance)
        .set_encoded_artifact_with_generation(
            missing_entry,
            "0.payload".into(),
            ENTRY_TTL,
            missing_generation.clone(),
            GENERATION_TTL,
        )
        .await
        .unwrap();

    assert!(raw_row(&pool, &missing_generation).is_none());
}

#[tokio::test]
async fn a_missing_generation_reads_as_zero() {
    let Some(url) = database_url() else { return };
    let (entry, generation) = keys();
    let instance = module(pool(&url));

    let read = reader(&instance)
        .get_encoded_artifact_with_generation(entry, generation)
        .await
        .unwrap();

    assert_eq!(read, (None, 0));
}

#[tokio::test]
async fn a_generation_that_is_not_a_number_is_an_error() {
    let Some(url) = database_url() else { return };
    let (entry, generation) = keys();
    let pool = pool(&url);
    let instance = module(pool.clone());

    sql_query(
        "INSERT INTO kv_artifact (key, value, expires_at) \
         VALUES ($1, 'not-a-number', now() + interval '1 minute')",
    )
    .bind::<Text, _>(&generation)
    .execute(&mut pool.get().unwrap())
    .unwrap();

    let read = reader(&instance)
        .get_encoded_artifact_with_generation(entry, generation)
        .await;

    assert!(read.is_err());
}

#[tokio::test]
async fn an_empty_bump_succeeds() {
    let Some(url) = database_url() else { return };
    let instance = module(pool(&url));

    writer(&instance)
        .bump_generations(vec![], GENERATION_TTL)
        .await
        .unwrap();
}

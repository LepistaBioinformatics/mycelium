//! Live tests of the Redis artifact repositories' generation counters.
//!
//! They run only when `MYC_TEST_REDIS_URL` is set; without it each test
//! returns early and passes.

use myc_adapters_shared_lib::models::{
    RedisConfig, SharedClientImpl, SharedClientImplParameters,
};
use myc_config::secret_resolver::SecretResolver;
use myc_core::domain::entities::{KVArtifactRead, KVArtifactWrite};
use myc_kv::repositories::KVAppModule;
use redis::AsyncCommands;
use shaku::HasComponent;
use std::sync::Arc;
use uuid::Uuid;

const URL_VAR: &str = "MYC_TEST_REDIS_URL";

const ENTRY_TTL: u64 = 60;

const GENERATION_TTL: u64 = 600;

/// `None` skips the test locally. In CI (`MYC_TEST_REQUIRE_LIVE` set) a
/// missing URL fails the test instead, so the job can never pass silently.
fn redis_url() -> Option<String> {
    match std::env::var(URL_VAR) {
        Ok(url) => Some(url),
        Err(_) => {
            assert!(
                std::env::var_os("MYC_TEST_REQUIRE_LIVE").is_none(),
                "MYC_TEST_REQUIRE_LIVE is set but {URL_VAR} is not"
            );
            eprintln!("{URL_VAR} is not set: skipping");
            None
        }
    }
}

/// One repository instance, with its own connection, as the gateway builds it.
fn module(url: &str) -> KVAppModule {
    let placeholder = || SecretResolver::Value(String::new());

    KVAppModule::builder()
        .with_component_parameters::<SharedClientImpl>(
            SharedClientImplParameters {
                redis_client: Arc::new(redis::Client::open(url).unwrap()),
                redis_config: Arc::new(RedisConfig {
                    protocol: placeholder(),
                    hostname: placeholder(),
                    port: None,
                    password: placeholder(),
                }),
            },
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

async fn raw_connection(url: &str) -> redis::aio::MultiplexedConnection {
    redis::Client::open(url)
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_bump_through_one_instance_is_read_through_another() {
    let Some(url) = redis_url() else { return };
    let (entry, generation) = keys();
    let instance_a = module(&url);
    let instance_b = module(&url);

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
    let Some(url) = redis_url() else { return };
    let (entry, generation) = keys();
    let instance = module(&url);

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

    let ttl: i64 = raw_connection(&url).await.ttl(&generation).await.unwrap();
    assert!(ttl > 0 && ttl <= GENERATION_TTL as i64, "ttl was {ttl}");
}

#[tokio::test]
async fn a_write_refreshes_an_existing_generation_and_never_creates_one() {
    let Some(url) = redis_url() else { return };
    let (entry, generation) = keys();
    let (missing_entry, missing_generation) = keys();
    let instance = module(&url);
    let mut raw = raw_connection(&url).await;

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

    let ttl: i64 = raw.ttl(&generation).await.unwrap();
    assert!(ttl > 100, "ttl was {ttl}");

    let value: Option<String> = raw.get(&generation).await.unwrap();
    assert_eq!(value.as_deref(), Some("1"));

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

    let exists: bool = raw.exists(&missing_generation).await.unwrap();
    assert!(!exists);
}

#[tokio::test]
async fn a_missing_generation_reads_as_zero() {
    let Some(url) = redis_url() else { return };
    let (entry, generation) = keys();
    let instance = module(&url);

    let read = reader(&instance)
        .get_encoded_artifact_with_generation(entry, generation)
        .await
        .unwrap();

    assert_eq!(read, (None, 0));
}

#[tokio::test]
async fn a_generation_that_is_not_a_number_is_an_error() {
    let Some(url) = redis_url() else { return };
    let (entry, generation) = keys();
    let instance = module(&url);

    let _: () = raw_connection(&url)
        .await
        .set_ex(&generation, "not-a-number", 60)
        .await
        .unwrap();

    let read = reader(&instance)
        .get_encoded_artifact_with_generation(entry, generation)
        .await;

    assert!(read.is_err());
}

#[tokio::test]
async fn an_empty_bump_succeeds() {
    let Some(url) = redis_url() else { return };
    let instance = module(&url);

    writer(&instance)
        .bump_generations(vec![], GENERATION_TTL)
        .await
        .unwrap();
}

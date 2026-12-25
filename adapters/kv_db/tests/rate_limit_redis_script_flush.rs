//! Alone in its binary: it flushes the script cache of the whole server, and
//! `cargo test` runs one binary at a time.
//!
//! It runs only when `MYC_TEST_REDIS_URL` is set, as `rate_limit_redis.rs`.

use myc_core::{
    domain::{
        dtos::rate_limit::{
            applicable_limit::ApplicableLimit,
            applicable_limits::ApplicableLimits,
            limit_scope::LimitScope,
            rate_limit_key_context::RateLimitKeyContext,
            rate_limit_key_prefix::RateLimitKeyPrefix,
            rate_limit_mode::RateLimitMode,
            rate_limit_policy::{RateLimitPolicy, RateLimitPolicyConfig},
            rate_limit_subject::RateLimitSubject,
            request_weight::RequestWeight,
            subject_hashing_key::SubjectHashingKey,
            subject_tag::SubjectTag,
        },
        entities::RateLimitStore,
    },
    use_cases::gateway::rate_limit::build_consume_request::build_consume_request,
};
use myc_kv::repositories::{build_rate_limit_connection, RedisRateLimitStore};
use std::time::Duration;
use uuid::Uuid;

const URL_VAR: &str = "MYC_TEST_REDIS_URL";

#[tokio::test]
async fn the_script_is_reloaded_after_a_flush() {
    let Ok(url) = std::env::var(URL_VAR) else {
        assert!(
            std::env::var_os("MYC_TEST_REQUIRE_LIVE").is_none(),
            "MYC_TEST_REQUIRE_LIVE is set but {URL_VAR} is not"
        );
        return;
    };
    let client = redis::Client::open(url).unwrap();
    let connection =
        build_rate_limit_connection(&client, Duration::from_millis(500))
            .await
            .unwrap();
    let store = RedisRateLimitStore::new(connection);
    let policy = RateLimitPolicy::try_from(RateLimitPolicyConfig {
        requests: 60,
        period_secs: 60,
        burst: Some(5),
        shadow: false,
    })
    .unwrap();
    let context = RateLimitKeyContext {
        prefix: RateLimitKeyPrefix::default(),
        subject_tag: SubjectTag::compute(
            &SubjectHashingKey::new(1, [9; 32]),
            &RateLimitSubject::Account(Uuid::new_v4()),
        )
        .unwrap(),
        key_version: 1,
        service_name: "svc".into(),
        route: None,
    };
    let request = build_consume_request(
        &ApplicableLimits::new(vec![ApplicableLimit {
            scope: LimitScope::Service,
            policy,
        }]),
        &context,
        RateLimitMode::Enforce,
        RequestWeight::ONE,
    );
    store.consume(&request).await.unwrap();

    let mut admin = client.get_multiplexed_async_connection().await.unwrap();
    let _: () = redis::cmd("SCRIPT")
        .arg("FLUSH")
        .query_async(&mut admin)
        .await
        .unwrap();

    assert!(store.consume(&request).await.unwrap().committed());
}

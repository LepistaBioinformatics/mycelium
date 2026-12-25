//! The three stores must give the same answers for the same calls.
//!
//! Needs `MYC_TEST_REDIS_URL` and `MYC_TEST_DATABASE_URL` (the migration
//! applied); without them the test returns early and passes. The burst
//! is instantaneous and the policy cannot refill during the run, so the
//! answers do not depend on the clock of each backend.

use myc_core::domain::dtos::rate_limit::request_weight::RequestWeight;
use myc_core::domain::{
    dtos::rate_limit::{
        applicable_limit::ApplicableLimit,
        applicable_limits::ApplicableLimits,
        consume_outcome::ConsumeOutcome,
        consume_request::ConsumeRequest,
        gcra_parameters::GcraParameters,
        limit_scope::LimitScope,
        rate_limit_key::RateLimitKey,
        rate_limit_key_context::RateLimitKeyContext,
        rate_limit_key_prefix::RateLimitKeyPrefix,
        rate_limit_mode::RateLimitMode,
        rate_limit_policy::{RateLimitPolicy, RateLimitPolicyConfig},
        rate_limit_subject::RateLimitSubject,
        subject_hashing_key::SubjectHashingKey,
        subject_tag::SubjectTag,
    },
    entities::RateLimitStore,
};
use myc_core::use_cases::gateway::rate_limit::build_consume_request::build_consume_request;
use myc_postgres_kv::{
    rate_limit_pool::build_rate_limit_pool,
    repositories::PostgresRateLimitStore,
};
use std::time::Duration;
use uuid::Uuid;

const BURST: u32 = 3;
const CALLS: usize = 5;

fn frozen_policy() -> RateLimitPolicy {
    RateLimitPolicy::try_from(RateLimitPolicyConfig {
        requests: BURST,
        period_secs: 86_400,
        burst: Some(BURST),
        shadow: false,
    })
    .unwrap()
}

fn context(account: Uuid) -> RateLimitKeyContext {
    let key = SubjectHashingKey::new(1, [6; 32]);
    RateLimitKeyContext {
        prefix: RateLimitKeyPrefix::default(),
        subject_tag: SubjectTag::compute(
            &key,
            &RateLimitSubject::Account(account),
        )
        .unwrap(),
        key_version: 1,
        service_name: "svc".into(),
        route: None,
    }
}

fn policy_of(burst: u32) -> RateLimitPolicy {
    RateLimitPolicy::try_from(RateLimitPolicyConfig {
        requests: burst,
        period_secs: 86_400,
        burst: Some(burst),
        shadow: false,
    })
    .unwrap()
}

fn request(account: Uuid) -> ConsumeRequest {
    let context = context(account);
    let limits = ApplicableLimits::new(vec![ApplicableLimit {
        scope: LimitScope::Service,
        policy: frozen_policy(),
    }]);

    build_consume_request(
        &limits,
        &context,
        RateLimitMode::Enforce,
        RequestWeight::ONE,
    )
}

/// `(allowed, remaining)` per call, the observable answer of a store.
async fn answers(store: &dyn RateLimitStore) -> Vec<(bool, u32)> {
    let req = request(Uuid::new_v4());
    let mut answers = Vec::new();
    for _ in 0..CALLS {
        let outcome: ConsumeOutcome = store.consume(&req).await.unwrap();
        answers.push((
            outcome.locks()[0].step.allowed,
            outcome.locks()[0].step.remaining,
        ));
    }
    answers
}

#[tokio::test]
async fn memory_redis_and_postgres_answer_the_same() {
    let (Ok(redis_url), Ok(database_url)) = (
        std::env::var("MYC_TEST_REDIS_URL"),
        std::env::var("MYC_TEST_DATABASE_URL"),
    ) else {
        assert!(
            std::env::var_os("MYC_TEST_REQUIRE_LIVE").is_none(),
            "MYC_TEST_REQUIRE_LIVE is set but the live URLs are not"
        );
        return;
    };

    let memory = myc_mem_db::rate_limit::MemoryRateLimitStore::new();
    let redis_client = redis::Client::open(redis_url.as_str()).unwrap();
    let redis_connection = myc_kv::repositories::build_rate_limit_connection(
        &redis_client,
        Duration::from_millis(500),
    )
    .await
    .unwrap();
    let redis =
        myc_kv::repositories::RedisRateLimitStore::new(redis_connection);
    let postgres = PostgresRateLimitStore::new(
        build_rate_limit_pool(&database_url, Duration::from_secs(10)).unwrap(),
    );

    let from_memory = answers(&memory).await;
    let from_redis = answers(&redis).await;
    let from_postgres = answers(&postgres).await;

    assert_eq!(from_memory, from_redis);
    assert_eq!(from_memory, from_postgres);
    assert_eq!(
        from_memory[..3].iter().filter(|(ok, _)| *ok).count(),
        BURST as usize
    );

    let weighted = weighted_answers(&memory).await;
    assert_eq!(weighted, weighted_answers(&redis).await);
    assert_eq!(weighted, weighted_answers(&postgres).await);
    // 1 + 7 + 3 pass; 50 does not fit the route and spends nothing on either.
    assert_eq!(weighted[2], vec![(true, 49), (true, 89)]);
    assert!(!weighted[3][0].0);
    assert_eq!(weighted[4], vec![(true, 48), (true, 88)]);
}

/// The same request, spending `weight` units on every lock.
fn weighing(request: &ConsumeRequest, weight: u64) -> ConsumeRequest {
    ConsumeRequest::new(
        request
            .locks()
            .iter()
            .map(|lock| {
                let mut lock = lock.clone();
                lock.gcra.cost_us = lock.gcra.interval_us * weight;
                lock
            })
            .collect(),
    )
}

/// A route of 60 under a service of 100, neither refilling during the run.
fn two_limits_request(account: Uuid) -> ConsumeRequest {
    let base = request(account);
    let service = base.locks()[0].clone();
    let mut route = service.clone();
    route.scope = LimitScope::Route;
    route.key = RateLimitKey::build(
        &context(account),
        LimitScope::Route,
        &policy_of(60),
    );
    route.gcra =
        GcraParameters::from_policy(&policy_of(60), RequestWeight::ONE);
    let mut service = service;
    service.gcra =
        GcraParameters::from_policy(&policy_of(100), RequestWeight::ONE);

    ConsumeRequest::new(vec![route, service])
}

async fn weighted_answers(store: &dyn RateLimitStore) -> Vec<Vec<(bool, u32)>> {
    let base = two_limits_request(Uuid::new_v4());
    let mut answers = Vec::new();
    for weight in [1, 7, 3, 50, 1, 1] {
        let outcome = store.consume(&weighing(&base, weight)).await.unwrap();
        answers.push(
            outcome
                .locks()
                .iter()
                .map(|lock| (lock.step.allowed, lock.step.remaining))
                .collect(),
        );
    }
    answers
}

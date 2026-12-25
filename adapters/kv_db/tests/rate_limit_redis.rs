//! Live tests of the Redis rate limit store.
//!
//! They run only when `MYC_TEST_REDIS_URL` is set (see the rate-limit CI job);
//! without it each test returns early and passes.

use myc_core::domain::dtos::rate_limit::request_weight::RequestWeight;
use myc_core::domain::{
    dtos::{
        http::HttpMethod,
        rate_limit::{
            applicable_limit::ApplicableLimit,
            applicable_limits::ApplicableLimits,
            consume_request::ConsumeRequest,
            limit_scope::LimitScope,
            rate_limit_key_context::RateLimitKeyContext,
            rate_limit_key_prefix::RateLimitKeyPrefix,
            rate_limit_mode::RateLimitMode,
            rate_limit_policy::{RateLimitPolicy, RateLimitPolicyConfig},
            rate_limit_subject::RateLimitSubject,
            route_fingerprint::RouteFingerprint,
            subject_hashing_key::SubjectHashingKey,
            subject_tag::SubjectTag,
        },
    },
    entities::RateLimitStore,
};
use myc_core::use_cases::gateway::rate_limit::build_consume_request::build_consume_request;
use myc_kv::repositories::{build_rate_limit_connection, RedisRateLimitStore};
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

const URL_VAR: &str = "MYC_TEST_REDIS_URL";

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
            None
        }
    }
}

async fn store(url: &str) -> RedisRateLimitStore {
    let client = redis::Client::open(url).unwrap();
    let connection =
        build_rate_limit_connection(&client, Duration::from_millis(500))
            .await
            .unwrap();

    RedisRateLimitStore::new(connection)
}

/// A policy that cannot refill during a test: `burst` tokens, one per day.
fn frozen_policy(burst: u32) -> RateLimitPolicy {
    RateLimitPolicy::try_from(RateLimitPolicyConfig {
        requests: burst,
        period_secs: 86_400,
        burst: Some(burst),
        shadow: false,
    })
    .unwrap()
}

fn policy(requests: u32, burst: u32) -> RateLimitPolicy {
    RateLimitPolicy::try_from(RateLimitPolicyConfig {
        requests,
        period_secs: 60,
        burst: Some(burst),
        shadow: false,
    })
    .unwrap()
}

fn request(
    account: Uuid,
    limits: Vec<(LimitScope, RateLimitPolicy)>,
) -> ConsumeRequest {
    let key = SubjectHashingKey::new(1, [9; 32]);
    let context = RateLimitKeyContext {
        prefix: RateLimitKeyPrefix::default(),
        subject_tag: SubjectTag::compute(
            &key,
            &RateLimitSubject::Account(account),
        )
        .unwrap(),
        key_version: 1,
        service_name: "svc".into(),
        route: None,
    };
    let applicable = ApplicableLimits::new(
        limits
            .into_iter()
            .map(|(scope, policy)| ApplicableLimit { scope, policy })
            .collect(),
    );

    build_consume_request(
        &applicable,
        &context,
        RateLimitMode::Enforce,
        RequestWeight::ONE,
    )
}

#[tokio::test]
async fn two_replicas_share_exactly_the_burst() {
    let Some(url) = redis_url() else { return };
    let replica_a = Arc::new(store(&url).await);
    let replica_b = Arc::new(store(&url).await);
    let req = Arc::new(request(
        Uuid::new_v4(),
        vec![(LimitScope::Service, frozen_policy(50))],
    ));

    let mut tasks = Vec::new();
    for index in 0..100 {
        let replica = if index % 2 == 0 {
            Arc::clone(&replica_a)
        } else {
            Arc::clone(&replica_b)
        };
        let req = Arc::clone(&req);
        tasks.push(tokio::spawn(async move {
            replica.consume(&req).await.unwrap().committed()
        }));
    }

    let mut allowed = 0;
    for task in tasks {
        if task.await.unwrap() {
            allowed += 1;
        }
    }
    assert_eq!(allowed, 50);
}

#[tokio::test]
async fn refused_route_spends_nothing_on_the_service() {
    let Some(url) = redis_url() else { return };
    let store = store(&url).await;
    let req = request(
        Uuid::new_v4(),
        vec![
            (LimitScope::Route, policy(60, 1)),
            (LimitScope::Service, policy(300, 300)),
        ],
    );
    store.consume(&req).await.unwrap();
    let service_key = req.locks()[1].key.value().to_string();
    let before = read_value(&url, &service_key).await;

    let refused = store.consume(&req).await.unwrap();

    assert!(!refused.committed());
    assert_eq!(before, read_value(&url, &service_key).await);
}

#[tokio::test]
async fn keys_expire() {
    let Some(url) = redis_url() else { return };
    let store = store(&url).await;
    let req =
        request(Uuid::new_v4(), vec![(LimitScope::Service, policy(60, 5))]);
    store.consume(&req).await.unwrap();

    let key = req.locks()[0].key.value().to_string();
    assert!(pttl(&url, &key).await > 0);
}

#[tokio::test]
async fn an_empty_request_is_committed_without_a_round_trip() {
    let Some(url) = redis_url() else { return };
    let store = store(&url).await;

    let outcome = store.consume(&ConsumeRequest::default()).await.unwrap();

    assert!(outcome.committed());
    assert!(outcome.locks().is_empty());
}

async fn read_value(url: &str, key: &str) -> Option<String> {
    let client = redis::Client::open(url).unwrap();
    let mut conn = client.get_multiplexed_async_connection().await.unwrap();

    redis::cmd("GET")
        .arg(key)
        .query_async(&mut conn)
        .await
        .unwrap()
}

async fn pttl(url: &str, key: &str) -> i64 {
    let client = redis::Client::open(url).unwrap();
    let mut conn = client.get_multiplexed_async_connection().await.unwrap();

    redis::cmd("PTTL")
        .arg(key)
        .query_async(&mut conn)
        .await
        .unwrap()
}

/// Decision latency against a local Redis: 10 000 sequential decisions, then
/// 10 000 decisions from 32 concurrent tasks. Run explicitly:
/// `MYC_TEST_REDIS_URL=... cargo test -p mycelium-key-value --test rate_limit_redis -- --ignored --nocapture`
#[tokio::test]
#[ignore = "measurement, run explicitly"]
async fn rate_limit_decision_latency() {
    let Some(url) = redis_url() else { return };
    let store = Arc::new(store(&url).await);
    let req = Arc::new(request(
        Uuid::new_v4(),
        vec![(LimitScope::Service, frozen_policy(1_000_000))],
    ));

    let mut sequential = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        let started = std::time::Instant::now();
        store.consume(&req).await.unwrap();
        sequential.push(started.elapsed());
    }

    let mut concurrent = Vec::with_capacity(10_000);
    let per_task = 10_000 / 32;
    let tasks: Vec<_> = (0..32)
        .map(|_| {
            let store = Arc::clone(&store);
            let req = Arc::clone(&req);
            tokio::spawn(async move {
                let mut samples = Vec::with_capacity(per_task);
                for _ in 0..per_task {
                    let started = std::time::Instant::now();
                    store.consume(&req).await.unwrap();
                    samples.push(started.elapsed());
                }
                samples
            })
        })
        .collect();
    for task in tasks {
        concurrent.extend(task.await.unwrap());
    }

    println!("sequential {}", report(&mut sequential));
    println!("concurrent {}", report(&mut concurrent));
}

fn report(samples: &mut [Duration]) -> String {
    samples.sort();
    let at = |quantile: f64| {
        let index = ((samples.len() as f64) * quantile) as usize;
        samples[index.min(samples.len() - 1)].as_micros()
    };

    format!(
        "n={} p50={}us p99={}us p999={}us",
        samples.len(),
        at(0.50),
        at(0.99),
        at(0.999)
    )
}

#[tokio::test]
async fn the_connection_is_rebuilt_after_the_server_drops_it() {
    let Some(url) = redis_url() else { return };
    let client = redis::Client::open(url.as_str()).unwrap();
    // A connection of its own, so killing it cannot touch parallel tests.
    let connection =
        build_rate_limit_connection(&client, Duration::from_millis(500))
            .await
            .unwrap();
    let mut own = connection.clone();
    let id: i64 = redis::cmd("CLIENT")
        .arg("ID")
        .query_async(&mut own)
        .await
        .unwrap();
    let store = RedisRateLimitStore::new(connection);
    let req = request(
        Uuid::new_v4(),
        vec![(LimitScope::Service, frozen_policy(5))],
    );
    store.consume(&req).await.unwrap();

    let mut admin = client.get_multiplexed_async_connection().await.unwrap();
    let _: i64 = redis::cmd("CLIENT")
        .arg("KILL")
        .arg("ID")
        .arg(id)
        .query_async(&mut admin)
        .await
        .unwrap();

    // The first call may hit the dead socket; the manager then reconnects.
    let mut recovered = false;
    for _ in 0..3 {
        if store.consume(&req).await.is_ok() {
            recovered = true;
            break;
        }
    }
    assert!(recovered);
}

/// One call to route `index` of a service with five routes: the route lock
/// (100 per day) and the service lock (300 per day) are consumed together.
fn five_routes_request(account: Uuid, index: usize) -> ConsumeRequest {
    let key = SubjectHashingKey::new(1, [9; 32]);
    let path = format!("/r{index}");
    let context = RateLimitKeyContext {
        prefix: RateLimitKeyPrefix::default(),
        subject_tag: SubjectTag::compute(
            &key,
            &RateLimitSubject::Account(account),
        )
        .unwrap(),
        key_version: 1,
        service_name: "svc".into(),
        route: Some(RouteFingerprint::new("svc", &path, &[HttpMethod::Get])),
    };
    let applicable = ApplicableLimits::new(vec![
        ApplicableLimit {
            scope: LimitScope::Route,
            policy: frozen_policy(100),
        },
        ApplicableLimit {
            scope: LimitScope::Service,
            policy: frozen_policy(300),
        },
    ]);

    build_consume_request(
        &applicable,
        &context,
        RateLimitMode::Enforce,
        RequestWeight::ONE,
    )
}

/// The layered model: five routes of 100 under a service of 300,
/// 100 concurrent calls on each route from two replicas. Exactly 300 pass in
/// total and no route passes more than 100.
async fn assert_five_routes_share_the_service_budget(
    replicas: [Arc<dyn RateLimitStore>; 2],
) {
    let account = Uuid::new_v4();
    let mut tasks = Vec::new();
    for call in 0..500 {
        let index = call % 5 + 1;
        let replica = Arc::clone(&replicas[call % 2]);
        let req = five_routes_request(account, index);
        tasks.push(tokio::spawn(async move {
            (index, replica.consume(&req).await.unwrap().committed())
        }));
    }

    let mut per_route = [0usize; 6];
    for task in tasks {
        let (index, committed) = task.await.unwrap();
        per_route[index] += usize::from(committed);
    }

    assert_eq!(per_route.iter().sum::<usize>(), 300);
    assert!(per_route.iter().all(|allowed| *allowed <= 100));
}

#[tokio::test]
async fn five_routes_share_the_service_budget() {
    let Some(url) = redis_url() else { return };
    let replicas: [Arc<dyn RateLimitStore>; 2] =
        [Arc::new(store(&url).await), Arc::new(store(&url).await)];

    assert_five_routes_share_the_service_budget(replicas).await;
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

#[tokio::test]
async fn a_weight_spends_that_many_units() {
    let Some(url) = redis_url() else { return };
    let store = store(&url).await;
    let req = weighing(
        &request(
            Uuid::new_v4(),
            vec![(LimitScope::Service, frozen_policy(10))],
        ),
        5,
    );

    let mut answers = Vec::new();
    for _ in 0..3 {
        let outcome = store.consume(&req).await.unwrap();
        let step = outcome.locks()[0].step;
        answers.push((step.allowed, step.remaining));
    }

    assert_eq!(answers, vec![(true, 5), (true, 0), (false, 0)]);
}

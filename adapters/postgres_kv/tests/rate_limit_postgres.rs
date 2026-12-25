//! Live tests of the Postgres rate limit store.
//!
//! They run only when `MYC_TEST_DATABASE_URL` points to a database where the
//! migrations `20261210_01_rate_limit_state.sql` and
//! `20261223_02_rate_limit_weight.sql` are applied (see the
//! rate-limit CI job). Without the variable each test returns early.

use diesel::{
    sql_query,
    sql_types::{BigInt, Text},
    Connection, QueryableByName, RunQueryDsl,
};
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
use myc_postgres_kv::{
    rate_limit_pool::{build_rate_limit_pool, RateLimitPool},
    repositories::PostgresRateLimitStore,
};
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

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
            None
        }
    }
}

fn pool(url: &str) -> RateLimitPool {
    // 100 concurrent callers share 8 connections: allow the queue to drain.
    build_rate_limit_pool(url, Duration::from_secs(10)).unwrap()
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
    let key = SubjectHashingKey::new(1, [5; 32]);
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

#[derive(QueryableByName)]
struct TatRow {
    #[diesel(sql_type = BigInt)]
    tat_us: i64,
}

#[derive(QueryableByName)]
struct PersistenceRow {
    #[diesel(sql_type = Text)]
    relpersistence: String,
}

fn read_tat(pool: &RateLimitPool, key: &str) -> Option<i64> {
    let mut conn = pool.get().unwrap();
    sql_query("SELECT tat_us FROM rate_limit_state WHERE key = $1")
        .bind::<Text, _>(key)
        .load::<TatRow>(&mut conn)
        .unwrap()
        .first()
        .map(|row| row.tat_us)
}

#[tokio::test]
async fn two_replicas_share_exactly_the_burst() {
    let Some(url) = database_url() else { return };
    let replica_a = Arc::new(PostgresRateLimitStore::new(pool(&url)));
    let replica_b = Arc::new(PostgresRateLimitStore::new(pool(&url)));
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
async fn refused_route_leaves_the_service_tat_untouched() {
    let Some(url) = database_url() else { return };
    let db = pool(&url);
    let store = PostgresRateLimitStore::new(db.clone());
    let req = request(
        Uuid::new_v4(),
        vec![
            (LimitScope::Route, policy(60, 1)),
            (LimitScope::Service, policy(300, 300)),
        ],
    );
    store.consume(&req).await.unwrap();
    let service_key = req.locks()[1].key.value().to_string();
    let before = read_tat(&db, &service_key);

    let refused = store.consume(&req).await.unwrap();

    assert!(!refused.committed());
    assert_eq!(before, read_tat(&db, &service_key));
}

#[tokio::test]
async fn rate_limit_state_is_unlogged() {
    let Some(url) = database_url() else { return };
    let db = pool(&url);
    let mut conn = db.get().unwrap();

    let rows = sql_query(
        "SELECT relpersistence::text AS relpersistence FROM pg_class \
         WHERE relname = 'rate_limit_state'",
    )
    .load::<PersistenceRow>(&mut conn)
    .unwrap();

    assert_eq!(
        rows.first().map(|row| row.relpersistence.as_str()),
        Some("u")
    );
}

#[tokio::test]
async fn an_empty_request_is_committed_without_a_round_trip() {
    let Some(url) = database_url() else { return };
    let store = PostgresRateLimitStore::new(pool(&url));

    let outcome = store.consume(&ConsumeRequest::default()).await.unwrap();

    assert!(outcome.committed());
}

#[tokio::test]
async fn sweeper_removes_only_expired_rows() {
    let Some(url) = database_url() else { return };
    let db = pool(&url);
    let expired = format!("{{sweep-test}}:expired:{}", Uuid::new_v4());
    let live = format!("{{sweep-test}}:live:{}", Uuid::new_v4());
    let mut conn = db.get().unwrap();
    sql_query(
        "INSERT INTO rate_limit_state (key, tat_us, expires_at) VALUES \
         ($1, 1, now() - interval '1 hour'), ($2, 1, now() + interval '1 hour')",
    )
    .bind::<Text, _>(&expired)
    .bind::<Text, _>(&live)
    .execute(&mut conn)
    .unwrap();
    drop(conn);

    myc_postgres_kv::rate_limit_sweeper::sweep_expired_rate_limit_rows(&db);

    assert_eq!(read_tat(&db, &expired), None);
    assert_eq!(read_tat(&db, &live), Some(1));
}

#[tokio::test]
async fn sweeper_skips_a_row_locked_by_a_decision() {
    let Some(url) = database_url() else { return };
    let db = pool(&url);
    let locked = format!("{{sweep-test}}:locked:{}", Uuid::new_v4());
    let free = format!("{{sweep-test}}:free:{}", Uuid::new_v4());
    let mut conn = db.get().unwrap();
    sql_query(
        "INSERT INTO rate_limit_state (key, tat_us, expires_at) VALUES \
         ($1, 1, now() - interval '1 hour'), ($2, 1, now() - interval '1 hour')",
    )
    .bind::<Text, _>(&locked)
    .bind::<Text, _>(&free)
    .execute(&mut conn)
    .unwrap();
    // Holds the row the way `rate_limit_consume` does while it decides.
    conn.begin_test_transaction().unwrap();
    sql_query("SELECT 1 FROM rate_limit_state WHERE key = $1 FOR UPDATE")
        .bind::<Text, _>(&locked)
        .execute(&mut conn)
        .unwrap();
    let started = std::time::Instant::now();

    myc_postgres_kv::rate_limit_sweeper::sweep_expired_rate_limit_rows(&db);

    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(read_tat(&db, &free), None);
    assert_eq!(read_tat(&db, &locked), Some(1));

    drop(conn);
    myc_postgres_kv::rate_limit_sweeper::sweep_expired_rate_limit_rows(&db);

    assert_eq!(read_tat(&db, &locked), None);
}

#[tokio::test]
async fn statement_timeout_caps_a_slow_query() {
    let Some(url) = database_url() else { return };
    // The statement timeout is twice the backend timeout: 1 s here.
    let db = build_rate_limit_pool(&url, Duration::from_millis(500)).unwrap();
    let mut conn = db.get().unwrap();

    let result = sql_query("SELECT pg_sleep(3)").execute(&mut conn);

    assert!(result.is_err());
}

#[tokio::test]
async fn building_the_pool_never_waits_for_the_database() {
    // Port 1 refuses connections at once; the builder must still return.
    let started = std::time::Instant::now();
    let pool = build_rate_limit_pool(
        "postgres://u:p@127.0.0.1:1/db",
        Duration::from_secs(30),
    );

    assert!(pool.is_ok());
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn the_boot_check_fails_fast_when_the_database_is_unreachable() {
    let pool = build_rate_limit_pool(
        "postgres://u:p@127.0.0.1:1/db",
        Duration::from_secs(30),
    )
    .unwrap();
    let started = std::time::Instant::now();

    let checked = myc_postgres_kv::rate_limit_pool::check_rate_limit_pool(
        &pool,
        Duration::from_millis(300),
    )
    .await;

    assert!(checked.is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn the_boot_check_passes_when_the_migration_is_applied() {
    let Some(url) = database_url() else { return };

    let checked = myc_postgres_kv::rate_limit_pool::check_rate_limit_pool(
        &pool(&url),
        Duration::from_secs(5),
    )
    .await;

    assert!(checked.is_ok(), "{checked:?}");
}

#[tokio::test]
async fn the_boot_check_names_the_migration_when_it_is_missing() {
    let Some(url) = database_url() else { return };
    let db = pool(&url);
    let mut conn = db.get().unwrap();
    // A search path without the table and the function stands in for a
    // database where the migration was never applied.
    conn.begin_test_transaction().unwrap();
    sql_query("SET LOCAL search_path TO pg_catalog")
        .execute(&mut conn)
        .unwrap();

    let checked =
        myc_postgres_kv::rate_limit_pool::check_rate_limit_schema(&mut conn);

    let message = checked.unwrap_err().to_string();
    assert!(
        message.contains("20261223_02_rate_limit_weight.sql"),
        "{message}"
    );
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
    let Some(url) = database_url() else { return };
    let replicas: [Arc<dyn RateLimitStore>; 2] = [
        Arc::new(PostgresRateLimitStore::new(pool(&url))),
        Arc::new(PostgresRateLimitStore::new(pool(&url))),
    ];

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
    let Some(url) = database_url() else { return };
    let store = PostgresRateLimitStore::new(pool(&url));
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

/// Old instances call `rate_limit_consume` during a rollout.
#[tokio::test]
async fn the_old_and_the_weighted_functions_share_one_quota() {
    let Some(url) = database_url() else { return };
    let db = pool(&url);
    let store = PostgresRateLimitStore::new(db.clone());
    let single = request(
        Uuid::new_v4(),
        vec![(LimitScope::Service, frozen_policy(10))],
    );
    let lock = single.locks()[0].clone();
    let mut conn = db.get().unwrap();
    sql_query(
        "SELECT count(*) FROM rate_limit_consume(\
         ARRAY[$1], ARRAY[$2], ARRAY[$3], ARRAY[TRUE])",
    )
    .bind::<Text, _>(lock.key.value())
    .bind::<BigInt, _>(lock.gcra.interval_us as i64)
    .bind::<BigInt, _>(lock.gcra.tolerance_us as i64)
    .execute(&mut conn)
    .unwrap();

    let nine = store.consume(&weighing(&single, 9)).await.unwrap();
    let after = store.consume(&single).await.unwrap();

    assert!(nine.committed());
    assert!(!after.committed());
}

//! Live Postgres tests of the account email codes (#315): throttle,
//! replacement, binding to one account and to the account email flow only

use super::{
    TokenInvalidationSqlDbRepository, TokenRegistrationSqlDbRepository,
};
use crate::models::config::{DbPool, DbPoolProvider};

use chrono::{DateTime, Duration, Local};
use diesel::{
    connection::SimpleConnection,
    r2d2::{ConnectionManager, Pool},
    PgConnection,
};
use myc_core::domain::{
    dtos::{
        email::Email,
        token::{
            AccountEmailCodeIssuance, EmailOwnershipTokenMeta,
            MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS,
            MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS,
            MAX_PENDING_ACCOUNT_EMAIL_CODES, MAX_PENDING_ADDRESS_EMAIL_CODES,
        },
    },
    entities::{TokenInvalidation, TokenRegistration},
};
use mycelium_base::entities::FetchResponseKind;
use std::sync::{Arc, Once};
use uuid::Uuid;

/// Same variable as the other live tests of this crate. Without it every
/// test below reports the skip and passes.
const DATABASE_URL_VAR: &str = "MYC_TEST_DATABASE_URL";

/// Own schema, so these tests never race the other live tests.
const SCHEMA: &str = "myc_account_email_code_test";

/// The token table, as `up.sql` creates it
const TABLES: &str = r#"
    CREATE TABLE token (
        id SERIAL PRIMARY KEY,
        meta JSONB NOT NULL,
        expiration TIMESTAMPTZ NOT NULL
    );"#;

static PREPARE: Once = Once::new();

struct TestPool(DbPool);

impl DbPoolProvider for TestPool {
    fn get_pool(&self) -> DbPool {
        self.0.clone()
    }
}

struct Repositories {
    registration: TokenRegistrationSqlDbRepository,
    invalidation: TokenInvalidationSqlDbRepository,
}

fn live_repositories() -> Option<Repositories> {
    let Ok(url) = std::env::var(DATABASE_URL_VAR) else {
        eprintln!("skipping: set {DATABASE_URL_VAR} to run the live tests");
        return None;
    };

    let separator = if url.contains('?') { '&' } else { '?' };
    let url = format!("{url}{separator}options=-csearch_path%3D{SCHEMA}");
    let pool = Pool::builder()
        .max_size(4)
        .build(ConnectionManager::<PgConnection>::new(url))
        .expect("failed to build the test pool");

    PREPARE.call_once(|| {
        pool.get()
            .expect("failed to take a test connection")
            .batch_execute(&format!(
                "DROP SCHEMA IF EXISTS {SCHEMA} CASCADE;
                 CREATE SCHEMA {SCHEMA}; {TABLES}"
            ))
            .expect("failed to prepare the test schema");
    });

    let db_config: Arc<dyn DbPoolProvider> = Arc::new(TestPool(pool));

    Some(Repositories {
        registration: TokenRegistrationSqlDbRepository {
            db_config: db_config.clone(),
        },
        invalidation: TokenInvalidationSqlDbRepository { db_config },
    })
}

/// A fresh address per test: the tests share the schema
fn unique_address() -> String {
    format!("user-{}@example.com", Uuid::new_v4().simple())
}

fn email(address: &str) -> Email {
    Email::from_string(address.to_string()).unwrap()
}

fn in_minutes(minutes: i64) -> DateTime<Local> {
    Local::now() + Duration::minutes(minutes)
}

/// Issues a code for the account and address; returns the outcome and the
/// code
async fn issue(
    repositories: &Repositories,
    account_id: Uuid,
    address: &str,
    expires: DateTime<Local>,
) -> (AccountEmailCodeIssuance, String) {
    let meta =
        EmailOwnershipTokenMeta::new_for_account(email(address), account_id);
    let code = meta.code.clone();

    let issuance = repositories
        .registration
        .create_account_email_code(meta, expires)
        .await
        .unwrap();

    (issuance, code)
}

async fn consume(
    repositories: &Repositories,
    account_id: Uuid,
    address: &str,
    code: &str,
) -> bool {
    matches!(
        repositories
            .invalidation
            .get_and_invalidate_account_email_code(
                account_id,
                &email(address),
                code
            )
            .await
            .unwrap(),
        FetchResponseKind::Found(())
    )
}

#[tokio::test]
async fn a_second_code_within_the_cooldown_is_throttled() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (first, _) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    let (second, _) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;

    assert_eq!(first, AccountEmailCodeIssuance::Created);
    assert_eq!(second, AccountEmailCodeIssuance::Throttled);
}

#[tokio::test]
async fn a_new_code_after_the_cooldown_replaces_the_previous_one() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, first) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    let (issuance, second) =
        issue(&repositories, account_id, &address, in_minutes(17)).await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    assert!(!consume(&repositories, account_id, &address, &first).await);
    assert!(consume(&repositories, account_id, &address, &second).await);
}

#[tokio::test]
async fn an_account_holds_a_bounded_number_of_pending_codes() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();

    for _ in 0..MAX_PENDING_ACCOUNT_EMAIL_CODES {
        let (issuance, _) =
            issue(&repositories, account_id, &unique_address(), in_minutes(15))
                .await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let address = unique_address();
    let (issuance, _) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    let (other_account, _) =
        issue(&repositories, Uuid::new_v4(), &address, in_minutes(15)).await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
    assert_eq!(other_account, AccountEmailCodeIssuance::Created);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_requests_of_one_account_respect_the_cap() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let repositories = Arc::new(repositories);
    let account_id = Uuid::new_v4();
    let count = MAX_PENDING_ACCOUNT_EMAIL_CODES as usize * 2;

    let tasks = (0..count).map(|_| {
        let repositories = repositories.clone();

        tokio::spawn(async move {
            issue(&repositories, account_id, &unique_address(), in_minutes(15))
                .await
                .0
        })
    });

    let mut created = 0;
    for task in tasks.collect::<Vec<_>>() {
        if task.await.unwrap() == AccountEmailCodeIssuance::Created {
            created += 1;
        }
    }

    assert_eq!(created, MAX_PENDING_ACCOUNT_EMAIL_CODES);
}

#[tokio::test]
async fn a_code_is_bound_to_its_account() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, code) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;

    assert!(!consume(&repositories, Uuid::new_v4(), &address, &code).await);
    assert!(consume(&repositories, account_id, &address, &code).await);
    assert!(!consume(&repositories, account_id, &address, &code).await);
}

#[tokio::test]
async fn the_bootstrap_lookup_ignores_account_codes() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, code) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;

    let bootstrap = repositories
        .invalidation
        .get_and_invalidate_email_ownership_code(&email(&address), &code)
        .await
        .unwrap();

    assert!(matches!(bootstrap, FetchResponseKind::NotFound(_)));
    assert!(consume(&repositories, account_id, &address, &code).await);
}

#[tokio::test]
async fn the_account_lookup_ignores_bootstrap_codes() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let address = unique_address();
    let meta = EmailOwnershipTokenMeta::new(email(&address));
    let code = meta.code.clone();

    repositories
        .registration
        .create_email_ownership_token(meta, in_minutes(15))
        .await
        .unwrap();

    assert!(!consume(&repositories, Uuid::new_v4(), &address, &code).await);

    let bootstrap = repositories
        .invalidation
        .get_and_invalidate_email_ownership_code(&email(&address), &code)
        .await
        .unwrap();

    assert!(matches!(bootstrap, FetchResponseKind::Found(())));
}

/// Spends every attempt of the code with wrong guesses
async fn exhaust(
    repositories: &Repositories,
    account_id: Uuid,
    address: &str,
    code: &str,
) {
    let wrong =
        format!("{:08}", (code.parse::<u32>().unwrap() + 1) % 100_000_000);

    for _ in 0..MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS {
        assert!(!consume(repositories, account_id, address, &wrong).await);
    }
}

#[tokio::test]
async fn wrong_codes_exhaust_an_account_code() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, code) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    exhaust(&repositories, account_id, &address, &code).await;

    assert!(!consume(&repositories, account_id, &address, &code).await);
}

#[tokio::test]
async fn spent_attempts_block_the_pair_but_not_other_accounts() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, code) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    exhaust(&repositories, account_id, &address, &code).await;

    let (retry, _) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    let (later, _) =
        issue(&repositories, account_id, &address, in_minutes(17)).await;
    let (other_account, _) =
        issue(&repositories, Uuid::new_v4(), &address, in_minutes(17)).await;

    assert_eq!(retry, AccountEmailCodeIssuance::Throttled);
    assert_eq!(later, AccountEmailCodeIssuance::Throttled);
    assert_eq!(other_account, AccountEmailCodeIssuance::Created);
}

#[tokio::test]
async fn the_failures_of_several_accounts_block_the_address() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let address = unique_address();
    let accounts = MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS
        / MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS as i64;

    for index in 0..accounts {
        let account_id = Uuid::new_v4();
        let (issuance, code) =
            issue(&repositories, account_id, &address, in_minutes(15)).await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);

        if index == accounts - 1 {
            let (before, _) =
                issue(&repositories, Uuid::new_v4(), &address, in_minutes(15))
                    .await;

            assert_eq!(before, AccountEmailCodeIssuance::Created);
        }

        exhaust(&repositories, account_id, &address, &code).await;
    }

    let (other_account, _) =
        issue(&repositories, Uuid::new_v4(), &address, in_minutes(15)).await;

    assert_eq!(other_account, AccountEmailCodeIssuance::Throttled);
}

#[tokio::test]
async fn a_superseded_code_is_refused_even_when_right() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, first) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    let (_, second) =
        issue(&repositories, account_id, &address, in_minutes(17)).await;

    assert!(!consume(&repositories, account_id, &address, &first).await);
    assert!(!consume(&repositories, account_id, &address, &first).await);
    assert!(consume(&repositories, account_id, &address, &second).await);
}

#[tokio::test]
async fn superseded_codes_still_count_toward_the_limits() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    for index in 0..MAX_PENDING_ACCOUNT_EMAIL_CODES {
        let (issuance, _) = issue(
            &repositories,
            account_id,
            &address,
            in_minutes(15 + 2 * index),
        )
        .await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let (issuance, _) =
        issue(&repositories, account_id, &address, in_minutes(30)).await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
}

#[tokio::test]
async fn reissuing_does_not_restore_spent_attempts() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, code) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    let wrong =
        format!("{:08}", (code.parse::<u32>().unwrap() + 1) % 100_000_000);

    for _ in 1..MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS {
        assert!(!consume(&repositories, account_id, &address, &wrong).await);
    }

    let (second, second_code) =
        issue(&repositories, account_id, &address, in_minutes(17)).await;

    assert_eq!(second, AccountEmailCodeIssuance::Created);
    assert!(!consume(&repositories, account_id, &address, &wrong).await);

    let (third, _) =
        issue(&repositories, account_id, &address, in_minutes(19)).await;

    assert_eq!(third, AccountEmailCodeIssuance::Throttled);
    assert!(consume(&repositories, account_id, &address, &second_code).await);
}

#[tokio::test]
async fn accounts_share_the_budget_of_one_address() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let address = unique_address();

    for _ in 0..MAX_PENDING_ADDRESS_EMAIL_CODES {
        let (issuance, _) =
            issue(&repositories, Uuid::new_v4(), &address, in_minutes(15))
                .await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let (issuance, _) =
        issue(&repositories, Uuid::new_v4(), &address, in_minutes(15)).await;
    let (other_address, _) = issue(
        &repositories,
        Uuid::new_v4(),
        &unique_address(),
        in_minutes(15),
    )
    .await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
    assert_eq!(other_address, AccountEmailCodeIssuance::Created);
}

#[tokio::test]
async fn account_codes_have_eight_digits() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let (_, code) = issue(
        &repositories,
        Uuid::new_v4(),
        &unique_address(),
        in_minutes(15),
    )
    .await;

    assert_eq!(code.len(), 8);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
}

#[tokio::test]
async fn an_exhausted_code_still_counts_toward_the_cap() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let account_id = Uuid::new_v4();
    let address = unique_address();

    let (_, code) =
        issue(&repositories, account_id, &address, in_minutes(15)).await;
    exhaust(&repositories, account_id, &address, &code).await;

    for _ in 1..MAX_PENDING_ACCOUNT_EMAIL_CODES {
        let (issuance, _) =
            issue(&repositories, account_id, &unique_address(), in_minutes(15))
                .await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let (issuance, _) =
        issue(&repositories, account_id, &unique_address(), in_minutes(15))
            .await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_requests_for_one_address_respect_the_cap() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let repositories = Arc::new(repositories);
    let address = unique_address();
    let count = MAX_PENDING_ADDRESS_EMAIL_CODES as usize * 2;

    let tasks = (0..count).map(|_| {
        let repositories = repositories.clone();
        let address = address.clone();

        tokio::spawn(async move {
            issue(&repositories, Uuid::new_v4(), &address, in_minutes(15))
                .await
                .0
        })
    });

    let mut created = 0;
    for task in tasks.collect::<Vec<_>>() {
        if task.await.unwrap() == AccountEmailCodeIssuance::Created {
            created += 1;
        }
    }

    assert_eq!(created, MAX_PENDING_ADDRESS_EMAIL_CODES);
}

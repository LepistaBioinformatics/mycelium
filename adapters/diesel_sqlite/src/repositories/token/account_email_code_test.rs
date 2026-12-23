//! SQLite tests of the account email codes (#315): throttle, replacement,
//! binding to one account and to the account email flow only

use super::{
    TokenInvalidationSqlDbRepository, TokenRegistrationSqlDbRepository,
};
use crate::test_support::{setup_temp_db, TempDb};

use chrono::{DateTime, Duration, Local};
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
use uuid::Uuid;

struct Repositories {
    _db: TempDb,
    registration: TokenRegistrationSqlDbRepository,
    invalidation: TokenInvalidationSqlDbRepository,
}

fn repositories() -> Repositories {
    let db = setup_temp_db();

    Repositories {
        registration: TokenRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        },
        invalidation: TokenInvalidationSqlDbRepository {
            db_config: db.provider.clone(),
        },
        _db: db,
    }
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
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (first, _) =
        issue(&repositories, account_id, address, in_minutes(15)).await;
    let (second, _) =
        issue(&repositories, account_id, address, in_minutes(15)).await;

    assert_eq!(first, AccountEmailCodeIssuance::Created);
    assert_eq!(second, AccountEmailCodeIssuance::Throttled);
}

#[tokio::test]
async fn a_new_code_after_the_cooldown_replaces_the_previous_one() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (_, first) =
        issue(&repositories, account_id, address, in_minutes(15)).await;
    let (issuance, second) =
        issue(&repositories, account_id, address, in_minutes(17)).await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    assert!(!consume(&repositories, account_id, address, &first).await);
    assert!(consume(&repositories, account_id, address, &second).await);
}

#[tokio::test]
async fn an_account_holds_a_bounded_number_of_pending_codes() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();

    for index in 0..MAX_PENDING_ACCOUNT_EMAIL_CODES {
        let address = format!("user-{:02}@example.com", index + 10);
        let (issuance, _) =
            issue(&repositories, account_id, &address, in_minutes(15)).await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let (issuance, _) = issue(
        &repositories,
        account_id,
        "user-02@example.com",
        in_minutes(15),
    )
    .await;
    let (other_account, _) = issue(
        &repositories,
        Uuid::new_v4(),
        "user-02@example.com",
        in_minutes(15),
    )
    .await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
    assert_eq!(other_account, AccountEmailCodeIssuance::Created);
}

#[tokio::test]
async fn a_code_is_bound_to_its_account() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (_, code) =
        issue(&repositories, account_id, address, in_minutes(15)).await;

    assert!(!consume(&repositories, Uuid::new_v4(), address, &code).await);
    assert!(consume(&repositories, account_id, address, &code).await);
    assert!(!consume(&repositories, account_id, address, &code).await);
}

#[tokio::test]
async fn the_bootstrap_lookup_ignores_account_codes() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (_, code) =
        issue(&repositories, account_id, address, in_minutes(15)).await;

    let bootstrap = repositories
        .invalidation
        .get_and_invalidate_email_ownership_code(&email(address), &code)
        .await
        .unwrap();

    assert!(matches!(bootstrap, FetchResponseKind::NotFound(_)));
    assert!(consume(&repositories, account_id, address, &code).await);
}

#[tokio::test]
async fn the_account_lookup_ignores_bootstrap_codes() {
    let repositories = repositories();
    let address = "user-02@example.com";
    let meta = EmailOwnershipTokenMeta::new(email(address));
    let code = meta.code.clone();

    repositories
        .registration
        .create_email_ownership_token(meta, in_minutes(15))
        .await
        .unwrap();

    assert!(!consume(&repositories, Uuid::new_v4(), address, &code).await);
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
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (_, code) =
        issue(&repositories, account_id, address, in_minutes(15)).await;
    exhaust(&repositories, account_id, address, &code).await;

    assert!(!consume(&repositories, account_id, address, &code).await);
}

#[tokio::test]
async fn spent_attempts_block_the_pair_but_not_other_accounts() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (_, code) =
        issue(&repositories, account_id, address, in_minutes(15)).await;
    exhaust(&repositories, account_id, address, &code).await;

    let (retry, _) =
        issue(&repositories, account_id, address, in_minutes(15)).await;
    let (later, _) =
        issue(&repositories, account_id, address, in_minutes(17)).await;
    let (other_account, _) =
        issue(&repositories, Uuid::new_v4(), address, in_minutes(17)).await;

    assert_eq!(retry, AccountEmailCodeIssuance::Throttled);
    assert_eq!(later, AccountEmailCodeIssuance::Throttled);
    assert_eq!(other_account, AccountEmailCodeIssuance::Created);
}

#[tokio::test]
async fn the_failures_of_several_accounts_block_the_address() {
    let repositories = repositories();
    let address = "user-02@example.com";
    let accounts = MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS
        / MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS as i64;

    for index in 0..accounts {
        let account_id = Uuid::new_v4();
        let (issuance, code) =
            issue(&repositories, account_id, address, in_minutes(15)).await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);

        if index == accounts - 1 {
            let (before, _) =
                issue(&repositories, Uuid::new_v4(), address, in_minutes(15))
                    .await;

            assert_eq!(before, AccountEmailCodeIssuance::Created);
        }

        exhaust(&repositories, account_id, address, &code).await;
    }

    let (other_account, _) =
        issue(&repositories, Uuid::new_v4(), address, in_minutes(15)).await;

    assert_eq!(other_account, AccountEmailCodeIssuance::Throttled);
}

#[tokio::test]
async fn a_superseded_code_is_refused_even_when_right() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (_, first) =
        issue(&repositories, account_id, address, in_minutes(15)).await;
    let (_, second) =
        issue(&repositories, account_id, address, in_minutes(17)).await;

    assert!(!consume(&repositories, account_id, address, &first).await);
    assert!(!consume(&repositories, account_id, address, &first).await);
    assert!(consume(&repositories, account_id, address, &second).await);
}

#[tokio::test]
async fn superseded_codes_still_count_toward_the_limits() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    for index in 0..MAX_PENDING_ACCOUNT_EMAIL_CODES {
        let (issuance, _) = issue(
            &repositories,
            account_id,
            address,
            in_minutes(15 + 2 * index),
        )
        .await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let (issuance, _) =
        issue(&repositories, account_id, address, in_minutes(30)).await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
}

#[tokio::test]
async fn reissuing_does_not_restore_spent_attempts() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let address = "user-02@example.com";

    let (_, code) =
        issue(&repositories, account_id, address, in_minutes(15)).await;
    let wrong =
        format!("{:08}", (code.parse::<u32>().unwrap() + 1) % 100_000_000);

    for _ in 1..MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS {
        assert!(!consume(&repositories, account_id, address, &wrong).await);
    }

    let (second, second_code) =
        issue(&repositories, account_id, address, in_minutes(17)).await;

    assert_eq!(second, AccountEmailCodeIssuance::Created);
    assert!(!consume(&repositories, account_id, address, &wrong).await);

    let (third, _) =
        issue(&repositories, account_id, address, in_minutes(19)).await;

    assert_eq!(third, AccountEmailCodeIssuance::Throttled);
    assert!(consume(&repositories, account_id, address, &second_code).await);
}

#[tokio::test]
async fn accounts_share_the_budget_of_one_address() {
    let repositories = repositories();
    let address = "user-02@example.com";

    for _ in 0..MAX_PENDING_ADDRESS_EMAIL_CODES {
        let (issuance, _) =
            issue(&repositories, Uuid::new_v4(), address, in_minutes(15)).await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let (issuance, _) =
        issue(&repositories, Uuid::new_v4(), address, in_minutes(15)).await;
    let (other_address, _) = issue(
        &repositories,
        Uuid::new_v4(),
        "user-03@example.com",
        in_minutes(15),
    )
    .await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
    assert_eq!(other_address, AccountEmailCodeIssuance::Created);
}

#[tokio::test]
async fn account_codes_have_eight_digits() {
    let repositories = repositories();
    let (_, code) = issue(
        &repositories,
        Uuid::new_v4(),
        "user-02@example.com",
        in_minutes(15),
    )
    .await;

    assert_eq!(code.len(), 8);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
}

#[tokio::test]
async fn an_exhausted_code_still_counts_toward_the_cap() {
    let repositories = repositories();
    let account_id = Uuid::new_v4();
    let exhausted = "user-02@example.com";

    let (_, code) =
        issue(&repositories, account_id, exhausted, in_minutes(15)).await;
    exhaust(&repositories, account_id, exhausted, &code).await;

    for index in 1..MAX_PENDING_ACCOUNT_EMAIL_CODES {
        let address = format!("user-{:02}@example.com", index + 10);
        let (issuance, _) =
            issue(&repositories, account_id, &address, in_minutes(15)).await;

        assert_eq!(issuance, AccountEmailCodeIssuance::Created);
    }

    let (issuance, _) = issue(
        &repositories,
        account_id,
        "user-09@example.com",
        in_minutes(15),
    )
    .await;

    assert_eq!(issuance, AccountEmailCodeIssuance::Throttled);
}

//! Live Postgres tests of the profile subjects added for the profile cache
//! eviction (PCE-09): tenant owners, a single user and a single guest user

use super::ProfileSubjectsFetchingSqlDbRepository;
use crate::models::config::{DbPool, DbPoolProvider};

use diesel::{
    connection::SimpleConnection,
    r2d2::{ConnectionManager, Pool},
    sql_query,
    sql_types::{Text, Uuid as SqlUuid},
    PgConnection, RunQueryDsl,
};
use myc_core::domain::entities::ProfileSubjectsFetching;
use std::sync::{Arc, Once};
use uuid::Uuid;

/// Same variable as the other live tests of this crate. Without it every
/// test below reports the skip and passes.
const DATABASE_URL_VAR: &str = "MYC_TEST_DATABASE_URL";

/// Own schema, so these tests never race the other live tests.
const SCHEMA: &str = "myc_profile_subjects_test";

/// The tables the queries go through, as `up.sql` creates them.
const TABLES: &str = r#"
    CREATE TABLE "user" (
        id UUID DEFAULT gen_random_uuid(),
        username VARCHAR(140) NOT NULL,
        email VARCHAR(140) NOT NULL,
        first_name VARCHAR(140) NOT NULL,
        last_name VARCHAR(140) NOT NULL,
        is_active BOOLEAN DEFAULT TRUE,
        is_principal BOOLEAN DEFAULT FALSE,
        created TIMESTAMPTZ DEFAULT now(),
        updated TIMESTAMPTZ DEFAULT NULL,
        mfa JSONB,
        account_id UUID DEFAULT NULL
    );
    CREATE TABLE owner_on_tenant (
        id UUID DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        owner_id UUID NOT NULL,
        guest_by VARCHAR NOT NULL,
        created TIMESTAMPTZ DEFAULT now(),
        updated TIMESTAMPTZ DEFAULT NULL
    );
    CREATE TABLE guest_user (
        id UUID DEFAULT gen_random_uuid(),
        email VARCHAR(255) NOT NULL,
        guest_role_id UUID NOT NULL,
        created TIMESTAMPTZ DEFAULT now(),
        updated TIMESTAMPTZ DEFAULT NULL,
        was_verified BOOLEAN DEFAULT FALSE
    );"#;

static PREPARE: Once = Once::new();

struct TestPool(DbPool);

impl DbPoolProvider for TestPool {
    fn get_pool(&self) -> DbPool {
        self.0.clone()
    }
}

fn live_repository() -> Option<ProfileSubjectsFetchingSqlDbRepository> {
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

    Some(ProfileSubjectsFetchingSqlDbRepository {
        db_config: Arc::new(TestPool(pool)),
    })
}

fn seed_user(repository: &ProfileSubjectsFetchingSqlDbRepository) -> Uuid {
    let user_id = Uuid::new_v4();

    sql_query(
        "INSERT INTO \"user\" (id, username, email, first_name, last_name) \
         VALUES ($1, $2, $2, 'First', 'Last')",
    )
    .bind::<SqlUuid, _>(user_id)
    .bind::<Text, _>(email_of(user_id))
    .execute(&mut repository.db_config.get_pool().get().unwrap())
    .unwrap();

    user_id
}

fn seed_owner(
    repository: &ProfileSubjectsFetchingSqlDbRepository,
    tenant_id: Uuid,
    owner_id: Uuid,
) {
    sql_query(
        "INSERT INTO owner_on_tenant (tenant_id, owner_id, guest_by) \
         VALUES ($1, $2, 'staff@example.com')",
    )
    .bind::<SqlUuid, _>(tenant_id)
    .bind::<SqlUuid, _>(owner_id)
    .execute(&mut repository.db_config.get_pool().get().unwrap())
    .unwrap();
}

fn seed_guest_user(
    repository: &ProfileSubjectsFetchingSqlDbRepository,
) -> Uuid {
    let guest_user_id = Uuid::new_v4();

    sql_query(
        "INSERT INTO guest_user (id, email, guest_role_id) \
         VALUES ($1, $2, $3)",
    )
    .bind::<SqlUuid, _>(guest_user_id)
    .bind::<Text, _>(email_of(guest_user_id))
    .bind::<SqlUuid, _>(Uuid::new_v4())
    .execute(&mut repository.db_config.get_pool().get().unwrap())
    .unwrap();

    guest_user_id
}

fn email_of(user_id: Uuid) -> String {
    format!("user-{}@example.com", user_id.simple())
}

#[tokio::test]
async fn tenant_owners_are_listed_sorted_and_deduplicated() {
    let Some(repository) = live_repository() else {
        return;
    };
    let (tenant_id, other_tenant_id) = (Uuid::new_v4(), Uuid::new_v4());
    let owner_01 = seed_user(&repository);
    let owner_02 = seed_user(&repository);
    let stranger = seed_user(&repository);
    seed_owner(&repository, tenant_id, owner_01);
    seed_owner(&repository, tenant_id, owner_02);
    seed_owner(&repository, tenant_id, owner_02);
    seed_owner(&repository, other_tenant_id, stranger);

    let mut expected = vec![email_of(owner_01), email_of(owner_02)];
    expected.sort();

    let emails = repository.emails_of_tenant_owners(tenant_id).await.unwrap();

    assert_eq!(emails, expected);
}

#[tokio::test]
async fn email_of_user_is_found_only_for_existing_users() {
    let Some(repository) = live_repository() else {
        return;
    };
    let user_id = seed_user(&repository);

    let found = repository.email_of_user(user_id).await.unwrap();
    let missing = repository.email_of_user(Uuid::new_v4()).await.unwrap();

    assert_eq!(found, Some(email_of(user_id)));
    assert_eq!(missing, None);
}

#[tokio::test]
async fn email_of_guest_user_is_found_only_for_existing_guest_users() {
    let Some(repository) = live_repository() else {
        return;
    };
    let guest_user_id = seed_guest_user(&repository);
    seed_guest_user(&repository);

    let found = repository.email_of_guest_user(guest_user_id).await.unwrap();
    let missing = repository
        .email_of_guest_user(Uuid::new_v4())
        .await
        .unwrap();

    assert_eq!(found, Some(email_of(guest_user_id)));
    assert_eq!(missing, None);
}

fn seed_account_user(
    repository: &ProfileSubjectsFetchingSqlDbRepository,
    account_id: Option<Uuid>,
) -> String {
    let user_id = Uuid::new_v4();

    sql_query(
        "INSERT INTO \"user\" (id, username, email, first_name, last_name,
            account_id)
         VALUES ($1, $2, $2, 'First', 'Last', $3)",
    )
    .bind::<SqlUuid, _>(user_id)
    .bind::<Text, _>(email_of(user_id))
    .bind::<diesel::sql_types::Nullable<SqlUuid>, _>(account_id)
    .execute(&mut repository.db_config.get_pool().get().unwrap())
    .unwrap();

    email_of(user_id)
}

#[tokio::test]
async fn emails_sharing_an_account_include_every_address_of_it() {
    let Some(repository) = live_repository() else {
        return;
    };
    let (account_id, other_account_id) = (Uuid::new_v4(), Uuid::new_v4());
    let address_01 = seed_account_user(&repository, Some(account_id));
    let address_02 = seed_account_user(&repository, Some(account_id));
    seed_account_user(&repository, Some(other_account_id));
    let without_account = seed_account_user(&repository, None);
    let unknown = "unknown@example.com".to_string();

    let mut expected = vec![
        address_01.clone(),
        address_02.clone(),
        without_account.clone(),
        unknown.clone(),
    ];
    expected.sort();

    let emails = repository
        .emails_sharing_account_with(&[address_01, without_account, unknown])
        .await
        .unwrap();

    assert_eq!(emails, expected);
}

#[tokio::test]
async fn no_emails_share_no_account() {
    let Some(repository) = live_repository() else {
        return;
    };

    let emails = repository.emails_sharing_account_with(&[]).await.unwrap();

    assert!(emails.is_empty());
}

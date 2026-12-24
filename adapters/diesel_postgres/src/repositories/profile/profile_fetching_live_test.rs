//! Live Postgres tests of the account profile (#315): every user of the
//! account is an owner, the signed-in address first (PROF-01, PROF-02)

use super::ProfileFetchingSqlDbRepository;
use crate::models::config::{DbPool, DbPoolProvider};

use diesel::{
    connection::SimpleConnection,
    r2d2::{ConnectionManager, Pool},
    sql_query,
    sql_types::{Bool, Text, Uuid as SqlUuid},
    PgConnection, RunQueryDsl,
};
use myc_core::domain::{
    dtos::{email::Email, profile::Profile},
    entities::ProfileFetching,
};
use mycelium_base::entities::FetchResponseKind;
use std::sync::{Arc, Once};
use uuid::Uuid;

/// Same variable as the other live tests of this crate. Without it every
/// test below reports the skip and passes.
const DATABASE_URL_VAR: &str = "MYC_TEST_DATABASE_URL";

/// Own schema, so these tests never race the other live tests.
const SCHEMA: &str = "myc_account_profile_test";

/// The tables the query goes through, as `up.sql` creates them.
const TABLES: &str = r#"
    CREATE TABLE account (
        id UUID DEFAULT gen_random_uuid(),
        name VARCHAR(256) NOT NULL,
        slug VARCHAR(256) NOT NULL,
        meta JSONB,
        account_type JSONB DEFAULT '{}'::JSONB,
        created TIMESTAMPTZ DEFAULT now(),
        created_by JSONB DEFAULT '{}'::JSONB,
        updated TIMESTAMPTZ DEFAULT NULL,
        updated_by JSONB DEFAULT '{}'::JSONB,
        is_active BOOLEAN DEFAULT TRUE,
        is_checked BOOLEAN DEFAULT FALSE,
        is_archived BOOLEAN DEFAULT FALSE,
        is_deleted BOOLEAN DEFAULT FALSE,
        is_default BOOLEAN DEFAULT FALSE,
        tenant_id UUID DEFAULT NULL
    );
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
    );"#;

static PREPARE: Once = Once::new();

struct TestPool(DbPool);

impl DbPoolProvider for TestPool {
    fn get_pool(&self) -> DbPool {
        self.0.clone()
    }
}

fn live_repository() -> Option<ProfileFetchingSqlDbRepository> {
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

    Some(ProfileFetchingSqlDbRepository {
        db_config: Arc::new(TestPool(pool)),
    })
}

fn connection(
    repository: &ProfileFetchingSqlDbRepository,
) -> diesel::r2d2::PooledConnection<ConnectionManager<PgConnection>> {
    repository.db_config.get_pool().get().unwrap()
}

fn seed_account(repository: &ProfileFetchingSqlDbRepository) -> Uuid {
    let account_id = Uuid::new_v4();

    sql_query(
        "INSERT INTO account (id, name, slug, account_type)
         VALUES ($1, 'Account 01', $1::text, '\"user\"'::jsonb)",
    )
    .bind::<SqlUuid, _>(account_id)
    .execute(&mut connection(repository))
    .unwrap();

    account_id
}

/// Inserts a user of the account created `age` ago
fn seed_user(
    repository: &ProfileFetchingSqlDbRepository,
    address: &str,
    account_id: Uuid,
    is_principal: bool,
    age: &str,
) -> Uuid {
    let user_id = Uuid::new_v4();

    sql_query(
        "INSERT INTO \"user\" (id, username, email, first_name, last_name,
            account_id, is_principal, created)
         VALUES ($1, 'user-01', $2, 'User', 'One', $3, $4,
            now() - $5::interval)",
    )
    .bind::<SqlUuid, _>(user_id)
    .bind::<Text, _>(address)
    .bind::<SqlUuid, _>(account_id)
    .bind::<Bool, _>(is_principal)
    .bind::<Text, _>(age)
    .execute(&mut connection(repository))
    .unwrap();

    user_id
}

/// A fresh address per call: the tests share the schema
fn unique_address() -> String {
    format!("user-{}@example.com", Uuid::new_v4().simple())
}

async fn profile_of(
    repository: &ProfileFetchingSqlDbRepository,
    address: &str,
) -> Profile {
    match repository
        .get_from_email(Email::from_string(address.to_string()).unwrap())
        .await
        .unwrap()
    {
        FetchResponseKind::Found(profile) => profile,
        FetchResponseKind::NotFound(_) => panic!("expected a profile"),
    }
}

fn owner_ids(profile: &Profile) -> Vec<Uuid> {
    profile.owners.iter().map(|owner| owner.id).collect()
}

#[tokio::test]
async fn a_secondary_address_resolves_to_the_active_account_profile() {
    let Some(repository) = live_repository() else {
        return;
    };
    let account_id = seed_account(&repository);
    let (principal, older, newer) =
        (unique_address(), unique_address(), unique_address());
    let principal_id =
        seed_user(&repository, &principal, account_id, true, "1 second");
    let older_id =
        seed_user(&repository, &older, account_id, false, "30 seconds");
    let newer_id =
        seed_user(&repository, &newer, account_id, false, "20 seconds");

    let profile = profile_of(&repository, &newer).await;

    assert_eq!(profile.acc_id, account_id);
    assert!(profile.owner_is_active);
    assert_eq!(owner_ids(&profile), vec![newer_id, principal_id, older_id]);
    assert_eq!(profile.owners[0].email, newer);
    assert!(profile.owners[1].is_principal);

    let profile = profile_of(&repository, &principal).await;

    assert!(profile.owner_is_active);
    assert_eq!(owner_ids(&profile), vec![principal_id, older_id, newer_id]);
}

#[tokio::test]
async fn an_account_without_principal_stays_inactive() {
    let Some(repository) = live_repository() else {
        return;
    };
    let account_id = seed_account(&repository);
    let address = unique_address();
    seed_user(&repository, &address, account_id, false, "1 second");

    let profile = profile_of(&repository, &address).await;

    assert_eq!(profile.owners.len(), 1);
    assert!(!profile.owner_is_active);
}

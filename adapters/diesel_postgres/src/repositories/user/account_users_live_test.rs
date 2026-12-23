//! Live Postgres tests of the account users ports (#315): listing, principal
//! lookup, attaching a secondary address and transferring the principal

use super::{
    UserFetchingSqlDbRepository, UserRegistrationSqlDbRepository,
    UserUpdatingSqlDbRepository,
};
use crate::models::config::{DbPool, DbPoolProvider};

use diesel::{
    connection::SimpleConnection,
    dsl::sql,
    r2d2::{ConnectionManager, Pool},
    sql_query,
    sql_types::{BigInt, Bool, Nullable, Text, Uuid as SqlUuid},
    PgConnection, RunQueryDsl,
};
use myc_core::domain::{
    dtos::{
        email::Email,
        secondary_user_attachment::SecondaryUserAttachment,
        user::{Provider, Totp},
    },
    entities::{UserFetching, UserRegistration, UserUpdating},
};
use mycelium_base::{dtos::Parent, entities::FetchResponseKind};
use std::sync::{Arc, Once};
use uuid::Uuid;

/// Same variable as the other live tests of this crate. Without it every
/// test below reports the skip and passes.
const DATABASE_URL_VAR: &str = "MYC_TEST_DATABASE_URL";

/// Own schema, so these tests never race the other live tests.
const SCHEMA: &str = "myc_account_users_test";

const MIGRATION: &str = include_str!(
    "../../../sql/migrations/20261223_01_account_secondary_emails.sql"
);

/// The tables the ports touch, as `up.sql` creates them before the
/// migration
const TABLES: &str = r#"
    CREATE TABLE "user" (
        id UUID DEFAULT gen_random_uuid() PRIMARY KEY,
        username VARCHAR(140) NOT NULL,
        email VARCHAR(140) NOT NULL,
        first_name VARCHAR(140) NOT NULL,
        last_name VARCHAR(140) NOT NULL,
        is_active BOOLEAN DEFAULT TRUE,
        is_principal BOOLEAN DEFAULT FALSE,
        created TIMESTAMPTZ DEFAULT now(),
        updated TIMESTAMPTZ DEFAULT NULL,
        mfa JSONB,
        account_id UUID DEFAULT NULL,
        CONSTRAINT unique_email_account UNIQUE (email, account_id)
    );
    CREATE TABLE identity_provider (
        user_id UUID PRIMARY KEY REFERENCES "user" (id) ON DELETE CASCADE,
        name VARCHAR(255) DEFAULT NULL
    );
    CREATE TABLE known_device (
        id UUID PRIMARY KEY,
        user_id UUID NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
        device_id_digest TEXT,
        fingerprint TEXT NOT NULL,
        channel TEXT NOT NULL,
        first_seen_at TIMESTAMPTZ NOT NULL,
        last_seen_at TIMESTAMPTZ NOT NULL,
        last_country_code TEXT
    );
    CREATE UNIQUE INDEX known_device_user_digest_idx
        ON known_device (user_id, device_id_digest)
        WHERE device_id_digest IS NOT NULL;
    CREATE TABLE login_event (
        id UUID PRIMARY KEY,
        user_id UUID NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
        device_id_digest TEXT,
        fingerprint TEXT NOT NULL,
        ip TEXT,
        user_agent TEXT,
        channel TEXT NOT NULL,
        country_code TEXT,
        city TEXT,
        is_new_device BOOLEAN NOT NULL,
        alert_sent BOOLEAN NOT NULL DEFAULT false,
        created_at TIMESTAMPTZ NOT NULL
    );"#;

const TOTP: &str = r#"{"totp":{"enabled":{"verified":true,"issuer":"service-01","secret":"secret-01"}}}"#;

static PREPARE: Once = Once::new();

struct TestPool(DbPool);

impl DbPoolProvider for TestPool {
    fn get_pool(&self) -> DbPool {
        self.0.clone()
    }
}

struct Repositories {
    pool: DbPool,
    fetching: UserFetchingSqlDbRepository,
    registration: UserRegistrationSqlDbRepository,
    updating: UserUpdatingSqlDbRepository,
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
                 CREATE SCHEMA {SCHEMA}; {TABLES} {}",
                MIGRATION.replace("public.user", "\"user\"")
            ))
            .expect("failed to prepare the test schema");
    });

    let db_config: Arc<dyn DbPoolProvider> = Arc::new(TestPool(pool.clone()));

    Some(Repositories {
        pool,
        fetching: UserFetchingSqlDbRepository {
            db_config: db_config.clone(),
        },
        registration: UserRegistrationSqlDbRepository {
            db_config: db_config.clone(),
        },
        updating: UserUpdatingSqlDbRepository { db_config },
    })
}

/// A fresh address per call: the tests share the schema
fn unique_address() -> String {
    format!("user-{}@example.com", Uuid::new_v4().simple())
}

fn email(address: &str) -> Email {
    Email::from_string(address.to_string()).unwrap()
}

/// Inserts a user (and its identity provider row) created `age` ago; a
/// principal gets an enabled TOTP
fn seed_user(
    conn: &mut PgConnection,
    address: &str,
    account_id: Option<Uuid>,
    is_principal: bool,
    age: &str,
) -> Uuid {
    let user_id = Uuid::new_v4();

    sql_query(
        "INSERT INTO \"user\" (id, username, email, first_name, last_name,
            account_id, is_principal, mfa, created)
         VALUES ($1, 'user-01', $2, 'User', 'One', $3, $4,
            CASE WHEN $4 THEN $5::jsonb END, now() - $6::interval)",
    )
    .bind::<SqlUuid, _>(user_id)
    .bind::<Text, _>(address)
    .bind::<Nullable<SqlUuid>, _>(account_id)
    .bind::<Bool, _>(is_principal)
    .bind::<Text, _>(TOTP)
    .bind::<Text, _>(age)
    .execute(conn)
    .unwrap();

    sql_query("INSERT INTO identity_provider (user_id) VALUES ($1)")
        .bind::<SqlUuid, _>(user_id)
        .execute(conn)
        .unwrap();

    user_id
}

fn seed_device(conn: &mut PgConnection, user_id: Uuid, digest: &str) {
    sql_query(
        "INSERT INTO known_device (id, user_id, device_id_digest, fingerprint,
            channel, first_seen_at, last_seen_at)
         VALUES (gen_random_uuid(), $1, $2, $2, 'hostedLogin', now(), now())",
    )
    .bind::<SqlUuid, _>(user_id)
    .bind::<Text, _>(digest)
    .execute(conn)
    .unwrap();
}

fn seed_login_event(conn: &mut PgConnection, user_id: Uuid) {
    sql_query(
        "INSERT INTO login_event (id, user_id, fingerprint, channel,
            is_new_device, created_at)
         VALUES (gen_random_uuid(), $1, 'fingerprint-01', 'hostedLogin',
            false, now())",
    )
    .bind::<SqlUuid, _>(user_id)
    .execute(conn)
    .unwrap();
}

fn devices_of(conn: &mut PgConnection, user_id: Uuid) -> Vec<String> {
    diesel::select(sql::<Nullable<diesel::sql_types::Array<Text>>>(&format!(
        "(SELECT array_agg(device_id_digest ORDER BY device_id_digest)
          FROM known_device WHERE user_id = '{user_id}')"
    )))
    .get_result::<Option<Vec<String>>>(conn)
    .unwrap()
    .unwrap_or_default()
}

fn events_of(conn: &mut PgConnection, user_id: Uuid) -> i64 {
    diesel::select(sql::<BigInt>(&format!(
        "(SELECT count(*) FROM login_event WHERE user_id = '{user_id}')"
    )))
    .get_result(conn)
    .unwrap()
}

/// An account with a secondary created first and a principal (with TOTP)
fn seed_two_user_account(conn: &mut PgConnection) -> (Uuid, Uuid, Uuid) {
    let account_id = Uuid::new_v4();
    let secondary =
        seed_user(conn, &unique_address(), Some(account_id), false, "2 days");
    let principal =
        seed_user(conn, &unique_address(), Some(account_id), true, "1 day");

    (account_id, principal, secondary)
}

#[tokio::test]
async fn account_users_list_the_principal_first() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let conn = &mut repositories.pool.get().unwrap();
    let (account_id, principal, secondary) = seed_two_user_account(conn);

    let users = repositories
        .fetching
        .list_account_users(account_id)
        .await
        .unwrap();
    let ids: Vec<_> = users.iter().map(|user| user.id.unwrap()).collect();

    assert_eq!(ids, vec![principal, secondary]);
    assert!(matches!(
        users[0].mfa().totp,
        Totp::Enabled { secret: Some(ref secret), .. } if secret == "REDACTED"
    ));

    let FetchResponseKind::Found(found) = repositories
        .fetching
        .get_not_redacted_principal_of_account(account_id)
        .await
        .unwrap()
    else {
        panic!("expected the principal");
    };

    assert_eq!(found.id, Some(principal));
    assert!(matches!(
        found.mfa().totp,
        Totp::Enabled { secret: Some(ref secret), .. } if secret == "secret-01"
    ));
}

#[tokio::test]
async fn an_account_without_principal_has_none() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let conn = &mut repositories.pool.get().unwrap();
    let account_id = Uuid::new_v4();
    seed_user(conn, &unique_address(), Some(account_id), false, "0 s");

    let response = repositories
        .fetching
        .get_not_redacted_principal_of_account(account_id)
        .await
        .unwrap();

    assert!(matches!(response, FetchResponseKind::NotFound(_)));
}

#[tokio::test]
async fn a_new_address_becomes_a_secondary_user() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let conn = &mut repositories.pool.get().unwrap();
    let (account_id, _, _) = seed_two_user_account(conn);

    let SecondaryUserAttachment::Attached(user) = repositories
        .registration
        .attach_secondary_user(account_id, email(&unique_address()))
        .await
        .unwrap()
    else {
        panic!("expected the address to be attached");
    };

    assert!(!user.is_principal());
    assert!(user.is_active);
    assert_eq!(user.provider(), Some(Provider::Internal));
    assert!(matches!(user.account, Some(Parent::Id(id)) if id == account_id));
}

#[tokio::test]
async fn an_orphan_user_is_absorbed_without_its_second_factor() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let conn = &mut repositories.pool.get().unwrap();
    let (account_id, _, _) = seed_two_user_account(conn);
    let address = unique_address();
    let orphan = seed_user(conn, &address, None, true, "3 days");
    let younger = seed_user(conn, &address, None, false, "1 day");
    seed_device(conn, orphan, "device-01");

    let SecondaryUserAttachment::Attached(user) = repositories
        .registration
        .attach_secondary_user(account_id, email(&address))
        .await
        .unwrap()
    else {
        panic!("expected the orphan to be attached");
    };

    assert_eq!(user.id, Some(orphan));
    assert!(!user.is_principal());
    assert_eq!(user.mfa().totp, Totp::Disabled);
    assert!(devices_of(conn, orphan).is_empty());

    let FetchResponseKind::Found(left) =
        repositories.fetching.get_user_by_id(younger).await.unwrap()
    else {
        panic!("expected the younger orphan to stay");
    };

    assert!(left.account.is_none());
}

#[tokio::test]
async fn an_address_of_another_account_is_taken() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let conn = &mut repositories.pool.get().unwrap();
    let (account_id, _, _) = seed_two_user_account(conn);
    let address = unique_address();
    seed_user(conn, &address, None, false, "3 days");
    seed_user(conn, &address, Some(Uuid::new_v4()), true, "1 day");

    let orphan_attempt = repositories
        .registration
        .attach_secondary_user(account_id, email(&address))
        .await
        .unwrap();

    let (_, _, secondary) = seed_two_user_account(conn);
    let FetchResponseKind::Found(other) = repositories
        .fetching
        .get_user_by_id(secondary)
        .await
        .unwrap()
    else {
        panic!("expected the secondary user");
    };
    let insert_attempt = repositories
        .registration
        .attach_secondary_user(account_id, other.email)
        .await
        .unwrap();

    assert!(matches!(
        orphan_attempt,
        SecondaryUserAttachment::AddressTaken
    ));
    assert!(matches!(
        insert_attempt,
        SecondaryUserAttachment::AddressTaken
    ));
}

#[tokio::test]
async fn the_principal_moves_with_its_second_factor_and_history() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let conn = &mut repositories.pool.get().unwrap();
    let (account_id, principal, secondary) = seed_two_user_account(conn);
    seed_device(conn, principal, "device-01");
    seed_device(conn, principal, "device-02");
    seed_device(conn, secondary, "device-02");
    seed_login_event(conn, principal);

    let moved = repositories
        .updating
        .transfer_principal(account_id, secondary)
        .await
        .unwrap();

    assert!(moved);
    assert!(devices_of(conn, principal).is_empty());
    assert_eq!(devices_of(conn, secondary), vec!["device-01", "device-02"]);
    assert_eq!(events_of(conn, principal), 0);
    assert_eq!(events_of(conn, secondary), 1);

    let FetchResponseKind::Found(new_principal) = repositories
        .fetching
        .get_not_redacted_principal_of_account(account_id)
        .await
        .unwrap()
    else {
        panic!("expected the new principal");
    };

    assert_eq!(new_principal.id, Some(secondary));
    assert!(matches!(new_principal.mfa().totp, Totp::Enabled { .. }));

    let users = repositories
        .fetching
        .list_account_users(account_id)
        .await
        .unwrap();

    assert_eq!(users[1].id, Some(principal));
    assert_eq!(users[1].mfa().totp, Totp::Disabled);
}

#[tokio::test]
async fn only_a_secondary_user_of_the_account_becomes_principal() {
    let Some(repositories) = live_repositories() else {
        return;
    };
    let conn = &mut repositories.pool.get().unwrap();
    let (account_id, principal, _) = seed_two_user_account(conn);
    let (_, _, foreign) = seed_two_user_account(conn);
    let updating = &repositories.updating;

    assert!(!updating
        .transfer_principal(account_id, principal)
        .await
        .unwrap());
    assert!(!updating
        .transfer_principal(account_id, foreign)
        .await
        .unwrap());
}

//! Live Postgres tests of account secondary emails (#315): migration
//! 20261223_01 keeps an email on at most one account, and the lookups by
//! email prefer the row with an account over a row without one

use super::{UserFetchingSqlDbRepository, UserRegistrationSqlDbRepository};
use crate::models::config::{DbPool, DbPoolProvider};

use chrono::Local;
use diesel::{
    connection::SimpleConnection,
    r2d2::{ConnectionManager, Pool},
    result::Error as DieselError,
    sql_query,
    sql_types::{Nullable, Text, Uuid as SqlUuid},
    Connection, PgConnection, RunQueryDsl,
};
use myc_core::domain::{
    dtos::{
        email::Email,
        user::{Provider, User},
    },
    entities::{UserFetching, UserRegistration},
};
use mycelium_base::{
    dtos::Parent,
    entities::{FetchResponseKind, GetOrCreateResponseKind},
};
use std::sync::{Arc, Once};
use uuid::Uuid;

/// Same variable as the other live tests of this crate. Without it every
/// test below reports the skip and passes.
const DATABASE_URL_VAR: &str = "MYC_TEST_DATABASE_URL";

/// Own schema, so these tests never race the other live tests.
const SCHEMA: &str = "myc_account_email_test";

const MIGRATION: &str = include_str!(
    "../../../sql/migrations/20261223_01_account_secondary_emails.sql"
);

/// The tables the migration and the lookups touch, as `up.sql` created them
/// before the migration
const TABLES: &str = r#"
    DROP TABLE IF EXISTS login_event, identity_provider, "user";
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
        user_id UUID PRIMARY KEY,
        name VARCHAR(255) DEFAULT NULL
    );
    CREATE TABLE login_event (id UUID PRIMARY KEY);"#;

static PREPARE: Once = Once::new();

struct TestPool(DbPool);

impl DbPoolProvider for TestPool {
    fn get_pool(&self) -> DbPool {
        self.0.clone()
    }
}

/// The migration as written, on this schema's `user` table
fn migration() -> String {
    MIGRATION.replace("public.user", "\"user\"")
}

/// The pool on the prepared schema, with the migration applied twice (it
/// must be idempotent)
fn live_pool() -> Option<DbPool> {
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
        let conn = &mut pool.get().expect("failed to take a test connection");

        conn.batch_execute(&format!(
            "CREATE SCHEMA IF NOT EXISTS {SCHEMA}; {TABLES}"
        ))
        .expect("failed to prepare the test schema");

        for _ in 0..2 {
            conn.batch_execute(&migration())
                .expect("failed to apply the migration");
        }
    });

    Some(pool)
}

fn unique_email(prefix: &str) -> String {
    format!("{prefix}-{}@example.com", Uuid::new_v4().simple())
}

/// Inserts a user (and its identity provider row) created `age` ago
fn insert_user(
    conn: &mut PgConnection,
    email: &str,
    account_id: Option<Uuid>,
    age: &str,
) -> Result<Uuid, DieselError> {
    let user_id = Uuid::new_v4();

    sql_query(
        "INSERT INTO \"user\"
            (id, username, email, first_name, last_name, account_id, created)
         VALUES ($1, 'user-01', $2, 'User', 'One', $3, now() - $4::interval)",
    )
    .bind::<SqlUuid, _>(user_id)
    .bind::<Text, _>(email)
    .bind::<Nullable<SqlUuid>, _>(account_id)
    .bind::<Text, _>(age)
    .execute(conn)?;

    sql_query("INSERT INTO identity_provider (user_id) VALUES ($1)")
        .bind::<SqlUuid, _>(user_id)
        .execute(conn)?;

    Ok(user_id)
}

#[tokio::test]
async fn an_email_belongs_to_at_most_one_account() {
    let Some(pool) = live_pool() else { return };
    let conn = &mut pool.get().unwrap();
    let email = unique_email("user-01");

    insert_user(conn, &email, Some(Uuid::new_v4()), "0 s").unwrap();
    let error = insert_user(conn, &email, Some(Uuid::new_v4()), "0 s")
        .unwrap_err()
        .to_string();

    assert!(
        error.contains("unique_user_email_with_account"),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn rows_without_an_account_may_share_an_email() {
    let Some(pool) = live_pool() else { return };
    let conn = &mut pool.get().unwrap();
    let email = unique_email("user-02");

    insert_user(conn, &email, None, "0 s").unwrap();
    insert_user(conn, &email, None, "0 s").unwrap();
    insert_user(conn, &email, Some(Uuid::new_v4()), "0 s").unwrap();
}

#[tokio::test]
async fn the_migration_stops_on_an_email_held_by_two_accounts() {
    let Some(pool) = live_pool() else { return };
    let conn = &mut pool.get().unwrap();
    let email = unique_email("user-03");

    let outcome = conn.transaction::<(), DieselError, _>(|conn| {
        conn.batch_execute("DROP INDEX unique_user_email_with_account")?;
        insert_user(conn, &email, Some(Uuid::new_v4()), "0 s")?;
        insert_user(conn, &email, Some(Uuid::new_v4()), "0 s")?;

        let error = conn.batch_execute(&migration()).unwrap_err().to_string();
        assert!(
            error.contains("1 email(s) belong to more than one account"),
            "unexpected error: {error}"
        );

        Err(DieselError::RollbackTransaction)
    });

    assert!(matches!(outcome, Err(DieselError::RollbackTransaction)));
}

/// An orphan row (no account, created first) and the account row of the
/// same email
fn seed_orphan_and_account_row(pool: &DbPool) -> (String, Uuid, Uuid) {
    let conn = &mut pool.get().unwrap();
    let email = unique_email("user-04");
    let account_id = Uuid::new_v4();

    insert_user(conn, &email, None, "1 day").unwrap();
    let user_id = insert_user(conn, &email, Some(account_id), "0 s").unwrap();

    (email, user_id, account_id)
}

fn found_id(response: FetchResponseKind<User, String>) -> Option<Uuid> {
    let FetchResponseKind::Found(user) = response else {
        panic!("expected the user to be found");
    };

    user.id
}

#[tokio::test]
async fn lookups_by_email_prefer_the_row_with_an_account() {
    let Some(pool) = live_pool() else { return };
    let (email, user_id, account_id) = seed_orphan_and_account_row(&pool);
    let db_config: Arc<dyn DbPoolProvider> = Arc::new(TestPool(pool));
    let fetching = UserFetchingSqlDbRepository {
        db_config: db_config.clone(),
    };
    let email = Email::from_string(email).unwrap();

    let redacted = fetching.get_user_by_email(email.clone()).await.unwrap();
    let not_redacted = fetching
        .get_not_redacted_user_by_email(email.clone())
        .await
        .unwrap();

    assert_eq!(found_id(redacted), Some(user_id));
    assert_eq!(found_id(not_redacted), Some(user_id));

    let response = UserRegistrationSqlDbRepository { db_config }
        .get_or_create(User::new(
            None,
            "user-04".into(),
            email,
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            Some(Provider::Internal),
        ))
        .await
        .unwrap();

    let GetOrCreateResponseKind::NotCreated(user, _) = response else {
        panic!("expected the existing user");
    };
    assert_eq!(user.id, Some(user_id));
    assert!(matches!(user.account, Some(Parent::Id(id)) if id == account_id));
}

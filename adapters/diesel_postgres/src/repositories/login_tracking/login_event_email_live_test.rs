//! Live Postgres test of the address recorded by a login event (#315):
//! `login_event.email` round-trips, and older rows without it read back as
//! `None`

use super::{
    LoginEventFetchingSqlDbRepository, LoginEventRegistrationSqlDbRepository,
};
use crate::models::config::{DbPool, DbPoolProvider};

use chrono::{DateTime, Utc};
use diesel::{
    connection::SimpleConnection,
    r2d2::{ConnectionManager, Pool},
    PgConnection,
};
use myc_core::domain::{
    dtos::{
        email::Email,
        login_tracking::{
            BrowserFamily, DeviceFingerprint, LoginChannel, LoginEvent,
            OsFamily,
        },
    },
    entities::{LoginEventFetching, LoginEventRegistration},
};
use mycelium_base::entities::FetchManyResponseKind;
use std::sync::{Arc, Once};
use uuid::Uuid;

/// Same variable as the other live tests of this crate. Without it the test
/// reports the skip and passes.
const DATABASE_URL_VAR: &str = "MYC_TEST_DATABASE_URL";

/// Own schema, so this test never races the other live tests.
const SCHEMA: &str = "myc_login_event_email_test";

/// `login_event` as `up.sql` created it before migration 20261223_01, then
/// the migration's column
const TABLES: &str = r#"
    DROP TABLE IF EXISTS login_event;
    CREATE TABLE login_event (
        id               UUID        PRIMARY KEY,
        user_id          UUID        NOT NULL,
        device_id_digest TEXT,
        fingerprint      TEXT        NOT NULL,
        ip               TEXT,
        user_agent       TEXT,
        channel          TEXT        NOT NULL,
        country_code     TEXT,
        city             TEXT,
        is_new_device    BOOLEAN     NOT NULL,
        alert_sent       BOOLEAN     NOT NULL DEFAULT false,
        created_at       TIMESTAMPTZ NOT NULL
    );
    ALTER TABLE login_event ADD COLUMN IF NOT EXISTS email TEXT;"#;

static PREPARE: Once = Once::new();

struct TestPool(DbPool);

impl DbPoolProvider for TestPool {
    fn get_pool(&self) -> DbPool {
        self.0.clone()
    }
}

fn live_pool() -> Option<DbPool> {
    let Ok(url) = std::env::var(DATABASE_URL_VAR) else {
        eprintln!("skipping: set {DATABASE_URL_VAR} to run the live tests");
        return None;
    };

    let separator = if url.contains('?') { '&' } else { '?' };
    let url = format!("{url}{separator}options=-csearch_path%3D{SCHEMA}");
    let pool = Pool::builder()
        .max_size(2)
        .build(ConnectionManager::<PgConnection>::new(url))
        .expect("failed to build the test pool");

    PREPARE.call_once(|| {
        pool.get()
            .expect("failed to take a test connection")
            .batch_execute(&format!(
                "CREATE SCHEMA IF NOT EXISTS {SCHEMA}; {TABLES}"
            ))
            .expect("failed to prepare the test schema");
    });

    Some(pool)
}

fn event(user_id: Uuid, email: Option<&str>, seconds: i64) -> LoginEvent {
    LoginEvent {
        id: Uuid::new_v4(),
        user_id,
        device_id_digest: None,
        fingerprint: DeviceFingerprint {
            browser_family: BrowserFamily::Firefox,
            os_family: OsFamily::Linux,
        },
        ip: None,
        user_agent: None,
        channel: LoginChannel::HostedLogin,
        location: None,
        is_new_device: true,
        alert_sent: false,
        created_at: DateTime::<Utc>::from_timestamp(seconds, 0).unwrap(),
        email: email.map(|email| Email::from_string(email.into()).unwrap()),
    }
}

#[tokio::test]
async fn login_event_round_trips_the_address_used() {
    let Some(pool) = live_pool() else {
        return;
    };
    let db_config: Arc<dyn DbPoolProvider> = Arc::new(TestPool(pool));
    let registration = LoginEventRegistrationSqlDbRepository {
        db_config: db_config.clone(),
    };
    let fetching = LoginEventFetchingSqlDbRepository { db_config };
    let user_id = Uuid::new_v4();
    let with_email = event(user_id, Some("user-02@example.com"), 2_000);
    let without_email = event(user_id, None, 1_000);

    registration.create(with_email.clone()).await.unwrap();
    registration.create(without_email.clone()).await.unwrap();

    let FetchManyResponseKind::FoundPaginated { records, .. } =
        fetching.list_by_user(user_id, 10, 0).await.unwrap()
    else {
        panic!("expected a paginated result");
    };

    assert_eq!(records, vec![with_email, without_email]);
}

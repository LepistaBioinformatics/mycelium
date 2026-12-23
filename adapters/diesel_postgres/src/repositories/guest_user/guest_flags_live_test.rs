//! Live Postgres tests of the guest flags (#264): written through the
//! repositories, read back as plain strings through `licensed_resources`, by
//! email and in the per-account listing; changed in place under a row lock
//! (#281), with an optional `ifMatch` precondition (#284)

use super::{
    GuestUserFetchingSqlDbRepository,
    GuestUserOnAccountFetchingSqlDbRepository,
    GuestUserOnAccountUpdatingSqlDbRepository,
};
use crate::{
    models::config::{DbPool, DbPoolProvider},
    repositories::LicensedResourcesFetchingSqlDbRepository,
};

use chrono::Local;
use diesel::{
    connection::SimpleConnection,
    r2d2::{ConnectionManager, Pool},
    sql_query,
    sql_types::{Text, Uuid as SqlUuid},
    PgConnection, QueryableByName, RunQueryDsl,
};
use myc_core::domain::{
    dtos::{
        email::Email,
        guest_flags_change::{GuestFlags, GuestFlagsChange},
        guest_flags_etag::GuestFlagsEtag,
        guest_flags_transition::GuestFlagsTransition,
        guest_user_on_account::GuestUserOnAccount,
        native_error_codes::NativeErrorCodes,
    },
    entities::{
        GuestUserFetching, GuestUserOnAccountFetching,
        GuestUserOnAccountUpdating, LicensedResourcesFetching,
    },
};
use mycelium_base::{
    entities::{
        FetchManyResponseKind, FetchResponseKind, UpdatingResponseKind,
    },
    utils::errors::MappedErrors,
};
use std::sync::{Arc, Once};
use uuid::Uuid;

/// Same variable as the other live tests of this crate. Without it every
/// test below reports the skip and passes.
const DATABASE_URL_VAR: &str = "MYC_TEST_DATABASE_URL";

/// Own schema, so these tests never race the other live tests.
const SCHEMA: &str = "myc_guest_flags_test";

/// The tables and the view the flags go through, as `up.sql` creates them.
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
    CREATE TABLE guest_role (
        id UUID DEFAULT gen_random_uuid(),
        name VARCHAR(140) NOT NULL,
        slug VARCHAR(140) NOT NULL,
        description VARCHAR(255),
        permission INT DEFAULT 0,
        system BOOLEAN DEFAULT FALSE NOT NULL,
        created TIMESTAMPTZ DEFAULT now(),
        updated TIMESTAMPTZ DEFAULT NULL
    );
    CREATE TABLE guest_user (
        id UUID DEFAULT gen_random_uuid(),
        email VARCHAR NOT NULL,
        guest_role_id UUID NOT NULL,
        created TIMESTAMPTZ DEFAULT now(),
        updated TIMESTAMPTZ DEFAULT NULL,
        was_verified BOOLEAN DEFAULT FALSE
    );
    CREATE TABLE guest_user_on_account (
        guest_user_id UUID NOT NULL,
        account_id UUID NOT NULL,
        created TIMESTAMPTZ DEFAULT now(),
        permit_flags TEXT[],
        deny_flags TEXT[]
    );
    CREATE OR REPLACE VIEW licensed_resources AS
    SELECT DISTINCT
        ac.id AS acc_id,
        ac.name AS acc_name,
        ac.is_default AS is_acc_std,
        gr.id AS gr_id,
        gr.slug AS gr_slug,
        gr.permission AS gr_perm,
        gu.email AS gu_email,
        gu.was_verified AS gu_verified,
        ac.tenant_id AS tenant_id,
        ga.permit_flags AS permit_flags,
        ga.deny_flags AS deny_flags
    FROM guest_user_on_account AS ga
    JOIN guest_user AS gu ON ga.guest_user_id = gu.id
    JOIN guest_role AS gr ON gr.id = gu.guest_role_id
    JOIN account AS ac ON ac.id = ga.account_id
    WHERE ac.is_deleted = FALSE
    ORDER BY gu_email, gr_slug, acc_id, gr_id;"#;

static PREPARE: Once = Once::new();

struct TestPool(DbPool);

impl DbPoolProvider for TestPool {
    fn get_pool(&self) -> DbPool {
        self.0.clone()
    }
}

fn live_pool() -> Option<Arc<dyn DbPoolProvider>> {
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

    Some(Arc::new(TestPool(pool)))
}

/// One account, one role and two guests of that role on the account
struct Guests {
    db: Arc<dyn DbPoolProvider>,
    account_id: Uuid,
    role_id: Uuid,
    guest_01: (Uuid, String),
    guest_02: (Uuid, String),
}

fn seed_guests(db: Arc<dyn DbPoolProvider>) -> Guests {
    let conn = &mut db.get_pool().get().unwrap();
    let (account_id, role_id) = (Uuid::new_v4(), Uuid::new_v4());
    let run = Uuid::new_v4().simple().to_string();
    let guest_01 = (Uuid::new_v4(), format!("guest-01-{run}@example.com"));
    let guest_02 = (Uuid::new_v4(), format!("guest-02-{run}@example.com"));

    sql_query(
        "INSERT INTO account (id, name, slug) \
         VALUES ($1, 'Account 01', 'account-01')",
    )
    .bind::<SqlUuid, _>(account_id)
    .execute(conn)
    .unwrap();

    sql_query(
        "INSERT INTO guest_role (id, name, slug) \
         VALUES ($1, 'Role 01', 'role-01')",
    )
    .bind::<SqlUuid, _>(role_id)
    .execute(conn)
    .unwrap();

    for (guest_user_id, email) in [&guest_01, &guest_02] {
        sql_query(
            "WITH guest AS (
                INSERT INTO guest_user (id, email, guest_role_id)
                VALUES ($1, $2, $3) RETURNING id
             )
             INSERT INTO guest_user_on_account (guest_user_id, account_id)
             SELECT id, $4 FROM guest",
        )
        .bind::<SqlUuid, _>(*guest_user_id)
        .bind::<Text, _>(email)
        .bind::<SqlUuid, _>(role_id)
        .bind::<SqlUuid, _>(account_id)
        .execute(conn)
        .unwrap();
    }

    Guests {
        db,
        account_id,
        role_id,
        guest_01,
        guest_02,
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

async fn set_flags(
    guests: &Guests,
    guest_user_id: Uuid,
    permit_flags: &[&str],
    deny_flags: &[&str],
) -> GuestUserOnAccount {
    let updating = GuestUserOnAccountUpdatingSqlDbRepository {
        db_config: guests.db.clone(),
    };

    let response = updating
        .update(GuestUserOnAccount {
            guest_user_id,
            account_id: guests.account_id,
            created: Local::now(),
            permit_flags: strings(permit_flags),
            deny_flags: strings(deny_flags),
        })
        .await
        .unwrap();

    let UpdatingResponseKind::Updated(updated) = response else {
        panic!("expected the flags to be updated");
    };

    updated
}

async fn licensed_flags(
    guests: &Guests,
    email: &str,
) -> (Option<Vec<String>>, Option<Vec<String>>) {
    let fetching = LicensedResourcesFetchingSqlDbRepository {
        db_config: guests.db.clone(),
    };

    let response = fetching
        .list_licensed_resources(
            Email::from_string(email.to_string()).unwrap(),
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();

    let FetchManyResponseKind::Found(licenses) = response else {
        panic!("expected one license");
    };
    assert_eq!(licenses.len(), 1);

    (
        licenses[0].permit_flags.clone(),
        licenses[0].deny_flags.clone(),
    )
}

#[tokio::test]
async fn flags_written_by_the_repository_reach_licensed_resources() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_01_id, guest_01_email) = guests.guest_01.clone();

    let updated = set_flags(
        &guests,
        guest_01_id,
        &["alpha", "beta.v2", "a-b"],
        &["gamma:x"],
    )
    .await;

    assert_eq!(updated.permit_flags, strings(&["alpha", "beta.v2", "a-b"]));
    assert_eq!(updated.deny_flags, strings(&["gamma:x"]));
    assert_eq!(
        licensed_flags(&guests, &guest_01_email).await,
        (
            Some(strings(&["alpha", "beta.v2", "a-b"])),
            Some(strings(&["gamma:x"]))
        )
    );

    set_flags(&guests, guest_01_id, &[], &[]).await;

    assert_eq!(licensed_flags(&guests, &guest_01_email).await, (None, None));
}

#[tokio::test]
async fn gets_one_guest_by_email_role_and_account() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_02_id, guest_02_email) = guests.guest_02.clone();
    set_flags(&guests, guest_02_id, &["alpha"], &["beta"]).await;
    let fetching = GuestUserOnAccountFetchingSqlDbRepository {
        db_config: guests.db.clone(),
    };

    let response = fetching
        .get_by_guest_email(
            Email::from_string(guest_02_email.to_uppercase()).unwrap(),
            guests.role_id,
            guests.account_id,
        )
        .await
        .unwrap();

    let FetchResponseKind::Found(guest) = response else {
        panic!("expected the guest to be found");
    };
    assert_eq!(guest.guest_user_id, guest_02_id);
    assert_eq!(guest.account_id, guests.account_id);
    assert_eq!(guest.permit_flags, strings(&["alpha"]));
    assert_eq!(guest.deny_flags, strings(&["beta"]));

    for (role_id, account_id) in [
        (Uuid::new_v4(), guests.account_id),
        (guests.role_id, Uuid::new_v4()),
    ] {
        let response = fetching
            .get_by_guest_email(
                Email::from_string(guest_02_email.clone()).unwrap(),
                role_id,
                account_id,
            )
            .await
            .unwrap();

        assert!(matches!(response, FetchResponseKind::NotFound(..)));
    }
}

#[tokio::test]
async fn lists_guests_with_their_flags_on_the_account() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_01_id, _) = guests.guest_01;
    let (guest_02_id, _) = guests.guest_02;
    set_flags(&guests, guest_01_id, &["alpha", "beta.v2"], &["gamma"]).await;
    let fetching = GuestUserFetchingSqlDbRepository {
        db_config: guests.db.clone(),
    };

    let response = fetching.list(guests.account_id, None, None).await.unwrap();

    let FetchManyResponseKind::FoundPaginated { records, .. } = response else {
        panic!("expected paginated guests");
    };
    let flags_of = |guest_user_id: Uuid| {
        let guest = records
            .iter()
            .find(|guest| guest.id == Some(guest_user_id))
            .unwrap();

        (guest.permit_flags.clone(), guest.deny_flags.clone())
    };

    assert_eq!(records.len(), 2);
    assert_eq!(
        flags_of(guest_01_id),
        (
            Some(strings(&["alpha", "beta.v2"])),
            Some(strings(&["gamma"]))
        )
    );
    assert_eq!(flags_of(guest_02_id), (Some(vec![]), Some(vec![])));
}

// ? ----------------------------------------------------------------------------
// ? Flags changed in place (#281)
// ? ----------------------------------------------------------------------------

fn guest_flags(permit: &[&str], deny: &[&str]) -> GuestFlags {
    GuestFlags {
        permit: strings(permit),
        deny: strings(deny),
    }
}

fn partial(
    add: (&[&str], &[&str]),
    remove: (&[&str], &[&str]),
) -> GuestFlagsChange {
    GuestFlagsChange::Partial {
        add: guest_flags(add.0, add.1),
        remove: guest_flags(remove.0, remove.1),
    }
}

async fn change_flags(
    guests: &Guests,
    guest_user_id: Uuid,
    change: GuestFlagsChange,
) -> UpdatingResponseKind<GuestFlagsTransition> {
    change_flags_if_match(guests, guest_user_id, change, None)
        .await
        .unwrap()
}

async fn change_flags_if_match(
    guests: &Guests,
    guest_user_id: Uuid,
    change: GuestFlagsChange,
    expected_etag: Option<GuestFlagsEtag>,
) -> Result<UpdatingResponseKind<GuestFlagsTransition>, MappedErrors> {
    GuestUserOnAccountUpdatingSqlDbRepository {
        db_config: guests.db.clone(),
    }
    .change_flags(guest_user_id, guests.account_id, change, expected_etag)
    .await
}

#[derive(QueryableByName)]
struct RowVersion {
    #[diesel(sql_type = Text)]
    xmin: String,
}

/// The row's `xmin`, which changes on every write of the row
fn row_version(guests: &Guests, guest_user_id: Uuid) -> String {
    sql_query(
        "SELECT xmin::text AS xmin FROM guest_user_on_account \
         WHERE guest_user_id = $1 AND account_id = $2",
    )
    .bind::<SqlUuid, _>(guest_user_id)
    .bind::<SqlUuid, _>(guests.account_id)
    .get_result::<RowVersion>(&mut guests.db.get_pool().get().unwrap())
    .unwrap()
    .xmin
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_partial_adds_never_lose_a_flag() {
    let Some(db) = live_pool() else { return };
    let guests = Arc::new(seed_guests(db));
    let (guest_01_id, guest_01_email) = guests.guest_01.clone();
    let expected: Vec<String> =
        (0..50).map(|index| format!("flag-{index:02}")).collect();

    let tasks: Vec<_> = expected
        .iter()
        .cloned()
        .map(|flag| {
            let guests = guests.clone();

            tokio::spawn(async move {
                change_flags(
                    &guests,
                    guest_01_id,
                    partial((&[flag.as_str()], &[]), (&[], &[])),
                )
                .await
            })
        })
        .collect();

    for task in tasks {
        let response = task.await.unwrap();
        assert!(matches!(response, UpdatingResponseKind::Updated(..)));
    }

    let (permit_flags, deny_flags) =
        licensed_flags(&guests, &guest_01_email).await;
    let mut permit_flags = permit_flags.unwrap();
    permit_flags.sort();

    assert_eq!(permit_flags, expected);
    assert_eq!(deny_flags, None);
}

#[tokio::test]
async fn replace_stores_the_lists_and_an_empty_list_as_null() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_01_id, guest_01_email) = guests.guest_01.clone();

    let response = change_flags(
        &guests,
        guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["alpha", "beta"], &["gamma"])),
    )
    .await;

    let UpdatingResponseKind::Updated(GuestFlagsTransition {
        previous,
        guest: updated,
    }) = response
    else {
        panic!("expected the flags to be updated");
    };
    assert_eq!(previous, GuestFlags::default());
    assert_eq!(updated.permit_flags, strings(&["alpha", "beta"]));
    assert_eq!(updated.deny_flags, strings(&["gamma"]));

    let response = change_flags(
        &guests,
        guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["alpha"], &[])),
    )
    .await;

    assert!(matches!(response, UpdatingResponseKind::Updated(..)));
    assert_eq!(
        licensed_flags(&guests, &guest_01_email).await,
        (Some(strings(&["alpha"])), None)
    );
}

#[tokio::test]
async fn removing_an_absent_flag_writes_nothing() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_01_id, _) = guests.guest_01.clone();
    set_flags(&guests, guest_01_id, &["alpha"], &["beta"]).await;
    let version = row_version(&guests, guest_01_id);

    let response = change_flags(
        &guests,
        guest_01_id,
        partial((&[], &[]), (&["absent"], &["absent"])),
    )
    .await;

    let UpdatingResponseKind::NotUpdated(
        GuestFlagsTransition {
            previous,
            guest: current,
        },
        _,
    ) = response
    else {
        panic!("expected the flags to be unchanged");
    };
    assert_eq!(current.guest_user_id, guest_01_id);
    assert_eq!(current.permit_flags, strings(&["alpha"]));
    assert_eq!(current.deny_flags, strings(&["beta"]));
    assert_eq!(previous, guest_flags(&["alpha"], &["beta"]));
    assert_eq!(row_version(&guests, guest_01_id), version);
}

#[tokio::test]
async fn partial_remove_keeps_the_other_flags() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_01_id, guest_01_email) = guests.guest_01.clone();
    set_flags(
        &guests,
        guest_01_id,
        &["alpha", "beta", "gamma"],
        &["delta"],
    )
    .await;

    let response = change_flags(
        &guests,
        guest_01_id,
        partial((&[], &[]), (&["beta"], &["delta"])),
    )
    .await;

    let UpdatingResponseKind::Updated(GuestFlagsTransition {
        previous,
        guest: updated,
    }) = response
    else {
        panic!("expected the flags to be updated");
    };
    assert_eq!(
        previous,
        guest_flags(&["alpha", "beta", "gamma"], &["delta"])
    );
    assert_eq!(updated.permit_flags, strings(&["alpha", "gamma"]));
    assert!(updated.deny_flags.is_empty());
    assert_eq!(
        licensed_flags(&guests, &guest_01_email).await,
        (Some(strings(&["alpha", "gamma"])), None)
    );
}

#[tokio::test]
async fn changing_an_unknown_guest_is_an_error() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);

    let response = GuestUserOnAccountUpdatingSqlDbRepository {
        db_config: guests.db.clone(),
    }
    .change_flags(
        Uuid::new_v4(),
        guests.account_id,
        partial((&["alpha"], &[]), (&[], &[])),
        None,
    )
    .await;

    assert!(response.is_err());
}

// ? ----------------------------------------------------------------------------
// ? ifMatch precondition (#284)
// ? ----------------------------------------------------------------------------

#[tokio::test]
async fn a_stale_etag_writes_nothing_and_is_refused_with_myc00049() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_01_id, guest_01_email) = guests.guest_01.clone();
    set_flags(&guests, guest_01_id, &["alpha"], &["beta"]).await;
    let version = row_version(&guests, guest_01_id);
    let read_before = GuestFlagsEtag::of(&guest_flags(&["alpha"], &[]));

    let error = change_flags_if_match(
        &guests,
        guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["gamma"], &[])),
        Some(read_before),
    )
    .await
    .unwrap_err();

    assert!(error.has_str_code(NativeErrorCodes::MYC00049.as_str()));
    assert_eq!(row_version(&guests, guest_01_id), version);
    assert_eq!(
        licensed_flags(&guests, &guest_01_email).await,
        (Some(strings(&["alpha"])), Some(strings(&["beta"])))
    );
}

#[tokio::test]
async fn a_matching_etag_applies_the_change() {
    let Some(db) = live_pool() else { return };
    let guests = seed_guests(db);
    let (guest_01_id, guest_01_email) = guests.guest_01.clone();
    set_flags(&guests, guest_01_id, &["alpha"], &["beta"]).await;

    let response = change_flags_if_match(
        &guests,
        guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["gamma"], &[])),
        Some(GuestFlagsEtag::of(&guest_flags(&["alpha"], &["beta"]))),
    )
    .await
    .unwrap();

    assert!(matches!(response, UpdatingResponseKind::Updated(..)));
    assert_eq!(
        licensed_flags(&guests, &guest_01_email).await,
        (Some(strings(&["gamma"])), None)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_replaces_with_one_etag_apply_once() {
    let Some(db) = live_pool() else { return };
    let guests = Arc::new(seed_guests(db));
    let (guest_01_id, _) = guests.guest_01.clone();
    let read_before = GuestFlagsEtag::of(&GuestFlags::default());

    let tasks: Vec<_> = (0..10)
        .map(|index| {
            let guests = guests.clone();
            let read_before = read_before.clone();
            let flag = format!("flag-{index:02}");

            tokio::spawn(async move {
                change_flags_if_match(
                    &guests,
                    guest_01_id,
                    GuestFlagsChange::Replace(guest_flags(&[&flag], &[])),
                    Some(read_before),
                )
                .await
            })
        })
        .collect();

    let mut applied = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(response) => {
                assert!(matches!(response, UpdatingResponseKind::Updated(..)));
                applied += 1;
            }
            Err(error) => {
                assert!(error.has_str_code(NativeErrorCodes::MYC00049.as_str()))
            }
        }
    }

    assert_eq!(applied, 1);
}

//! Guest flags through SQLite: addressing one guest by email and reading the
//! flags back in the per-account listing (#264); changed in place under the
//! write lock (#281), with an optional `ifMatch` precondition (#284)

use super::*;
use crate::{
    repositories::guest_role::GuestRoleRegistrationSqlDbRepository,
    schema::{account, guest_user_on_account},
    test_support::{setup_temp_db, TempDb},
    types::{naive_timestamp_to_text, string_array_from_text, uuid_to_text},
};

use chrono::{Local, Utc};
use diesel::{connection::SimpleConnection, prelude::*, sql_types::BigInt};
use myc_core::domain::{
    dtos::{
        email::Email,
        guest_flags_change::{GuestFlags, GuestFlagsChange},
        guest_flags_etag::GuestFlagsEtag,
        guest_flags_transition::GuestFlagsTransition,
        guest_role::{GuestRole, Permission},
        guest_user::GuestUser,
        guest_user_on_account::GuestUserOnAccount,
        native_error_codes::NativeErrorCodes,
    },
    entities::{
        GuestRoleRegistration, GuestUserFetching, GuestUserOnAccountFetching,
        GuestUserOnAccountUpdating, GuestUserRegistration,
    },
};
use mycelium_base::{
    dtos::Parent,
    entities::{
        FetchManyResponseKind, FetchResponseKind, GetOrCreateResponseKind,
        UpdatingResponseKind,
    },
    utils::errors::MappedErrors,
};
use std::sync::Arc;
use uuid::Uuid;

struct Guests {
    db: TempDb,
    account_id: Uuid,
    role_id: Uuid,
    guest_01_id: Uuid,
    guest_02_id: Uuid,
}

fn seed_account(db: &TempDb) -> Uuid {
    let account_id = Uuid::new_v4();

    diesel::insert_into(account::table)
        .values((
            account::id.eq(uuid_to_text(&account_id)),
            account::name.eq("Account 01"),
            account::slug.eq("account-01"),
            account::created
                .eq(naive_timestamp_to_text(&Utc::now().naive_utc())),
        ))
        .execute(&mut db.provider.get_pool().get().unwrap())
        .unwrap();

    account_id
}

async fn seed_role(db: &TempDb) -> Uuid {
    let registration = GuestRoleRegistrationSqlDbRepository {
        db_config: db.provider.clone(),
    };
    let role = GuestRole::new(
        None,
        "Role 01".into(),
        None,
        Permission::Read,
        None,
        false,
    );

    match registration.get_or_create(role).await.unwrap() {
        GetOrCreateResponseKind::Created(role) => role.id.unwrap(),
        GetOrCreateResponseKind::NotCreated(..) => panic!("role not created"),
    }
}

async fn invite(
    db: &TempDb,
    email: &str,
    role_id: Uuid,
    account_id: Uuid,
) -> Uuid {
    let registration = GuestUserRegistrationSqlDbRepository {
        db_config: db.provider.clone(),
    };
    let guest = GuestUser::new_unverified(
        Email::from_string(email.into()).unwrap(),
        Parent::Id(role_id),
        None,
    );

    match registration.get_or_create(guest, account_id).await.unwrap() {
        GetOrCreateResponseKind::Created(guest) => guest.id.unwrap(),
        GetOrCreateResponseKind::NotCreated(..) => panic!("guest not created"),
    }
}

/// Two guests sharing one role on one account
async fn two_guests_of_one_role() -> Guests {
    let db = setup_temp_db();
    let account_id = seed_account(&db);
    let role_id = seed_role(&db).await;
    let guest_01_id =
        invite(&db, "guest-01@example.com", role_id, account_id).await;
    let guest_02_id =
        invite(&db, "guest-02@example.com", role_id, account_id).await;

    Guests {
        db,
        account_id,
        role_id,
        guest_01_id,
        guest_02_id,
    }
}

async fn set_flags(
    guests: &Guests,
    guest_user_id: Uuid,
    permit_flags: &[&str],
    deny_flags: &[&str],
) {
    let updating = GuestUserOnAccountUpdatingSqlDbRepository {
        db_config: guests.db.provider.clone(),
    };
    let to_strings = |flags: &[&str]| -> Vec<String> {
        flags.iter().map(|flag| flag.to_string()).collect()
    };

    let response = updating
        .update(GuestUserOnAccount {
            guest_user_id,
            account_id: guests.account_id,
            created: Local::now(),
            permit_flags: to_strings(permit_flags),
            deny_flags: to_strings(deny_flags),
        })
        .await
        .unwrap();

    assert!(matches!(response, UpdatingResponseKind::Updated(..)));
}

#[tokio::test]
async fn gets_one_guest_by_normalised_email() -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;
    set_flags(&guests, guests.guest_02_id, &["alpha"], &[]).await;
    let fetching = GuestUserOnAccountFetchingSqlDbRepository {
        db_config: guests.db.provider.clone(),
    };

    let response = fetching
        .get_by_guest_email(
            Email::from_string("Guest-02@Example.com".into())?,
            guests.role_id,
            guests.account_id,
        )
        .await?;

    let FetchResponseKind::Found(guest) = response else {
        panic!("expected the guest to be found");
    };
    assert_eq!(guest.guest_user_id, guests.guest_02_id);
    assert_eq!(guest.account_id, guests.account_id);
    assert_eq!(guest.permit_flags, vec!["alpha"]);
    assert!(guest.deny_flags.is_empty());

    Ok(())
}

#[tokio::test]
async fn reports_an_unknown_email_role_or_account_as_not_found(
) -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;
    let fetching = GuestUserOnAccountFetchingSqlDbRepository {
        db_config: guests.db.provider.clone(),
    };
    let guest_01 = Email::from_string("guest-01@example.com".into())?;
    let unknown = Email::from_string("guest-03@example.com".into())?;

    for (email, role_id, account_id) in [
        (unknown, guests.role_id, guests.account_id),
        (guest_01.clone(), Uuid::new_v4(), guests.account_id),
        (guest_01, guests.role_id, Uuid::new_v4()),
    ] {
        let response = fetching
            .get_by_guest_email(email, role_id, account_id)
            .await?;

        assert!(matches!(response, FetchResponseKind::NotFound(..)));
    }

    Ok(())
}

#[tokio::test]
async fn lists_guests_with_their_flags_on_the_account(
) -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;
    set_flags(
        &guests,
        guests.guest_01_id,
        &["alpha", "beta.v2"],
        &["gamma"],
    )
    .await;
    let fetching = GuestUserFetchingSqlDbRepository {
        db_config: guests.db.provider.clone(),
    };

    let FetchManyResponseKind::FoundPaginated { records, .. } =
        fetching.list(guests.account_id, None, None).await?
    else {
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
        flags_of(guests.guest_01_id),
        (
            Some(vec!["alpha".to_string(), "beta.v2".to_string()]),
            Some(vec!["gamma".to_string()])
        )
    );
    assert_eq!(flags_of(guests.guest_02_id), (Some(vec![]), Some(vec![])));

    Ok(())
}

// ? ----------------------------------------------------------------------------
// ? Flags changed in place (#281)
// ? ----------------------------------------------------------------------------

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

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
) -> Result<UpdatingResponseKind<GuestFlagsTransition>, MappedErrors> {
    change_flags_if_match(guests, guest_user_id, change, None).await
}

async fn change_flags_if_match(
    guests: &Guests,
    guest_user_id: Uuid,
    change: GuestFlagsChange,
    expected_etag: Option<GuestFlagsEtag>,
) -> Result<UpdatingResponseKind<GuestFlagsTransition>, MappedErrors> {
    GuestUserOnAccountUpdatingSqlDbRepository {
        db_config: guests.db.provider.clone(),
    }
    .change_flags(guest_user_id, guests.account_id, change, expected_etag)
    .await
}

/// The lists as stored, `NULL` kept apart from an empty list
fn stored_flags(
    guests: &Guests,
    guest_user_id: Uuid,
) -> (Option<Vec<String>>, Option<Vec<String>>) {
    let (permit_flags, deny_flags) = guest_user_on_account::table
        .filter(
            guest_user_on_account::guest_user_id
                .eq(uuid_to_text(&guest_user_id)),
        )
        .filter(
            guest_user_on_account::account_id
                .eq(uuid_to_text(&guests.account_id)),
        )
        .select((
            guest_user_on_account::permit_flags,
            guest_user_on_account::deny_flags,
        ))
        .first::<(Option<String>, Option<String>)>(
            &mut guests.db.provider.get_pool().get().unwrap(),
        )
        .unwrap();
    let decode = |stored: Option<String>| {
        stored.map(|text| string_array_from_text(&text).unwrap())
    };

    (decode(permit_flags), decode(deny_flags))
}

#[derive(QueryableByName)]
struct WriteCount {
    #[diesel(sql_type = BigInt)]
    writes: i64,
}

/// Count every later write of `guest_user_on_account` through a trigger
fn count_flag_writes(guests: &Guests) {
    guests
        .db
        .provider
        .get_pool()
        .get()
        .unwrap()
        .batch_execute(
            "CREATE TABLE flag_writes (writes INTEGER NOT NULL);
             INSERT INTO flag_writes VALUES (0);
             CREATE TRIGGER count_flag_writes
             AFTER UPDATE ON guest_user_on_account
             BEGIN UPDATE flag_writes SET writes = writes + 1; END;",
        )
        .unwrap();
}

fn flag_writes(guests: &Guests) -> i64 {
    diesel::sql_query("SELECT writes FROM flag_writes")
        .get_result::<WriteCount>(
            &mut guests.db.provider.get_pool().get().unwrap(),
        )
        .unwrap()
        .writes
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_partial_adds_never_lose_a_flag() -> Result<(), MappedErrors>
{
    let guests = Arc::new(two_guests_of_one_role().await);
    let guest_01_id = guests.guest_01_id;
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
        let response = task.await.unwrap()?;
        assert!(matches!(response, UpdatingResponseKind::Updated(..)));
    }

    let (permit_flags, deny_flags) = stored_flags(&guests, guest_01_id);
    let mut permit_flags = permit_flags.unwrap();
    permit_flags.sort();

    assert_eq!(permit_flags, expected);
    assert_eq!(deny_flags, None);

    Ok(())
}

#[tokio::test]
async fn replace_stores_the_lists_and_an_empty_list_as_null(
) -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;

    let response = change_flags(
        &guests,
        guests.guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["alpha", "beta"], &["gamma"])),
    )
    .await?;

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
        guests.guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["alpha"], &[])),
    )
    .await?;

    assert!(matches!(response, UpdatingResponseKind::Updated(..)));
    assert_eq!(
        stored_flags(&guests, guests.guest_01_id),
        (Some(strings(&["alpha"])), None)
    );

    Ok(())
}

#[tokio::test]
async fn removing_an_absent_flag_writes_nothing() -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;
    set_flags(&guests, guests.guest_01_id, &["alpha"], &["beta"]).await;
    count_flag_writes(&guests);

    let response = change_flags(
        &guests,
        guests.guest_01_id,
        partial((&[], &[]), (&["absent"], &["absent"])),
    )
    .await?;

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
    assert_eq!(current.guest_user_id, guests.guest_01_id);
    assert_eq!(current.permit_flags, strings(&["alpha"]));
    assert_eq!(current.deny_flags, strings(&["beta"]));
    assert_eq!(previous, guest_flags(&["alpha"], &["beta"]));
    assert_eq!(flag_writes(&guests), 0);

    Ok(())
}

#[tokio::test]
async fn partial_remove_keeps_the_other_flags() -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;
    set_flags(
        &guests,
        guests.guest_01_id,
        &["alpha", "beta", "gamma"],
        &["delta"],
    )
    .await;

    let response = change_flags(
        &guests,
        guests.guest_01_id,
        partial((&[], &[]), (&["beta"], &["delta"])),
    )
    .await?;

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
        stored_flags(&guests, guests.guest_01_id),
        (Some(strings(&["alpha", "gamma"])), None)
    );

    Ok(())
}

#[tokio::test]
async fn changing_an_unknown_guest_is_an_error() {
    let guests = two_guests_of_one_role().await;

    let response = change_flags(
        &guests,
        Uuid::new_v4(),
        partial((&["alpha"], &[]), (&[], &[])),
    )
    .await;

    assert!(response.is_err());
}

// ? ----------------------------------------------------------------------------
// ? ifMatch precondition (#284)
// ? ----------------------------------------------------------------------------

#[tokio::test]
async fn a_stale_etag_writes_nothing_and_is_refused_with_myc00049() {
    let guests = two_guests_of_one_role().await;
    set_flags(&guests, guests.guest_01_id, &["alpha"], &["beta"]).await;
    count_flag_writes(&guests);
    let read_before = GuestFlagsEtag::of(&guest_flags(&["alpha"], &[]));

    let error = change_flags_if_match(
        &guests,
        guests.guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["gamma"], &[])),
        Some(read_before),
    )
    .await
    .unwrap_err();

    assert!(error.has_str_code(NativeErrorCodes::MYC00049.as_str()));
    assert_eq!(flag_writes(&guests), 0);
    assert_eq!(
        stored_flags(&guests, guests.guest_01_id),
        (Some(strings(&["alpha"])), Some(strings(&["beta"])))
    );
}

#[tokio::test]
async fn a_matching_etag_applies_the_change() -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;
    set_flags(&guests, guests.guest_01_id, &["alpha"], &["beta"]).await;

    let response = change_flags_if_match(
        &guests,
        guests.guest_01_id,
        GuestFlagsChange::Replace(guest_flags(&["gamma"], &[])),
        Some(GuestFlagsEtag::of(&guest_flags(&["alpha"], &["beta"]))),
    )
    .await?;

    assert!(matches!(response, UpdatingResponseKind::Updated(..)));
    assert_eq!(
        stored_flags(&guests, guests.guest_01_id),
        (Some(strings(&["gamma"])), None)
    );

    Ok(())
}

#[tokio::test]
async fn stored_null_lists_match_the_etag_of_empty_lists(
) -> Result<(), MappedErrors> {
    let guests = two_guests_of_one_role().await;

    let response = change_flags_if_match(
        &guests,
        guests.guest_01_id,
        partial((&["alpha"], &[]), (&[], &[])),
        Some(GuestFlagsEtag::of(&GuestFlags::default())),
    )
    .await?;

    assert!(matches!(response, UpdatingResponseKind::Updated(..)));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_replaces_with_one_etag_apply_once() {
    let guests = Arc::new(two_guests_of_one_role().await);
    let guest_01_id = guests.guest_01_id;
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

//! Guest flags through SQLite: addressing one guest by email and reading the
//! flags back in the per-account listing (#264)

use super::*;
use crate::{
    repositories::guest_role::GuestRoleRegistrationSqlDbRepository,
    schema::account,
    test_support::{setup_temp_db, TempDb},
    types::{naive_timestamp_to_text, uuid_to_text},
};

use chrono::{Local, Utc};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{
        email::Email,
        guest_role::{GuestRole, Permission},
        guest_user::GuestUser,
        guest_user_on_account::GuestUserOnAccount,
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

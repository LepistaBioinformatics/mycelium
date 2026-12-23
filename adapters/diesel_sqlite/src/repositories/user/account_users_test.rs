//! SQLite tests of the account users ports (#315): listing, principal
//! lookup, attaching a secondary address and transferring the principal

use super::{
    UserFetchingSqlDbRepository, UserRegistrationSqlDbRepository,
    UserUpdatingSqlDbRepository,
};
use crate::{
    schema::{account, identity_provider, known_device, login_event, user},
    test_support::{setup_temp_db, TempDb},
    types::{naive_timestamp_to_text, uuid_to_text},
};

use chrono::{Duration, Utc};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{
        email::Email,
        secondary_user_attachment::SecondaryUserAttachment,
        user::{Provider, Totp},
    },
    entities::{UserFetching, UserRegistration, UserUpdating},
};
use mycelium_base::{dtos::Parent, entities::FetchResponseKind};
use uuid::Uuid;

const TOTP: &str = r#"{"totp":{"enabled":{"verified":true,"issuer":"service-01","secret":"secret-01"}}}"#;

struct Repositories {
    db: TempDb,
    fetching: UserFetchingSqlDbRepository,
    registration: UserRegistrationSqlDbRepository,
    updating: UserUpdatingSqlDbRepository,
}

fn repositories() -> Repositories {
    let db = setup_temp_db();

    Repositories {
        fetching: UserFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        },
        registration: UserRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        },
        updating: UserUpdatingSqlDbRepository {
            db_config: db.provider.clone(),
        },
        db,
    }
}

fn now_minus(age: Duration) -> String {
    naive_timestamp_to_text(&(Utc::now() - age).naive_utc())
}

fn seed_account(conn: &mut SqliteConnection) -> Uuid {
    let account_id = Uuid::new_v4();
    let id = uuid_to_text(&account_id);

    diesel::insert_into(account::table)
        .values((
            account::id.eq(&id),
            account::name.eq(&id),
            account::slug.eq(&id),
            account::created.eq(now_minus(Duration::zero())),
        ))
        .execute(conn)
        .unwrap();

    account_id
}

/// Inserts a user (and its identity provider row) created `age` ago
fn seed_user(
    conn: &mut SqliteConnection,
    email: &str,
    account_id: Option<Uuid>,
    is_principal: bool,
    age: Duration,
) -> Uuid {
    let user_id = Uuid::new_v4();
    let id = uuid_to_text(&user_id);

    diesel::insert_into(user::table)
        .values((
            user::id.eq(&id),
            user::username.eq("user-01"),
            user::email.eq(email),
            user::first_name.eq("User"),
            user::last_name.eq("One"),
            user::created.eq(now_minus(age)),
            user::account_id.eq(account_id.map(|id| uuid_to_text(&id))),
            user::is_principal.eq(is_principal),
            user::mfa.eq(is_principal.then_some(TOTP)),
        ))
        .execute(conn)
        .unwrap();

    diesel::insert_into(identity_provider::table)
        .values(identity_provider::user_id.eq(&id))
        .execute(conn)
        .unwrap();

    user_id
}

fn seed_device(conn: &mut SqliteConnection, user_id: Uuid, digest: &str) {
    let now = now_minus(Duration::zero());

    diesel::insert_into(known_device::table)
        .values((
            known_device::id.eq(uuid_to_text(&Uuid::new_v4())),
            known_device::user_id.eq(uuid_to_text(&user_id)),
            known_device::device_id_digest.eq(digest),
            known_device::fingerprint.eq(digest),
            known_device::channel.eq("hostedLogin"),
            known_device::first_seen_at.eq(&now),
            known_device::last_seen_at.eq(&now),
        ))
        .execute(conn)
        .unwrap();
}

fn seed_login_event(conn: &mut SqliteConnection, user_id: Uuid) {
    diesel::insert_into(login_event::table)
        .values((
            login_event::id.eq(uuid_to_text(&Uuid::new_v4())),
            login_event::user_id.eq(uuid_to_text(&user_id)),
            login_event::fingerprint.eq("fingerprint-01"),
            login_event::channel.eq("hostedLogin"),
            login_event::is_new_device.eq(false),
            login_event::created_at.eq(now_minus(Duration::zero())),
        ))
        .execute(conn)
        .unwrap();
}

fn devices_of(conn: &mut SqliteConnection, user_id: Uuid) -> Vec<String> {
    known_device::table
        .filter(known_device::user_id.eq(uuid_to_text(&user_id)))
        .select(known_device::device_id_digest.assume_not_null())
        .order(known_device::device_id_digest)
        .load(conn)
        .unwrap()
}

fn events_of(conn: &mut SqliteConnection, user_id: Uuid) -> i64 {
    login_event::table
        .filter(login_event::user_id.eq(uuid_to_text(&user_id)))
        .count()
        .get_result(conn)
        .unwrap()
}

fn email(address: &str) -> Email {
    Email::from_string(address.to_string()).unwrap()
}

/// An account with a principal (with TOTP) created first and a secondary
fn seed_two_user_account(repositories: &Repositories) -> (Uuid, Uuid, Uuid) {
    let conn = &mut repositories.db.provider.get_pool().get().unwrap();
    let account_id = seed_account(conn);
    let secondary = seed_user(
        conn,
        "user-02@example.com",
        Some(account_id),
        false,
        Duration::days(2),
    );
    let principal = seed_user(
        conn,
        "user-01@example.com",
        Some(account_id),
        true,
        Duration::days(1),
    );

    (account_id, principal, secondary)
}

#[tokio::test]
async fn account_users_list_the_principal_first() {
    let repositories = repositories();
    let (account_id, principal, secondary) =
        seed_two_user_account(&repositories);

    let users = repositories
        .fetching
        .list_account_users(account_id)
        .await
        .unwrap();
    let ids: Vec<_> = users.iter().map(|user| user.id.unwrap()).collect();

    assert_eq!(ids, vec![principal, secondary]);
    assert!(users[0].is_principal());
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
    let repositories = repositories();
    let conn = &mut repositories.db.provider.get_pool().get().unwrap();
    let account_id = seed_account(conn);

    let response = repositories
        .fetching
        .get_not_redacted_principal_of_account(account_id)
        .await
        .unwrap();

    assert!(matches!(response, FetchResponseKind::NotFound(_)));
}

#[tokio::test]
async fn a_new_address_becomes_a_secondary_user() {
    let repositories = repositories();
    let (account_id, _, _) = seed_two_user_account(&repositories);

    let SecondaryUserAttachment::Attached(user) = repositories
        .registration
        .attach_secondary_user(account_id, email("user-03@example.com"))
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
    let repositories = repositories();
    let (account_id, _, _) = seed_two_user_account(&repositories);
    let conn = &mut repositories.db.provider.get_pool().get().unwrap();
    let address = "user-03@example.com";
    let orphan = seed_user(conn, address, None, true, Duration::days(3));
    seed_user(conn, address, None, false, Duration::days(1));
    seed_device(conn, orphan, "device-01");

    let SecondaryUserAttachment::Attached(user) = repositories
        .registration
        .attach_secondary_user(account_id, email(address))
        .await
        .unwrap()
    else {
        panic!("expected the orphan to be attached");
    };

    assert_eq!(user.id, Some(orphan));
    assert!(!user.is_principal());
    assert_eq!(user.mfa().totp, Totp::Disabled);
    assert!(devices_of(conn, orphan).is_empty());
}

#[tokio::test]
async fn an_address_of_another_account_is_taken() {
    let repositories = repositories();
    let (account_id, _, _) = seed_two_user_account(&repositories);
    let conn = &mut repositories.db.provider.get_pool().get().unwrap();
    let other_account = seed_account(conn);
    let address = "user-04@example.com";
    seed_user(conn, address, None, false, Duration::days(3));
    seed_user(conn, address, Some(other_account), true, Duration::days(1));

    let attachment = repositories
        .registration
        .attach_secondary_user(account_id, email(address))
        .await
        .unwrap();

    assert!(matches!(attachment, SecondaryUserAttachment::AddressTaken));
}

#[tokio::test]
async fn the_principal_moves_with_its_second_factor_and_history() {
    let repositories = repositories();
    let (account_id, principal, secondary) =
        seed_two_user_account(&repositories);
    let conn = &mut repositories.db.provider.get_pool().get().unwrap();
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
    assert_eq!(devices_of(conn, principal), Vec::<String>::new());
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
    let repositories = repositories();
    let (account_id, principal, _) = seed_two_user_account(&repositories);
    let conn = &mut repositories.db.provider.get_pool().get().unwrap();
    let other_account = seed_account(conn);
    let foreign = seed_user(
        conn,
        "user-05@example.com",
        Some(other_account),
        false,
        Duration::days(1),
    );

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

//! Profile subjects through SQLite: the emails a change to an account, a
//! guest role, a tenant's owners, a user or a guest user affects (PCE-09)

use super::*;
use crate::{
    schema::{
        account, guest_role, guest_user, guest_user_on_account,
        owner_on_tenant, tenant, user,
    },
    test_support::{setup_temp_db, TempDb},
    types::{naive_timestamp_to_text, uuid_to_text},
};

use chrono::Utc;
use diesel::prelude::*;
use myc_core::domain::entities::ProfileSubjectsFetching;
use uuid::Uuid;

fn now() -> String {
    naive_timestamp_to_text(&Utc::now().naive_utc())
}

fn repository(db: &TempDb) -> ProfileSubjectsFetchingSqlDbRepository {
    ProfileSubjectsFetchingSqlDbRepository {
        db_config: db.provider.clone(),
    }
}

fn connection(
    db: &TempDb,
) -> diesel::r2d2::PooledConnection<
    diesel::r2d2::ConnectionManager<SqliteConnection>,
> {
    db.provider.get_pool().get().unwrap()
}

fn seed_account(db: &TempDb, slug: &str) -> Uuid {
    let account_id = Uuid::new_v4();

    diesel::insert_into(account::table)
        .values((
            account::id.eq(uuid_to_text(&account_id)),
            account::name.eq(slug),
            account::slug.eq(slug),
            account::created.eq(now()),
        ))
        .execute(&mut connection(db))
        .unwrap();

    account_id
}

fn seed_user(db: &TempDb, email: &str, account_id: Option<Uuid>) -> Uuid {
    let user_id = Uuid::new_v4();

    diesel::insert_into(user::table)
        .values((
            user::id.eq(uuid_to_text(&user_id)),
            user::username.eq(email),
            user::email.eq(email),
            user::first_name.eq("First"),
            user::last_name.eq("Last"),
            user::created.eq(now()),
            user::account_id.eq(account_id.map(|id| uuid_to_text(&id))),
        ))
        .execute(&mut connection(db))
        .unwrap();

    user_id
}

fn seed_role(db: &TempDb, slug: &str) -> Uuid {
    let role_id = Uuid::new_v4();

    diesel::insert_into(guest_role::table)
        .values((
            guest_role::id.eq(uuid_to_text(&role_id)),
            guest_role::name.eq(slug),
            guest_role::slug.eq(slug),
            guest_role::created.eq(now()),
        ))
        .execute(&mut connection(db))
        .unwrap();

    role_id
}

fn seed_guest(
    db: &TempDb,
    email: &str,
    role_id: Uuid,
    account_id: Uuid,
) -> Uuid {
    let guest_user_id = Uuid::new_v4();
    let guest_id = uuid_to_text(&guest_user_id);
    let conn = &mut connection(db);

    diesel::insert_into(guest_user::table)
        .values((
            guest_user::id.eq(&guest_id),
            guest_user::email.eq(email),
            guest_user::guest_role_id.eq(uuid_to_text(&role_id)),
            guest_user::created.eq(now()),
        ))
        .execute(conn)
        .unwrap();

    diesel::insert_into(guest_user_on_account::table)
        .values((
            guest_user_on_account::guest_user_id.eq(&guest_id),
            guest_user_on_account::account_id.eq(uuid_to_text(&account_id)),
            guest_user_on_account::created.eq(now()),
        ))
        .execute(conn)
        .unwrap();

    guest_user_id
}

fn seed_tenant(db: &TempDb, name: &str) -> Uuid {
    let tenant_id = Uuid::new_v4();

    diesel::insert_into(tenant::table)
        .values((
            tenant::id.eq(uuid_to_text(&tenant_id)),
            tenant::name.eq(name),
            tenant::created.eq(now()),
        ))
        .execute(&mut connection(db))
        .unwrap();

    tenant_id
}

fn seed_owner(db: &TempDb, tenant_id: Uuid, owner_id: Uuid) {
    diesel::insert_into(owner_on_tenant::table)
        .values((
            owner_on_tenant::id.eq(uuid_to_text(&Uuid::new_v4())),
            owner_on_tenant::tenant_id.eq(uuid_to_text(&tenant_id)),
            owner_on_tenant::owner_id.eq(uuid_to_text(&owner_id)),
            owner_on_tenant::guest_by.eq("staff@example.com"),
            owner_on_tenant::created.eq(now()),
        ))
        .execute(&mut connection(db))
        .unwrap();
}

#[tokio::test]
async fn account_subjects_are_its_users_and_guests_deduplicated() {
    let db = setup_temp_db();
    let account_id = seed_account(&db, "account-01");
    let other_account_id = seed_account(&db, "account-02");
    let role_id = seed_role(&db, "role-01");
    seed_user(&db, "user-02@example.com", Some(account_id));
    seed_user(&db, "user-03@example.com", Some(other_account_id));
    seed_guest(&db, "user-01@example.com", role_id, account_id);
    seed_guest(&db, "user-02@example.com", role_id, account_id);

    let emails = repository(&db).emails_of_account(account_id).await.unwrap();

    assert_eq!(emails, ["user-01@example.com", "user-02@example.com"]);
}

#[tokio::test]
async fn guest_role_subjects_are_its_guests() {
    let db = setup_temp_db();
    let account_id = seed_account(&db, "account-01");
    let other_account_id = seed_account(&db, "account-02");
    let role_id = seed_role(&db, "role-01");
    let other_role_id = seed_role(&db, "role-02");
    seed_guest(&db, "guest-02@example.com", role_id, account_id);
    seed_guest(&db, "guest-01@example.com", role_id, other_account_id);
    seed_guest(&db, "guest-03@example.com", other_role_id, account_id);

    let emails = repository(&db).emails_of_guest_role(role_id).await.unwrap();

    assert_eq!(emails, ["guest-01@example.com", "guest-02@example.com"]);
}

#[tokio::test]
async fn tenant_owner_subjects_are_the_owners_of_that_tenant() {
    let db = setup_temp_db();
    let tenant_id = seed_tenant(&db, "tenant-01");
    let other_tenant_id = seed_tenant(&db, "tenant-02");
    let owner_01 = seed_user(&db, "owner-02@example.com", None);
    let owner_02 = seed_user(&db, "owner-01@example.com", None);
    let stranger = seed_user(&db, "owner-03@example.com", None);
    seed_owner(&db, tenant_id, owner_01);
    seed_owner(&db, tenant_id, owner_02);
    seed_owner(&db, other_tenant_id, stranger);

    let emails = repository(&db)
        .emails_of_tenant_owners(tenant_id)
        .await
        .unwrap();

    assert_eq!(emails, ["owner-01@example.com", "owner-02@example.com"]);
}

#[tokio::test]
async fn user_subject_is_found_only_for_existing_users() {
    let db = setup_temp_db();
    let user_id = seed_user(&db, "user-01@example.com", None);
    let repository = repository(&db);

    let found = repository.email_of_user(user_id).await.unwrap();
    let missing = repository.email_of_user(Uuid::new_v4()).await.unwrap();

    assert_eq!(found.as_deref(), Some("user-01@example.com"));
    assert_eq!(missing, None);
}

#[tokio::test]
async fn guest_user_subject_is_found_only_for_existing_guest_users() {
    let db = setup_temp_db();
    let account_id = seed_account(&db, "account-01");
    let role_id = seed_role(&db, "role-01");
    let guest_user_id =
        seed_guest(&db, "guest-01@example.com", role_id, account_id);
    seed_guest(&db, "guest-02@example.com", role_id, account_id);
    let repository = repository(&db);

    let found = repository.email_of_guest_user(guest_user_id).await.unwrap();
    let missing = repository
        .email_of_guest_user(Uuid::new_v4())
        .await
        .unwrap();

    assert_eq!(found.as_deref(), Some("guest-01@example.com"));
    assert_eq!(missing, None);
}

#[tokio::test]
async fn emails_sharing_an_account_include_every_address_of_it() {
    let db = setup_temp_db();
    let account_id = seed_account(&db, "account-01");
    let other_account_id = seed_account(&db, "account-02");
    seed_user(&db, "user-01@example.com", Some(account_id));
    seed_user(&db, "user-02@example.com", Some(account_id));
    seed_user(&db, "user-03@example.com", Some(other_account_id));
    seed_user(&db, "user-04@example.com", None);

    let emails = repository(&db)
        .emails_sharing_account_with(&[
            "user-01@example.com".to_string(),
            "user-04@example.com".to_string(),
            "unknown@example.com".to_string(),
        ])
        .await
        .unwrap();

    assert_eq!(
        emails,
        [
            "unknown@example.com",
            "user-01@example.com",
            "user-02@example.com",
            "user-04@example.com",
        ]
    );
}

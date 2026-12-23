// ? ---------------------------------------------------------------------------
// ? Attach a secondary user
//
// Puts a verified address on an account as an active, non-principal user, in
// one IMMEDIATE transaction. The oldest user of the address that has no
// account is absorbed (its MFA cleared and its known devices deleted, since
// the account's apply); otherwise a user with the internal provider is
// created. The partial unique index `unique_user_email_with_account` refuses
// an address that already belongs to an account.
//
// ? ---------------------------------------------------------------------------

use super::map_user_row_to_dto;
use crate::{
    models::{
        identity_provider::IdentityProvider as IdentityProviderModel,
        user::User as UserModel,
    },
    schema::{identity_provider, known_device, user},
    types::{naive_timestamp_to_text, uuid_to_text},
};

use chrono::Local;
use diesel::{
    prelude::*,
    result::{DatabaseErrorKind, Error as DieselError},
    SqliteConnection,
};
use myc_core::domain::dtos::{
    email::Email, secondary_user_attachment::SecondaryUserAttachment,
};
use mycelium_base::utils::errors::{creation_err, MappedErrors};
use uuid::Uuid;

pub(super) fn attach_secondary_user(
    conn: &mut SqliteConnection,
    account_id: Uuid,
    email: &Email,
) -> Result<SecondaryUserAttachment, MappedErrors> {
    let account_id = uuid_to_text(&account_id);

    let result = conn.immediate_transaction(|conn| {
        let user_id = match find_orphan(conn, email)? {
            Some(orphan_id) => absorb_orphan(conn, orphan_id, &account_id)?,
            None => insert_secondary(conn, &account_id, email)?,
        };

        user::table
            .find(user_id)
            .inner_join(identity_provider::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .first::<(UserModel, IdentityProviderModel)>(conn)
    });

    match result {
        Ok((user, provider)) => Ok(SecondaryUserAttachment::Attached(
            map_user_row_to_dto(user, provider, true)?,
        )),
        Err(DieselError::DatabaseError(
            DatabaseErrorKind::UniqueViolation,
            _,
        )) => Ok(SecondaryUserAttachment::AddressTaken),
        Err(e) => creation_err(format!("Failed to attach the address: {e}"))
            .as_error(),
    }
}

/// The oldest user of the address with no account
fn find_orphan(
    conn: &mut SqliteConnection,
    email: &Email,
) -> Result<Option<String>, DieselError> {
    user::table
        .filter(user::email.eq(email.email()))
        .filter(user::account_id.is_null())
        .order(user::created.asc())
        .select(user::id)
        .first::<String>(conn)
        .optional()
}

fn absorb_orphan(
    conn: &mut SqliteConnection,
    user_id: String,
    account_id: &str,
) -> Result<String, DieselError> {
    diesel::update(user::table.find(&user_id))
        .set((
            user::account_id.eq(Some(account_id)),
            user::is_principal.eq(false),
            user::is_active.eq(true),
            user::mfa.eq(None::<String>),
            user::updated.eq(Some(now_text())),
        ))
        .execute(conn)?;

    diesel::delete(
        known_device::table.filter(known_device::user_id.eq(&user_id)),
    )
    .execute(conn)?;

    insert_internal_provider(conn, &user_id)?;

    Ok(user_id)
}

fn insert_secondary(
    conn: &mut SqliteConnection,
    account_id: &str,
    email: &Email,
) -> Result<String, DieselError> {
    let user_id = uuid_to_text(&Uuid::new_v4());

    diesel::insert_into(user::table)
        .values(UserModel {
            id: user_id.clone(),
            username: email.username.to_owned(),
            email: email.email(),
            first_name: String::new(),
            last_name: String::new(),
            is_active: true,
            created: now_text(),
            updated: None,
            account_id: Some(account_id.to_owned()),
            is_principal: false,
            mfa: None,
        })
        .execute(conn)?;

    insert_internal_provider(conn, &user_id)?;

    Ok(user_id)
}

/// The user's provider row; an absorbed user keeps the one it has
fn insert_internal_provider(
    conn: &mut SqliteConnection,
    user_id: &str,
) -> Result<(), DieselError> {
    diesel::insert_into(identity_provider::table)
        .values(IdentityProviderModel {
            user_id: user_id.to_owned(),
            name: None,
        })
        .on_conflict_do_nothing()
        .execute(conn)?;

    Ok(())
}

fn now_text() -> String {
    naive_timestamp_to_text(&Local::now().naive_utc())
}

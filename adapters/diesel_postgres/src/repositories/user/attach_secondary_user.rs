// ? ---------------------------------------------------------------------------
// ? Attach a secondary user
//
// Puts a verified address on an account as an active, non-principal user, in
// one transaction. The oldest user of the address that has no account is
// absorbed (its MFA cleared and its known devices deleted, since the
// account's apply); otherwise a user with the internal provider is created.
// The partial unique index `unique_user_email_with_account` refuses an
// address that already belongs to an account, which also settles two
// accounts confirming the same address at once.
//
// ? ---------------------------------------------------------------------------

use super::map_user_row_to_dto::map_user_row_to_dto;
use crate::{
    models::{
        identity_provider::IdentityProvider as IdentityProviderModel,
        user::User as UserModel,
    },
    schema::{
        identity_provider as identity_provider_model,
        known_device as known_device_model, user as user_model,
    },
};

use chrono::Local;
use diesel::{
    prelude::*,
    result::{DatabaseErrorKind, Error as DieselError},
    PgConnection,
};
use myc_core::domain::dtos::{
    email::Email, secondary_user_attachment::SecondaryUserAttachment,
};
use mycelium_base::utils::errors::{creation_err, MappedErrors};
use serde_json::Value as JsonValue;
use uuid::Uuid;

pub(super) fn attach_secondary_user(
    conn: &mut PgConnection,
    account_id: Uuid,
    email: &Email,
) -> Result<SecondaryUserAttachment, MappedErrors> {
    let result = conn.transaction(|conn| {
        let user_id = match find_orphan(conn, email)? {
            Some(orphan_id) => absorb_orphan(conn, orphan_id, account_id)?,
            None => insert_secondary(conn, account_id, email)?,
        };

        user_model::table
            .find(user_id)
            .inner_join(identity_provider_model::table)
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

/// The oldest user of the address with no account, locked
fn find_orphan(
    conn: &mut PgConnection,
    email: &Email,
) -> Result<Option<Uuid>, DieselError> {
    user_model::table
        .filter(user_model::email.eq(email.email()))
        .filter(user_model::account_id.is_null())
        .order(user_model::created.asc())
        .select(user_model::id)
        .for_update()
        .first::<Uuid>(conn)
        .optional()
}

fn absorb_orphan(
    conn: &mut PgConnection,
    user_id: Uuid,
    account_id: Uuid,
) -> Result<Uuid, DieselError> {
    diesel::update(user_model::table.find(user_id))
        .set((
            user_model::account_id.eq(Some(account_id)),
            user_model::is_principal.eq(false),
            user_model::is_active.eq(true),
            user_model::mfa.eq(None::<JsonValue>),
            user_model::updated.eq(Some(Local::now().naive_utc())),
        ))
        .execute(conn)?;

    diesel::delete(
        known_device_model::table
            .filter(known_device_model::user_id.eq(user_id)),
    )
    .execute(conn)?;

    insert_internal_provider(conn, user_id)?;

    Ok(user_id)
}

fn insert_secondary(
    conn: &mut PgConnection,
    account_id: Uuid,
    email: &Email,
) -> Result<Uuid, DieselError> {
    let user_id = Uuid::new_v4();

    diesel::insert_into(user_model::table)
        .values(UserModel {
            id: user_id,
            username: email.username.to_owned(),
            email: email.email(),
            first_name: String::new(),
            last_name: String::new(),
            account_id: Some(account_id),
            is_active: true,
            is_principal: false,
            created: Local::now().naive_utc(),
            updated: None,
            mfa: None,
        })
        .execute(conn)?;

    insert_internal_provider(conn, user_id)?;

    Ok(user_id)
}

/// The user's provider row; an absorbed user keeps the one it has
fn insert_internal_provider(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<(), DieselError> {
    diesel::insert_into(identity_provider_model::table)
        .values(IdentityProviderModel {
            user_id,
            name: None,
        })
        .on_conflict_do_nothing()
        .execute(conn)?;

    Ok(())
}

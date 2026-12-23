// ? ---------------------------------------------------------------------------
// ? Transfer the principal user of an account
//
// One transaction: both users locked, known devices and login events moved
// to the new principal (the old principal's devices whose digest the new one
// already knows are dropped, keeping one row per digest), the MFA moved, and
// the principal flags swapped.
//
// ? ---------------------------------------------------------------------------

use crate::schema::{login_event as login_event_model, user as user_model};

use chrono::Local;
use diesel::{
    prelude::*, result::Error as DieselError, sql_types::Uuid as SqlUuid,
    PgConnection,
};
use serde_json::Value as JsonValue;
use uuid::Uuid;

const DROP_KNOWN_DUPLICATE_DEVICES_SQL: &str = r#"
    DELETE FROM known_device
    WHERE user_id = $1
    AND device_id_digest IN (
        SELECT device_id_digest FROM known_device
        WHERE user_id = $2 AND device_id_digest IS NOT NULL
    )
    "#;

pub(super) fn transfer_principal(
    conn: &mut PgConnection,
    account_id: Uuid,
    new_principal_id: Uuid,
) -> Result<bool, DieselError> {
    conn.transaction(|conn| {
        let Some((old_id, mfa)) = lock_principal(conn, account_id)? else {
            return Ok(false);
        };

        if !lock_secondary(conn, account_id, new_principal_id)? {
            return Ok(false);
        }

        move_history(conn, old_id, new_principal_id)?;
        swap_principal(conn, old_id, new_principal_id, mfa)?;

        Ok(true)
    })
}

fn lock_principal(
    conn: &mut PgConnection,
    account_id: Uuid,
) -> Result<Option<(Uuid, Option<JsonValue>)>, DieselError> {
    user_model::table
        .filter(user_model::account_id.eq(account_id))
        .filter(user_model::is_principal.eq(true))
        .order(user_model::created.asc())
        .select((user_model::id, user_model::mfa))
        .for_update()
        .first(conn)
        .optional()
}

fn lock_secondary(
    conn: &mut PgConnection,
    account_id: Uuid,
    user_id: Uuid,
) -> Result<bool, DieselError> {
    let found = user_model::table
        .filter(user_model::id.eq(user_id))
        .filter(user_model::account_id.eq(account_id))
        .filter(user_model::is_principal.eq(false))
        .select(user_model::id)
        .for_update()
        .first::<Uuid>(conn)
        .optional()?;

    Ok(found.is_some())
}

fn move_history(
    conn: &mut PgConnection,
    old_id: Uuid,
    new_id: Uuid,
) -> Result<(), DieselError> {
    diesel::sql_query(DROP_KNOWN_DUPLICATE_DEVICES_SQL)
        .bind::<SqlUuid, _>(old_id)
        .bind::<SqlUuid, _>(new_id)
        .execute(conn)?;

    diesel::sql_query(
        "UPDATE known_device SET user_id = $2 WHERE user_id = $1",
    )
    .bind::<SqlUuid, _>(old_id)
    .bind::<SqlUuid, _>(new_id)
    .execute(conn)?;

    diesel::update(
        login_event_model::table.filter(login_event_model::user_id.eq(old_id)),
    )
    .set(login_event_model::user_id.eq(new_id))
    .execute(conn)?;

    Ok(())
}

fn swap_principal(
    conn: &mut PgConnection,
    old_id: Uuid,
    new_id: Uuid,
    mfa: Option<JsonValue>,
) -> Result<(), DieselError> {
    let now = Some(Local::now().naive_utc());

    diesel::update(user_model::table.find(old_id))
        .set((
            user_model::is_principal.eq(false),
            user_model::mfa.eq(None::<JsonValue>),
            user_model::updated.eq(now),
        ))
        .execute(conn)?;

    diesel::update(user_model::table.find(new_id))
        .set((
            user_model::is_principal.eq(true),
            user_model::mfa.eq(mfa),
            user_model::updated.eq(now),
        ))
        .execute(conn)?;

    Ok(())
}

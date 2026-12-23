// ? ---------------------------------------------------------------------------
// ? Transfer the principal user of an account
//
// One IMMEDIATE transaction: known devices and login events moved to the new
// principal (the old principal's devices whose digest the new one already
// knows are dropped, keeping one row per digest), the MFA moved, and the
// principal flags swapped.
//
// ? ---------------------------------------------------------------------------

use crate::{
    schema::{login_event, user},
    types::{naive_timestamp_to_text, uuid_to_text},
};

use chrono::Local;
use diesel::{
    prelude::*, result::Error as DieselError, sql_types::Text, SqliteConnection,
};
use uuid::Uuid;

const DROP_KNOWN_DUPLICATE_DEVICES_SQL: &str = r#"
    DELETE FROM known_device
    WHERE user_id = ?
    AND device_id_digest IN (
        SELECT device_id_digest FROM known_device
        WHERE user_id = ? AND device_id_digest IS NOT NULL
    )
    "#;

pub(super) fn transfer_principal(
    conn: &mut SqliteConnection,
    account_id: Uuid,
    new_principal_id: Uuid,
) -> Result<bool, DieselError> {
    let account_id = uuid_to_text(&account_id);
    let new_id = uuid_to_text(&new_principal_id);

    conn.immediate_transaction(|conn| {
        let Some((old_id, mfa)) = find_principal(conn, &account_id)? else {
            return Ok(false);
        };

        if !is_secondary(conn, &account_id, &new_id)? {
            return Ok(false);
        }

        move_history(conn, &old_id, &new_id)?;
        swap_principal(conn, &old_id, &new_id, mfa)?;

        Ok(true)
    })
}

fn find_principal(
    conn: &mut SqliteConnection,
    account_id: &str,
) -> Result<Option<(String, Option<String>)>, DieselError> {
    user::table
        .filter(user::account_id.eq(account_id))
        .filter(user::is_principal.eq(true))
        .order(user::created.asc())
        .select((user::id, user::mfa))
        .first(conn)
        .optional()
}

fn is_secondary(
    conn: &mut SqliteConnection,
    account_id: &str,
    user_id: &str,
) -> Result<bool, DieselError> {
    let found = user::table
        .filter(user::id.eq(user_id))
        .filter(user::account_id.eq(account_id))
        .filter(user::is_principal.eq(false))
        .select(user::id)
        .first::<String>(conn)
        .optional()?;

    Ok(found.is_some())
}

fn move_history(
    conn: &mut SqliteConnection,
    old_id: &str,
    new_id: &str,
) -> Result<(), DieselError> {
    diesel::sql_query(DROP_KNOWN_DUPLICATE_DEVICES_SQL)
        .bind::<Text, _>(old_id)
        .bind::<Text, _>(new_id)
        .execute(conn)?;

    diesel::sql_query("UPDATE known_device SET user_id = ? WHERE user_id = ?")
        .bind::<Text, _>(new_id)
        .bind::<Text, _>(old_id)
        .execute(conn)?;

    diesel::update(login_event::table.filter(login_event::user_id.eq(old_id)))
        .set(login_event::user_id.eq(new_id))
        .execute(conn)?;

    Ok(())
}

fn swap_principal(
    conn: &mut SqliteConnection,
    old_id: &str,
    new_id: &str,
    mfa: Option<String>,
) -> Result<(), DieselError> {
    let now = Some(naive_timestamp_to_text(&Local::now().naive_utc()));

    diesel::update(user::table.find(old_id))
        .set((
            user::is_principal.eq(false),
            user::mfa.eq(None::<String>),
            user::updated.eq(now.clone()),
        ))
        .execute(conn)?;

    diesel::update(user::table.find(new_id))
        .set((
            user::is_principal.eq(true),
            user::mfa.eq(mfa),
            user::updated.eq(now),
        ))
        .execute(conn)?;

    Ok(())
}

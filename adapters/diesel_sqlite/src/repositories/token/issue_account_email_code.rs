// ? ---------------------------------------------------------------------------
// ? Issue an account email code
//
// Throttle check, supersession of the earlier codes of the same account and
// address, and insert, in one IMMEDIATE transaction: it takes the write lock
// before the check, so two concurrent requests (of one account or of one
// address) cannot both pass it.
//
// Superseded codes are kept, never accepted, until they expire: they still
// count toward every limit, so requesting a new code does not restore the
// attempts spent on the previous one.
//
// A code issued less than the cooldown ago is one that expires less than the
// cooldown before the new one: every account email code has the same
// lifetime, so the table needs no creation time.
//
// ? ---------------------------------------------------------------------------

use crate::{schema::token, types::naive_timestamp_to_text};

use chrono::{DateTime, Duration, Local, Utc};
use diesel::{
    prelude::*,
    sql_types::{BigInt, Text},
    SqliteConnection,
};
use myc_core::domain::dtos::token::{
    AccountEmailCodeIssuance, EmailOwnershipTokenMeta,
    ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS,
    MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS,
    MAX_FAILED_PAIR_EMAIL_CODE_ATTEMPTS, MAX_PENDING_ACCOUNT_EMAIL_CODES,
    MAX_PENDING_ADDRESS_EMAIL_CODES,
};
use uuid::Uuid;

#[derive(QueryableByName)]
struct PendingCodes {
    #[diesel(sql_type = BigInt)]
    recent: i64,

    #[diesel(sql_type = BigInt)]
    pending: i64,

    #[diesel(sql_type = BigInt)]
    pair_failed_attempts: i64,
}

const PENDING_CODES_SQL: &str = r#"
    SELECT
        COALESCE(SUM(
            json_extract(meta, '$.email.username') = ?
            AND json_extract(meta, '$.email.domain') = ?
            AND expiration > ?
        ), 0) AS recent,
        COUNT(*) AS pending,
        COALESCE(SUM(
            CASE
                WHEN json_extract(meta, '$.email.username') = ?
                AND json_extract(meta, '$.email.domain') = ?
                THEN COALESCE(json_extract(meta, '$.failedAttempts'), 0)
                ELSE 0
            END
        ), 0) AS pair_failed_attempts
    FROM token
    WHERE json_extract(meta, '$.accountId') = ?
    AND json_extract(meta, '$.code') IS NOT NULL
    AND expiration > ?
    "#;

#[derive(QueryableByName)]
struct AddressCodes {
    #[diesel(sql_type = BigInt)]
    pending: i64,

    #[diesel(sql_type = BigInt)]
    failed_attempts: i64,
}

/// Unexpired account codes of the address, over every account, superseded
/// or exhausted ones included
const ADDRESS_CODES_SQL: &str = r#"
    SELECT
        COUNT(*) AS pending,
        COALESCE(SUM(
            COALESCE(json_extract(meta, '$.failedAttempts'), 0)
        ), 0) AS failed_attempts
    FROM token
    WHERE json_extract(meta, '$.accountId') IS NOT NULL
    AND json_extract(meta, '$.code') IS NOT NULL
    AND json_extract(meta, '$.email.username') = ?
    AND json_extract(meta, '$.email.domain') = ?
    AND expiration > ?
    "#;

const SUPERSEDE_EARLIER_CODES_SQL: &str = r#"
    UPDATE token
    SET meta = json_set(meta, '$.superseded', json('true'))
    WHERE json_extract(meta, '$.accountId') = ?
    AND json_extract(meta, '$.code') IS NOT NULL
    AND json_extract(meta, '$.email.username') = ?
    AND json_extract(meta, '$.email.domain') = ?
    AND expiration > ?
    "#;

pub(super) fn issue_account_email_code(
    conn: &mut SqliteConnection,
    meta: &EmailOwnershipTokenMeta,
    account_id: Uuid,
    expires: DateTime<Local>,
) -> Result<AccountEmailCodeIssuance, diesel::result::Error> {
    conn.immediate_transaction(|conn| {
        if is_throttled(conn, meta, account_id, expires)?
            || is_address_throttled(conn, meta)?
        {
            return Ok(AccountEmailCodeIssuance::Throttled);
        }

        diesel::sql_query(SUPERSEDE_EARLIER_CODES_SQL)
            .bind::<Text, _>(account_id.to_string())
            .bind::<Text, _>(&meta.email.username)
            .bind::<Text, _>(&meta.email.domain)
            .bind::<Text, _>(naive_timestamp_to_text(&Utc::now().naive_utc()))
            .execute(conn)?;

        insert_code(conn, meta, expires)?;

        Ok(AccountEmailCodeIssuance::Created)
    })
}

fn is_throttled(
    conn: &mut SqliteConnection,
    meta: &EmailOwnershipTokenMeta,
    account_id: Uuid,
    expires: DateTime<Local>,
) -> Result<bool, diesel::result::Error> {
    let cooldown_ends_at =
        expires - Duration::seconds(ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS);

    let codes = diesel::sql_query(PENDING_CODES_SQL)
        .bind::<Text, _>(&meta.email.username)
        .bind::<Text, _>(&meta.email.domain)
        .bind::<Text, _>(naive_timestamp_to_text(&cooldown_ends_at.naive_utc()))
        .bind::<Text, _>(&meta.email.username)
        .bind::<Text, _>(&meta.email.domain)
        .bind::<Text, _>(account_id.to_string())
        .bind::<Text, _>(naive_timestamp_to_text(&Utc::now().naive_utc()))
        .get_result::<PendingCodes>(conn)?;

    Ok(codes.recent > 0
        || codes.pair_failed_attempts >= MAX_FAILED_PAIR_EMAIL_CODE_ATTEMPTS
        || codes.pending >= MAX_PENDING_ACCOUNT_EMAIL_CODES)
}

fn is_address_throttled(
    conn: &mut SqliteConnection,
    meta: &EmailOwnershipTokenMeta,
) -> Result<bool, diesel::result::Error> {
    let codes = diesel::sql_query(ADDRESS_CODES_SQL)
        .bind::<Text, _>(&meta.email.username)
        .bind::<Text, _>(&meta.email.domain)
        .bind::<Text, _>(naive_timestamp_to_text(&Utc::now().naive_utc()))
        .get_result::<AddressCodes>(conn)?;

    Ok(codes.pending >= MAX_PENDING_ADDRESS_EMAIL_CODES
        || codes.failed_attempts >= MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS)
}

fn insert_code(
    conn: &mut SqliteConnection,
    meta: &EmailOwnershipTokenMeta,
    expires: DateTime<Local>,
) -> Result<(), diesel::result::Error> {
    let meta_text = serde_json::to_string(meta)
        .map_err(|e| diesel::result::Error::SerializationError(Box::new(e)))?;

    diesel::insert_into(token::table)
        .values((
            token::meta.eq(meta_text),
            token::expiration.eq(naive_timestamp_to_text(&expires.naive_utc())),
        ))
        .execute(conn)?;

    Ok(())
}

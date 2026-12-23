// ? ---------------------------------------------------------------------------
// ? Issue an account email code
//
// Throttle check, supersession of the earlier codes of the same account and
// address, and insert, in one transaction. Transaction-scoped advisory locks
// on the account, then on the address (always in that order, so two requests
// cannot deadlock), serialize concurrent requests of one account and of one
// address, so two of them cannot both pass the check (`FOR UPDATE` locks
// nothing when no row exists yet).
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

use crate::schema::token as token_model;

use chrono::{DateTime, Duration, Local};
use diesel::{
    prelude::*,
    sql_types::{BigInt, Text, Timestamptz},
    PgConnection,
};
use myc_core::domain::dtos::token::{
    AccountEmailCodeIssuance, EmailOwnershipTokenMeta,
    ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS,
    MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS,
    MAX_FAILED_PAIR_EMAIL_CODE_ATTEMPTS, MAX_PENDING_ACCOUNT_EMAIL_CODES,
    MAX_PENDING_ADDRESS_EMAIL_CODES,
};
use serde_json::to_value;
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
        COUNT(*) FILTER (
            WHERE meta->'email'->>'username' = $2
            AND meta->'email'->>'domain' = $3
            AND expiration > $4
        ) AS recent,
        COUNT(*) AS pending,
        COALESCE(SUM(COALESCE((meta->>'failedAttempts')::bigint, 0)) FILTER (
            WHERE meta->'email'->>'username' = $2
            AND meta->'email'->>'domain' = $3
        ), 0)::bigint AS pair_failed_attempts
    FROM token
    WHERE meta->>'accountId' = $1
    AND meta->>'code' IS NOT NULL
    AND expiration > now()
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
        COALESCE(SUM(COALESCE((meta->>'failedAttempts')::bigint, 0)), 0)
            ::bigint AS failed_attempts
    FROM token
    WHERE meta->>'accountId' IS NOT NULL
    AND meta->>'code' IS NOT NULL
    AND meta->'email'->>'username' = $1
    AND meta->'email'->>'domain' = $2
    AND expiration > now()
    "#;

const SUPERSEDE_EARLIER_CODES_SQL: &str = r#"
    UPDATE token
    SET meta = jsonb_set(meta, '{superseded}', 'true'::jsonb)
    WHERE meta->>'accountId' = $1
    AND meta->>'code' IS NOT NULL
    AND meta->'email'->>'username' = $2
    AND meta->'email'->>'domain' = $3
    AND expiration > now()
    "#;

const LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtext($1))";

pub(super) fn issue_account_email_code(
    conn: &mut PgConnection,
    meta: &EmailOwnershipTokenMeta,
    account_id: Uuid,
    expires: DateTime<Local>,
) -> Result<AccountEmailCodeIssuance, diesel::result::Error> {
    conn.transaction(|conn| {
        diesel::sql_query(LOCK_SQL)
            .bind::<Text, _>(format!("account-email-code:{account_id}"))
            .execute(conn)?;

        diesel::sql_query(LOCK_SQL)
            .bind::<Text, _>(format!(
                "account-email-code-address:{}@{}",
                meta.email.username, meta.email.domain
            ))
            .execute(conn)?;

        if is_throttled(conn, meta, account_id, expires)?
            || is_address_throttled(conn, meta)?
        {
            return Ok(AccountEmailCodeIssuance::Throttled);
        }

        diesel::sql_query(SUPERSEDE_EARLIER_CODES_SQL)
            .bind::<Text, _>(account_id.to_string())
            .bind::<Text, _>(&meta.email.username)
            .bind::<Text, _>(&meta.email.domain)
            .execute(conn)?;

        insert_code(conn, meta, expires)?;

        Ok(AccountEmailCodeIssuance::Created)
    })
}

fn is_throttled(
    conn: &mut PgConnection,
    meta: &EmailOwnershipTokenMeta,
    account_id: Uuid,
    expires: DateTime<Local>,
) -> Result<bool, diesel::result::Error> {
    let cooldown_ends_at =
        expires - Duration::seconds(ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS);

    let codes = diesel::sql_query(PENDING_CODES_SQL)
        .bind::<Text, _>(account_id.to_string())
        .bind::<Text, _>(&meta.email.username)
        .bind::<Text, _>(&meta.email.domain)
        .bind::<Timestamptz, _>(cooldown_ends_at.naive_utc())
        .get_result::<PendingCodes>(conn)?;

    Ok(codes.recent > 0
        || codes.pair_failed_attempts >= MAX_FAILED_PAIR_EMAIL_CODE_ATTEMPTS
        || codes.pending >= MAX_PENDING_ACCOUNT_EMAIL_CODES)
}

fn is_address_throttled(
    conn: &mut PgConnection,
    meta: &EmailOwnershipTokenMeta,
) -> Result<bool, diesel::result::Error> {
    let codes = diesel::sql_query(ADDRESS_CODES_SQL)
        .bind::<Text, _>(&meta.email.username)
        .bind::<Text, _>(&meta.email.domain)
        .get_result::<AddressCodes>(conn)?;

    Ok(codes.pending >= MAX_PENDING_ADDRESS_EMAIL_CODES
        || codes.failed_attempts >= MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS)
}

fn insert_code(
    conn: &mut PgConnection,
    meta: &EmailOwnershipTokenMeta,
    expires: DateTime<Local>,
) -> Result<(), diesel::result::Error> {
    let meta_value = to_value(meta)
        .map_err(|e| diesel::result::Error::SerializationError(Box::new(e)))?;

    diesel::insert_into(token_model::table)
        .values((
            token_model::meta.eq(meta_value),
            token_model::expiration.eq(expires.naive_utc()),
        ))
        .execute(conn)?;

    Ok(())
}

use crate::rate_limit_pool::RateLimitPool;

use async_trait::async_trait;
use diesel::{
    sql_query,
    sql_types::{Array, BigInt, Bool, Text},
    QueryableByName, RunQueryDsl,
};
use myc_core::domain::{
    dtos::{
        native_error_codes::NativeErrorCodes,
        rate_limit::{
            consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
            gcra_step::GcraStep, lock_outcome::LockOutcome,
        },
    },
    entities::RateLimitStore,
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};

const CONSUME_SQL: &str =
    "SELECT allowed, retry_after_us, remaining, reset_us, \
     committed FROM rate_limit_consume_weighted($1, $2, $3, $4, $5)";

/// One row of `rate_limit_consume_weighted`, one per lock, in request order.
#[derive(QueryableByName)]
struct ConsumeRow {
    #[diesel(sql_type = Bool)]
    allowed: bool,
    #[diesel(sql_type = BigInt)]
    retry_after_us: i64,
    #[diesel(sql_type = BigInt)]
    remaining: i64,
    #[diesel(sql_type = BigInt)]
    reset_us: i64,
    #[diesel(sql_type = Bool)]
    committed: bool,
}

/// Postgres rate limit store: one statement per decision, running the
/// `rate_limit_consume_weighted` function inside one transaction. The database
/// writes the TATs itself, so the store never needs to return them.
pub struct PostgresRateLimitStore {
    pool: RateLimitPool,
}

impl PostgresRateLimitStore {
    pub fn new(pool: RateLimitPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl RateLimitStore for PostgresRateLimitStore {
    #[tracing::instrument(name = "postgres_rate_limit_consume", skip_all)]
    async fn consume(
        &self,
        request: &ConsumeRequest,
    ) -> Result<ConsumeOutcome, MappedErrors> {
        if request.is_empty() {
            return Ok(ConsumeOutcome::new(vec![], true));
        }

        let pool = self.pool.clone();
        let owned = request.clone();
        // The driver is blocking: keep it off the async workers.
        let rows =
            tokio::task::spawn_blocking(move || run_consume(&pool, &owned))
                .await
                .map_err(|err| {
                    fetching_err(format!("Rate limit task failed: {err}"))
                        .with_code(NativeErrorCodes::MYC00047)
                })??;

        outcome_from_rows(request, &rows)
    }

    fn backend_name(&self) -> &'static str {
        "postgres"
    }
}

fn run_consume(
    pool: &RateLimitPool,
    request: &ConsumeRequest,
) -> Result<Vec<ConsumeRow>, MappedErrors> {
    let mut conn = pool.get().map_err(|err| {
        tracing::error!("Failed to get rate limit connection: {err}");

        fetching_err("Failed to get rate limit connection")
            .with_code(NativeErrorCodes::MYC00047)
    })?;

    sql_query(CONSUME_SQL)
        .bind::<Array<Text>, _>(keys_of(request))
        .bind::<Array<BigInt>, _>(intervals_of(request))
        .bind::<Array<BigInt>, _>(costs_of(request))
        .bind::<Array<BigInt>, _>(tolerances_of(request))
        .bind::<Array<Bool>, _>(enforced_of(request))
        .load::<ConsumeRow>(&mut conn)
        .map_err(|err| {
            tracing::error!("Error on postgres rate limit consume: {err}");

            fetching_err("Error on postgres rate limit consume")
                .with_code(NativeErrorCodes::MYC00047)
        })
}

fn keys_of(request: &ConsumeRequest) -> Vec<String> {
    request
        .locks()
        .iter()
        .map(|lock| lock.key.value().to_string())
        .collect()
}

fn intervals_of(request: &ConsumeRequest) -> Vec<i64> {
    request
        .locks()
        .iter()
        .map(|lock| to_i64(lock.gcra.interval_us))
        .collect()
}

fn costs_of(request: &ConsumeRequest) -> Vec<i64> {
    request
        .locks()
        .iter()
        .map(|lock| to_i64(lock.gcra.cost_us))
        .collect()
}

fn tolerances_of(request: &ConsumeRequest) -> Vec<i64> {
    request
        .locks()
        .iter()
        .map(|lock| to_i64(lock.gcra.tolerance_us))
        .collect()
}

fn enforced_of(request: &ConsumeRequest) -> Vec<bool> {
    request.locks().iter().map(|lock| lock.enforced).collect()
}

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn to_u64(value: i64) -> u64 {
    u64::try_from(value.max(0)).unwrap_or(0)
}

fn outcome_from_rows(
    request: &ConsumeRequest,
    rows: &[ConsumeRow],
) -> Result<ConsumeOutcome, MappedErrors> {
    if rows.len() != request.locks().len() {
        return fetching_err(format!(
            "Rate limit function returned {} rows for {} locks",
            rows.len(),
            request.locks().len()
        ))
        .as_error();
    }

    let committed = rows.iter().all(|row| row.committed);
    let locks = request
        .locks()
        .iter()
        .zip(rows)
        .map(|(lock, row)| LockOutcome {
            scope: lock.scope,
            step: step_of(row),
            enforced: lock.enforced,
        })
        .collect();

    Ok(ConsumeOutcome::new(locks, committed))
}

/// `new_tat_us` stays 0 here: the function already wrote the TAT itself.
fn step_of(row: &ConsumeRow) -> GcraStep {
    GcraStep {
        allowed: row.allowed,
        new_tat_us: 0,
        retry_after_us: to_u64(row.retry_after_us),
        remaining: u32::try_from(row.remaining.max(0)).unwrap_or(u32::MAX),
        reset_us: to_u64(row.reset_us),
    }
}

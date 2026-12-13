use crate::rate_limit_pool::RateLimitPool;

use diesel::{sql_query, sql_types::BigInt, QueryableByName, RunQueryDsl};
use std::time::Duration;

const SWEEP_BATCH_SIZE: i64 = 10_000;

#[derive(QueryableByName)]
struct DeletedRows {
    #[diesel(sql_type = BigInt)]
    deleted: i64,
}

/// Starts the periodic removal of rate limit rows whose window has passed.
pub fn spawn_rate_limit_sweeper(pool: RateLimitPool, interval_secs: u64) {
    tokio::spawn(run_rate_limit_sweeper(pool, interval_secs));
}

#[tracing::instrument(name = "run_rate_limit_sweeper", skip_all)]
async fn run_rate_limit_sweeper(pool: RateLimitPool, interval_secs: u64) {
    let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));

    loop {
        ticker.tick().await;
        let pool = pool.clone();
        let swept = tokio::task::spawn_blocking(move || {
            sweep_expired_rate_limit_rows(&pool)
        })
        .await;

        if let Err(err) = swept {
            tracing::error!("Rate limit sweep task failed: {err}");
        }
    }
}

/// Deletes expired rows ten thousand at a time, so no single statement holds
/// the table for long.
///
/// A row locked by a decision in flight is skipped and left for the next
/// sweep: the sweeper never waits on `rate_limit_consume`, so the two cannot
/// deadlock. The expiry is tested again on delete, so a row is removed only
/// while it is still expired.
pub fn sweep_expired_rate_limit_rows(pool: &RateLimitPool) {
    let Ok(mut conn) = pool.get() else {
        tracing::error!("Failed to get DB connection for rate limit sweep");
        return;
    };

    loop {
        let batch = sql_query(
            "WITH doomed AS (\
                 SELECT ctid FROM rate_limit_state \
                 WHERE expires_at <= now() LIMIT $1 \
                 FOR UPDATE SKIP LOCKED\
             ), gone AS (\
                 DELETE FROM rate_limit_state \
                 WHERE ctid IN (SELECT ctid FROM doomed) \
                 AND expires_at <= now() RETURNING 1\
             ) SELECT COUNT(*)::bigint AS deleted FROM gone",
        )
        .bind::<BigInt, _>(SWEEP_BATCH_SIZE)
        .get_result::<DeletedRows>(&mut conn);

        match batch {
            Ok(rows) if rows.deleted == SWEEP_BATCH_SIZE => continue,
            Ok(_) => return,
            Err(err) => {
                tracing::error!("Failed to sweep rate limit rows: {err}");
                return;
            }
        }
    }
}

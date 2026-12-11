use diesel::{
    r2d2::{ConnectionManager, CustomizeConnection, Error as R2d2Error, Pool},
    PgConnection, RunQueryDsl,
};
use mycelium_base::utils::errors::{creation_err, MappedErrors};
use std::time::Duration;

const POOL_SIZE: u32 = 8;

/// Dedicated pool for rate limit checks, apart from the main pool, so a
/// rate limit burst never takes connections from the rest of the gateway.
pub type RateLimitPool = Pool<ConnectionManager<PgConnection>>;

/// Caps each statement so a slow query cannot hold a connection for long.
#[derive(Debug)]
struct StatementTimeout(Duration);

impl CustomizeConnection<PgConnection, R2d2Error> for StatementTimeout {
    fn on_acquire(&self, conn: &mut PgConnection) -> Result<(), R2d2Error> {
        let millis = self.0.as_millis();

        diesel::sql_query(format!("SET statement_timeout = '{millis}ms'"))
            .execute(conn)
            .map(|_| ())
            .map_err(R2d2Error::QueryError)
    }
}

/// Builds the rate limit pool. `statement_timeout` is twice the backend
/// timeout, so the application gives up before the database does.
pub fn build_rate_limit_pool(
    database_url: &str,
    backend_timeout: Duration,
) -> Result<RateLimitPool, MappedErrors> {
    let manager = ConnectionManager::<PgConnection>::new(database_url);

    // `build_unchecked` does not wait for the connections to open: a database
    // that is slow or unreachable at boot must not block the builder for the
    // backend timeout. `check_rate_limit_pool` does the boot-time check.
    Ok(Pool::builder()
        .max_size(POOL_SIZE)
        .min_idle(Some(1))
        .connection_timeout(backend_timeout)
        .connection_customizer(Box::new(StatementTimeout(backend_timeout * 2)))
        .build_unchecked(manager))
}

/// Opens one connection within `timeout`, so the boot fails fast when the
/// database is unreachable, instead of failing on the first decision.
pub async fn check_rate_limit_pool(
    pool: &RateLimitPool,
    timeout: Duration,
) -> Result<(), MappedErrors> {
    let pool = pool.clone();
    tokio::task::spawn_blocking(move || pool.get_timeout(timeout).map(drop))
        .await
        .map_err(|err| {
            creation_err(format!("Rate limit check task failed: {err}"))
        })?
        .map_err(|err| {
            creation_err(format!("Rate limit database unreachable: {err}"))
        })
}

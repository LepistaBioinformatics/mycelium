use crate::{
    initialize_modules::BackendModules, models::config_handler::ConfigHandler,
};

use myc_core::domain::entities::RateLimitStore;
use mycelium_base::utils::errors::MappedErrors;
use std::{sync::Arc, time::Duration};

/// The backend store of the selected mode: Redis in full, Postgres in
/// postgres-only, memory in standalone. Built only when a limit is declared.
#[cfg(feature = "full")]
#[tracing::instrument(name = "build_rate_limit_store", skip_all)]
pub(crate) async fn build_rate_limit_store(
    _config: &ConfigHandler,
    modules: &BackendModules,
    backend_timeout: Duration,
) -> Result<Arc<dyn RateLimitStore>, MappedErrors> {
    use myc_adapters_shared_lib::models::SharedClientProvider;
    use myc_kv::repositories::{
        build_rate_limit_connection, RedisRateLimitStore,
    };
    use shaku::HasComponent;

    let shared: Arc<dyn SharedClientProvider> = modules.shared_module.resolve();
    let connection = build_rate_limit_connection(
        &shared.get_redis_client(),
        backend_timeout,
    )
    .await?;

    Ok(Arc::new(RedisRateLimitStore::new(connection)))
}

#[cfg(feature = "postgres-only")]
#[tracing::instrument(name = "build_rate_limit_store", skip_all)]
pub(crate) async fn build_rate_limit_store(
    config: &ConfigHandler,
    _modules: &BackendModules,
    backend_timeout: Duration,
) -> Result<Arc<dyn RateLimitStore>, MappedErrors> {
    use myc_postgres_kv::{
        rate_limit_pool::{build_rate_limit_pool, check_rate_limit_pool},
        rate_limit_sweeper::spawn_rate_limit_sweeper,
        repositories::PostgresRateLimitStore,
    };

    let database_url = rate_limit_database_url(config).await?;
    let pool = build_rate_limit_pool(&database_url, backend_timeout)?;
    check_rate_limit_pool(&pool, Duration::from_secs(5)).await?;
    spawn_rate_limit_sweeper(pool.clone(), 60);

    Ok(Arc::new(PostgresRateLimitStore::new(pool)))
}

/// The `diesel.databaseUrl` of the configuration, as the rate limit pool uses it.
#[cfg(feature = "postgres-only")]
async fn rate_limit_database_url(
    config: &ConfigHandler,
) -> Result<String, MappedErrors> {
    config
        .diesel
        .database_url
        .async_get_or_error()
        .await
        .map_err(|err| {
            mycelium_base::utils::errors::creation_err(format!(
                "Error on get database url for rate limit: {err}"
            ))
        })
}

#[cfg(feature = "standalone")]
#[tracing::instrument(name = "build_rate_limit_store", skip_all)]
pub(crate) async fn build_rate_limit_store(
    _config: &ConfigHandler,
    _modules: &BackendModules,
    _backend_timeout: Duration,
) -> Result<Arc<dyn RateLimitStore>, MappedErrors> {
    Ok(Arc::new(myc_mem_db::rate_limit::MemoryRateLimitStore::new()))
}

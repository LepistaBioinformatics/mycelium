use super::{build_mem_db_module::build_mem_db_module, BackendModules};
use crate::models::{
    active_backend_modules::{KVAppModule, SqlAppModule},
    config_handler::ConfigHandler,
};

use myc_core::domain::dtos::resource_audit_log::NewResourceAuditLogEvent;
use myc_diesel::repositories::{
    DieselDbPoolProvider, DieselDbPoolProviderParameters,
    LocalMessageReadSqlDbRepository, LocalMessageReadSqlDbRepositoryParameters,
    ResourceAuditLogRegistrationSqlDbRepository,
    ResourceAuditLogRegistrationSqlDbRepositoryParameters,
};
use myc_notifier::repositories::{
    select_local_transport, LocalNotifierAppModule,
    LocalTransportMessageSendingRepository,
    LocalTransportMessageSendingRepositoryParameters,
};
use myc_postgres_kv::config::{
    spawn_expiry_sweeper, PgKvPoolProviderImpl, PgKvPoolProviderImplParameters,
};
use mycelium_base::utils::errors::MappedErrors;
use std::sync::Arc;
use tokio::sync::mpsc::Receiver;

/// Initialize the modules for the application (postgres-only mode: PostgreSQL
/// persistence + Postgres-backed KV cache + real SMTP, no Redis; multi-pod).
///
/// Mirrors full mode's persistence and SMTP delivery but swaps the Redis KV
/// cache for the `kv_artifact` Postgres table (reusing the SAME connection
/// pool) and drops `SharedAppModule` entirely -- nothing resolves it without
/// Redis. The email queue is the shared `message_queue` table, claimed
/// multi-pod-safe by the diesel `LocalMessageReading` (SELECT ... FOR UPDATE
/// SKIP LOCKED). Returns the same module set as standalone.
pub(crate) async fn initialize_modules(
    config: &ConfigHandler,
) -> Result<(BackendModules, Receiver<NewResourceAuditLogEvent>), MappedErrors>
{
    let (resource_audit_log_tx, resource_audit_log_rx) =
        tokio::sync::mpsc::channel::<NewResourceAuditLogEvent>(2048);

    // ? Build the Postgres pool once and share it between the SQL module and
    // ? the Postgres KV cache adapter -- a single pool, no second set of
    // ? connections.
    let database_url =
        match config.diesel.database_url.async_get_or_error().await {
            Ok(url) => url,
            Err(err) => panic!("Error on get database url: {err}"),
        };

    let pool = DieselDbPoolProvider::new(database_url.as_str());

    let visibility_timeout_secs = match config
        .queue
        .visibility_timeout_secs
        .async_get_or_error()
        .await
    {
        Ok(secs) => secs,
        Err(err) => panic!("Error on get visibility timeout: {err}"),
    };

    let sql_module = Arc::new(
        SqlAppModule::builder()
            .with_component_parameters::<DieselDbPoolProvider>(
                DieselDbPoolProviderParameters { pool: pool.clone() },
            )
            .with_component_parameters::<LocalMessageReadSqlDbRepository>(
                LocalMessageReadSqlDbRepositoryParameters {
                    visibility_timeout_secs,
                },
            )
            .with_component_parameters::<ResourceAuditLogRegistrationSqlDbRepository>(
                ResourceAuditLogRegistrationSqlDbRepositoryParameters {
                    sender: resource_audit_log_tx,
                },
            )
            .build(),
    );

    // ? Postgres-backed KV cache, seeded with the shared pool. A background
    // ? sweeper reclaims expired rows; lazy expiry on read remains the
    // ? correctness source of truth.
    let kv_module = Arc::new(
        KVAppModule::builder()
            .with_component_parameters::<PgKvPoolProviderImpl>(
                PgKvPoolProviderImplParameters { pool: pool.clone() },
            )
            .build(),
    );

    spawn_expiry_sweeper(pool.clone(), 60);

    // ? Real SMTP is required in postgres-only mode (it is full-minus-Redis,
    // ? not standalone). Reuse the local-transport module with SMTP always
    // ? selected; no Redis client is constructed.
    let smtp_transport = match config.smtp.to_owned().build_transport().await {
        Ok(transport) => Some(transport),
        Err(err) => panic!("Error building SMTP transport: {err}"),
    };

    let notifier_module = Arc::new(
        LocalNotifierAppModule::builder()
            .with_component_parameters::<LocalTransportMessageSendingRepository>(
                LocalTransportMessageSendingRepositoryParameters {
                    transport: select_local_transport(smtp_transport, None),
                },
            )
            .build(),
    );

    let mem_module = build_mem_db_module(config).await;

    Ok((
        BackendModules {
            sql_module,
            notifier_module,
            kv_module,
            mem_module,
        },
        resource_audit_log_rx,
    ))
}

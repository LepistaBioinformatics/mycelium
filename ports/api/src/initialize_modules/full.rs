use super::{build_mem_db_module::build_mem_db_module, BackendModules};
use crate::models::{
    active_backend_modules::{KVAppModule, SqlAppModule},
    config_handler::ConfigHandler,
};

use myc_adapters_shared_lib::models::{
    SharedAppModule, SharedClientImpl, SharedClientImplParameters,
    SharedClientProvider,
};
use myc_core::domain::dtos::resource_audit_log::NewResourceAuditLogEvent;
use myc_diesel::repositories::{
    DieselDbPoolProvider, DieselDbPoolProviderParameters,
    LocalMessageReadSqlDbRepository, LocalMessageReadSqlDbRepositoryParameters,
    ResourceAuditLogRegistrationSqlDbRepository,
    ResourceAuditLogRegistrationSqlDbRepositoryParameters,
};
use myc_notifier::{
    models::ClientProvider,
    repositories::{
        NotifierAppModule, NotifierClientImpl, NotifierClientImplParameters,
    },
};
use mycelium_base::utils::errors::MappedErrors;
use std::sync::Arc;
use tokio::sync::mpsc::Receiver;

/// Initialize the modules for the application (full mode: PostgreSQL +
/// Redis + SMTP).
///
/// This function initializes the modules for the application based on the
/// configuration provided. The modules are
/// - SQL module
/// - Shared module
/// - Notifier module
/// - KV module
/// - MemDb module
///
/// The function returns the initialized modules and the receiving end of the
/// resource audit log channel.
///
pub(crate) async fn initialize_modules(
    config: &ConfigHandler,
) -> Result<(BackendModules, Receiver<NewResourceAuditLogEvent>), MappedErrors>
{
    let (resource_audit_log_tx, resource_audit_log_rx) =
        tokio::sync::mpsc::channel::<NewResourceAuditLogEvent>(2048);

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
                DieselDbPoolProviderParameters {
                    pool: DieselDbPoolProvider::new(
                        &match config
                            .diesel
                            .database_url
                            .async_get_or_error()
                            .await
                        {
                            Ok(url) => url,
                            Err(err) => {
                                panic!("Error on get database url: {err}")
                            }
                        }
                        .as_str(),
                    ),
                },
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

    let shared_provider =
        match SharedClientImpl::new(config.redis.to_owned()).await {
            Ok(provider) => provider,
            Err(err) => panic!("Error on initialize shared provider: {err}"),
        };

    let shared_module = Arc::new(
        SharedAppModule::builder()
            .with_component_parameters::<SharedClientImpl>(
                SharedClientImplParameters {
                    redis_client: shared_provider.get_redis_client(),
                    redis_config: shared_provider.get_redis_config(),
                },
            )
            .build(),
    );

    let notifier_provider = match NotifierClientImpl::new(
        config.queue.to_owned(),
        config.redis.to_owned(),
        config.smtp.to_owned(),
    )
    .await
    {
        Ok(provider) => provider,
        Err(err) => panic!("Error on initialize notifier provider: {err}"),
    };

    let notifier_module = Arc::new(
        NotifierAppModule::builder()
            .with_component_parameters::<SharedClientImpl>(
                SharedClientImplParameters {
                    redis_client: shared_provider.get_redis_client(),
                    redis_config: shared_provider.get_redis_config(),
                },
            )
            .with_component_parameters::<NotifierClientImpl>(
                NotifierClientImplParameters {
                    smtp_client: notifier_provider.get_smtp_client(),
                    queue_config: notifier_provider.get_queue_config(),
                },
            )
            .build(),
    );

    let kv_module = Arc::new(
        KVAppModule::builder()
            .with_component_parameters::<SharedClientImpl>(
                SharedClientImplParameters {
                    redis_client: shared_provider.get_redis_client(),
                    redis_config: shared_provider.get_redis_config(),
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
            shared_module,
        },
        resource_audit_log_rx,
    ))
}

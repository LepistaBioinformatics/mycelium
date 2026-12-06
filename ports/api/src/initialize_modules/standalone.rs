use super::{build_mem_db_module::build_mem_db_module, BackendModules};
use crate::models::{
    active_backend_modules::{KVAppModule, SqlAppModule},
    config_handler::ConfigHandler,
};

use myc_config::optional_config::OptionalConfig;
use myc_core::domain::dtos::resource_audit_log::NewResourceAuditLogEvent;
use myc_diesel_sqlite::{
    config::{
        DieselSqliteDbPoolProvider, DieselSqliteDbPoolProviderParameters,
    },
    migration::provision_database,
    repositories::resource_audit_log::{
        ResourceAuditLogRegistrationSqlDbRepository,
        ResourceAuditLogRegistrationSqlDbRepositoryParameters,
    },
};
use myc_moka_cache::config::{
    MokaCacheProviderImpl, MokaCacheProviderImplParameters,
};
use myc_notifier::repositories::{
    select_local_transport, LocalNotifierAppModule,
    LocalTransportMessageSendingRepository,
    LocalTransportMessageSendingRepositoryParameters,
};
use mycelium_base::utils::errors::MappedErrors;
use std::sync::Arc;
use tokio::sync::mpsc::Receiver;

/// Initialize the modules for the application (standalone mode: SQLite +
/// in-process moka cache + stub/file email, no external services).
///
/// Mirrors the full-mode function's role but with no `SharedAppModule` --
/// nothing else in `ports/api` resolves it, since it exists only to carry a
/// Redis client, and standalone has no Redis.
pub(crate) async fn initialize_modules(
    config: &ConfigHandler,
) -> Result<(BackendModules, Receiver<NewResourceAuditLogEvent>), MappedErrors>
{
    let sqlite_path = match config.sqlite.path.async_get_or_error().await {
        Ok(path) => path,
        Err(err) => panic!("Error on get sqlite path: {err}"),
    };

    if let Err(err) = provision_database(&sqlite_path) {
        panic!("Error provisioning SQLite database: {err}");
    }

    let (resource_audit_log_tx, resource_audit_log_rx) =
        tokio::sync::mpsc::channel::<NewResourceAuditLogEvent>(2048);

    let sql_module = Arc::new(
        SqlAppModule::builder()
            .with_component_parameters::<DieselSqliteDbPoolProvider>(
                DieselSqliteDbPoolProviderParameters {
                    pool: DieselSqliteDbPoolProvider::new(&sqlite_path),
                },
            )
            .with_component_parameters::<ResourceAuditLogRegistrationSqlDbRepository>(
                ResourceAuditLogRegistrationSqlDbRepositoryParameters {
                    sender: resource_audit_log_tx,
                },
            )
            .build(),
    );

    let kv_module = Arc::new(
        KVAppModule::builder()
            .with_component_parameters::<MokaCacheProviderImpl>(
                MokaCacheProviderImplParameters {
                    cache: MokaCacheProviderImpl::new().cache,
                },
            )
            .build(),
    );

    // ? -----------------------------------------------------------------------
    // ? LOCAL EMAIL TRANSPORT
    //
    // Real SMTP is opt-in in standalone (SM-R8): if `[smtp]` is configured,
    // resolve a real `SmtpTransport` and let `select_local_transport`'s
    // existing SMTP > file > stub precedence pick it up. If instead
    // `[localEmail]` sets a directory (issue #169), mail is written as `.eml`
    // files there; otherwise (the common zero-config case) it falls through to
    // the stub, which renders each email human-readably to the terminal.
    // ? -----------------------------------------------------------------------
    let smtp_transport = match config.smtp.to_owned() {
        OptionalConfig::Enabled(smtp_config) => {
            match smtp_config.build_transport().await {
                Ok(transport) => Some(transport),
                Err(err) => panic!("Error building SMTP transport: {err}"),
            }
        }
        OptionalConfig::Disabled => None,
    };

    let local_email_dir = match config.local_email.to_owned() {
        OptionalConfig::Enabled(local_email_config) => {
            match local_email_config.ensure_dir() {
                Ok(dir) => Some(dir),
                Err(err) => {
                    panic!("Error preparing local email dir: {err}")
                }
            }
        }
        OptionalConfig::Disabled => None,
    };

    let notifier_module = Arc::new(
        LocalNotifierAppModule::builder()
            .with_component_parameters::<LocalTransportMessageSendingRepository>(
                LocalTransportMessageSendingRepositoryParameters {
                    transport: select_local_transport(
                        smtp_transport,
                        local_email_dir,
                    ),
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

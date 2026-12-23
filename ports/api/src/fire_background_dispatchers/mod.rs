//! Boot step: start the background workers (email, webhook, resource audit
//! log, services health and, with `federation`, the peer rounds) before the
//! server accepts traffic.

#[cfg(feature = "federation")]
mod fire_federation_dispatcher;
#[cfg(feature = "federation")]
mod stop_federation_dispatcher;

#[cfg(feature = "federation")]
pub(crate) use fire_federation_dispatcher::fire_federation_dispatcher;
#[cfg(feature = "federation")]
pub(crate) use stop_federation_dispatcher::stop_federation_dispatcher;

use crate::{
    dispatchers::{
        email_dispatcher, resource_audit_log_dispatcher,
        services_health_dispatcher, webhook_dispatcher,
    },
    initialize_modules::BackendModules,
    models::config_handler::ConfigHandler,
};

use myc_core::domain::{
    dtos::resource_audit_log::NewResourceAuditLogEvent,
    entities::{
        KnownDeviceRegistration, LocalMessageReading, LocalMessageWrite,
        LoginEventRegistration, NotificationDispatchRegistration,
        RemoteMessageWrite,
    },
};
use shaku::HasComponent;
use tokio::sync::mpsc::Receiver;
use tracing::{info, Instrument, Span};

/// Fire the email, webhook, resource audit log and services health
/// dispatchers, in that order, each inside the boot `span`
pub(crate) async fn fire_background_dispatchers(
    config: &ConfigHandler,
    modules: &BackendModules,
    resource_audit_log_rx: Receiver<NewResourceAuditLogEvent>,
    span: &Span,
) {
    let sql_module = &modules.sql_module;

    // ? -----------------------------------------------------------------------
    // ? FIRE THE EMAIL DISPATCHER
    //
    // The email dispatcher should be fired to allow emails to be sent.
    // Dispatching will occur in a separate thread.
    //
    // ? -----------------------------------------------------------------------
    info!("Fire email dispatcher");

    email_dispatcher(
        config.queue.to_owned(),
        HasComponent::<dyn LocalMessageReading>::resolve(&**sql_module),
        HasComponent::<dyn LocalMessageWrite>::resolve(&**sql_module),
        HasComponent::<dyn RemoteMessageWrite>::resolve(
            &*modules.notifier_module,
        ),
        HasComponent::<dyn NotificationDispatchRegistration>::resolve(
            &**sql_module,
        ),
        config.core.service_notifications.retention_days,
        HasComponent::<dyn LoginEventRegistration>::resolve(&**sql_module),
        HasComponent::<dyn KnownDeviceRegistration>::resolve(&**sql_module),
        config.core.login_tracking.to_owned(),
    )
    .instrument(span.to_owned())
    .await;

    // ? -----------------------------------------------------------------------
    // ? FIRE THE WEBHOOK DISPATCHER
    //
    // The webhook dispatcher should be fired to allow webhooks to be dispatched.
    // Dispatching will occur in a separate thread.
    //
    // ? -----------------------------------------------------------------------
    info!("Fire webhook dispatcher");

    webhook_dispatcher(config.core.to_owned(), sql_module.clone())
        .instrument(span.to_owned())
        .await;

    // ? -----------------------------------------------------------------------
    // ? FIRE THE RESOURCE AUDIT LOG DISPATCHER
    //
    // The resource audit log dispatcher should be fired to allow resource
    // audit log events to be persisted. Dispatching will occur in a separate
    // thread.
    //
    // ? -----------------------------------------------------------------------
    info!("Fire resource audit log dispatcher");

    resource_audit_log_dispatcher(sql_module.clone(), resource_audit_log_rx)
        .instrument(span.to_owned())
        .await;

    // ? -----------------------------------------------------------------------
    // ? FIRE THE SERVICES HEALTH DISPATCHER
    //
    // The services health dispatcher should be fired to allow the services
    // health to be checked.
    //
    // ? -----------------------------------------------------------------------
    info!("Fire services health dispatcher");

    services_health_dispatcher(config.api.clone(), modules.mem_module.clone())
        .instrument(span.to_owned())
        .await;
}

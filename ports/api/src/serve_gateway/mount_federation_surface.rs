use super::FederationAppState;
use crate::{
    models::active_backend_modules::SqlAppModule,
    rest::{
        federation::configure_federation_endpoints,
        index::{instance_self_description_endpoints, role_catalog_endpoints},
    },
};

use actix_web::{
    body::MessageBody,
    dev::{ServiceFactory, ServiceRequest, ServiceResponse},
    web, App, Error,
};
use myc_core::domain::entities::{GuestRoleFetching, InstanceSettingsFetching};
use shaku::HasComponent;
use std::sync::Arc;

/// Mount the federation state and its public and peer-authenticated
/// endpoints
///
/// Instance self-description (FED-03) is public like `/app-config`. The
/// prepared federation is `None` when `[core.federation]` is absent; the
/// endpoint then and while the runtime switch is off answers 404.
///
pub(super) fn mount_federation_surface<T, B>(
    app: App<T>,
    federation: &FederationAppState,
    sql_module: &Arc<SqlAppModule>,
) -> App<T>
where
    B: MessageBody,
    T: ServiceFactory<
        ServiceRequest,
        Config = (),
        Response = ServiceResponse<B>,
        Error = Error,
        InitError = (),
    >,
{
    let instance_settings: Arc<dyn InstanceSettingsFetching> =
        sql_module.resolve();
    let guest_roles: Arc<dyn GuestRoleFetching> = sql_module.resolve();

    let app = app
        .app_data(web::Data::new(federation.prepared.clone()))
        .app_data(federation.refresh_throttle.clone())
        .app_data(web::Data::from(instance_settings))
        .app_data(web::Data::from(guest_roles))
        .configure(instance_self_description_endpoints::configure)
        .configure(role_catalog_endpoints::configure);

    // Peer-authenticated endpoints (`/federation/*`), only when
    // `[core.federation]` is present.
    match federation
        .prepared
        .as_ref()
        .zip(federation.peer_client.clone())
    {
        Some((prepared, peer_client)) => configure_federation_endpoints(
            app,
            sql_module,
            prepared,
            peer_client,
        ),
        None => app,
    }
}

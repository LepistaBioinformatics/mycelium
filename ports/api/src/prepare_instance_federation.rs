use crate::{
    federation::{build_peer_client, prepare_federation, RefreshThrottle},
    models::{
        active_backend_modules::SqlAppModule, config_handler::ConfigHandler,
    },
    serve_gateway::FederationAppState,
};

use actix_web::web;
use myc_core::domain::entities::InstanceSettingsRegistration;
use shaku::HasComponent;
use tracing::{Instrument, Span};

/// Prepare instance federation and the client this instance calls its peers
/// with
///
/// Only with `[core.federation]`: derive the federation keys from the HMAC
/// secrets and mint (or read back) the instance id. Any failure aborts the
/// boot. Runs after the modules because the instance id is persisted.
///
pub(crate) async fn prepare_instance_federation(
    config: &ConfigHandler,
    sql_module: &SqlAppModule,
    span: &Span,
) -> std::io::Result<FederationAppState> {
    let federation = prepare_federation(
        config.federation.as_ref(),
        &config.core.account_life_cycle,
        sql_module.resolve_ref() as &dyn InstanceSettingsRegistration,
    )
    .instrument(span.to_owned())
    .await
    .map_err(|err| {
        tracing::error!("Error preparing federation: {err}");

        std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
    })?;

    // The client this instance calls its peers with; only when federating.
    let peer_client = federation
        .as_ref()
        .map(build_peer_client)
        .transpose()
        .map_err(|err| {
            tracing::error!("Error building the peer client: {err}");

            std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
        })?;

    Ok(FederationAppState {
        prepared: federation,
        peer_client,
        // One throttle of background federated refreshes for every worker
        refresh_throttle: web::Data::new(RefreshThrottle::default()),
    })
}

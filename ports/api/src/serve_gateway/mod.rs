//! Assemble the gateway app for every worker and serve it, with TLS when
//! configured.

mod build_cors_policy;
mod build_gateway_app;
mod configure_admin_scope;
mod configure_api_documentation;
mod configure_internal_authentication;
mod configure_public_endpoints;
mod gateway_app_state;
mod inject_boot_state;
#[cfg(feature = "federation")]
mod mount_federation_surface;

#[cfg(feature = "federation")]
pub(crate) use gateway_app_state::FederationAppState;
pub(crate) use gateway_app_state::{
    BootPreparedState, GatewayAppState, ServedContent,
};

#[cfg(feature = "federation")]
use crate::dispatchers::FederationDispatcher;
#[cfg(feature = "federation")]
use crate::fire_background_dispatchers::stop_federation_dispatcher;
use crate::tls::{load_tls_acceptor, report_tls_capabilities};

use actix_web::HttpServer;
use build_gateway_app::build_gateway_app;
use myc_config::optional_config::OptionalConfig;
use tracing::info;

/// Serve the gateway until shutdown, then stop the federation dispatcher
pub(crate) async fn serve_gateway(
    state: GatewayAppState,
    #[cfg(feature = "federation")] federation_dispatcher: Option<
        FederationDispatcher,
    >,
) -> std::io::Result<()> {
    let api_config = state.config.api.clone();

    let server = HttpServer::new(move || build_gateway_app(state.clone()));

    // ? -----------------------------------------------------------------------
    // ? FIRE THE SERVER
    // ? -----------------------------------------------------------------------

    let address = (
        api_config.to_owned().service_ip,
        api_config.to_owned().service_port,
    );

    info!("Listening on Address and Port: {:?}: ", address);

    report_tls_capabilities();

    // ? -----------------------------------------------------------------------
    // ? WITH TLS IF CONFIGURED
    // ? -----------------------------------------------------------------------
    if let OptionalConfig::Enabled(tls_config) = api_config.to_owned().tls {
        let api_config = api_config.clone();

        info!("Load TLS cert and key");

        let builder = load_tls_acceptor(&tls_config)
            .await
            .map_err(|error| std::io::Error::other(error.to_string()))?;

        info!("Fire the server with TLS");
        let served = server
            .bind_openssl(format!("{}:{}", address.0, address.1), builder)?
            .workers(api_config.service_workers.to_owned() as usize)
            .run()
            .await;

        #[cfg(feature = "federation")]
        stop_federation_dispatcher(federation_dispatcher).await;

        return served;
    }

    // ? -----------------------------------------------------------------------
    // ? WITHOUT TLS OTHERWISE
    // ? -----------------------------------------------------------------------
    info!("Fire the server without TLS");
    let served = server
        .bind(address)?
        .workers(api_config.service_workers as usize)
        .run()
        .await;

    #[cfg(feature = "federation")]
    stop_federation_dispatcher(federation_dispatcher).await;

    served
}

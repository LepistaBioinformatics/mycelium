use actix_web::web;
use myc_config::optional_config::OptionalConfig;
use myc_http_tools::models::internal_auth_config::InternalOauthConfig;
use tracing::info;

// ? ---------------------------------------------------------------------------
// ? CONFIGURE INTERNAL AUTHENTICATION
// ? ---------------------------------------------------------------------------

/// Register the internal (database-backed) OAuth2 configuration, only when
/// `[auth.internal]` is enabled
pub(super) fn configure_internal_authentication(
    config: &mut web::ServiceConfig,
    internal: &OptionalConfig<InternalOauthConfig>,
) {
    let OptionalConfig::Enabled(internal_config) = internal else {
        return;
    };

    //
    // Configure OAuth2 Scope
    //
    info!("Configuring Mycelium Internal authentication");
    config.app_data(web::Data::new(internal_config.clone()));
}

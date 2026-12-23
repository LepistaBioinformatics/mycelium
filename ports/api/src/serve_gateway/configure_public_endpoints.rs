use super::configure_api_documentation::configure_api_documentation;
use crate::{
    rest::{
        index::{
            app_public_config_endpoints, heath_check_endpoints,
            profile_signing_jwks_endpoints, public_error_code_endpoints,
        },
        openid::well_known_endpoints,
        service::tools_endpoints as service_tools_endpoints,
    },
    settings::TOOLS_API_SCOPE,
};

use actix_web::web;
use myc_http_tools::models::PublishedProfileKeys;
use serde_json::Value;

/// Mount the unauthenticated gateway endpoints: index, well-known, profile
/// signing JWKS, tools and the API documentation, in that order
pub(super) fn configure_public_endpoints(
    config: &mut web::ServiceConfig,
    published_keys: PublishedProfileKeys,
    redoc_config: Value,
) {
    config
        //
        // Index endpoints
        //
        // Index endpoints allow to check the status of the service
        //
        .service(
            web::scope("/health").configure(heath_check_endpoints::configure),
        )
        .service(
            web::scope("/app-config")
                .configure(app_public_config_endpoints::configure),
        )
        .service(
            web::scope("/error-codes")
                .configure(public_error_code_endpoints::configure),
        )
        //
        // The well known openid configuration path
        //
        // This path is used to get the well known openid configuration
        // from the auth0 server.
        //
        .configure(well_known_endpoints::configure)
        //
        // Public keys of the downstream profile signature (JWKS)
        //
        // Downstream verifiers read them from MYCELIUM_JWKS_URL.
        //
        .app_data(web::Data::new(published_keys))
        .configure(profile_signing_jwks_endpoints::configure)
        //
        // Configure tools routes
        //
        // These endpoints allow users to identify the status of public
        // services.
        //
        .service(
            web::scope(TOOLS_API_SCOPE)
                .configure(service_tools_endpoints::configure),
        )
        //
        // Configure API documentation
        //
        .configure(|config| configure_api_documentation(config, redoc_config));
}

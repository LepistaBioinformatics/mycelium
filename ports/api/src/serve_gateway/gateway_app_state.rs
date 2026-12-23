#[cfg(feature = "federation")]
use crate::federation::{PreparedFederation, RefreshThrottle};
use crate::{
    initialize_modules::BackendModules,
    license_verification_policy::LicenseVerificationPolicy,
    middleware::StaffBootstrapClaimed, models::config_handler::ConfigHandler,
    openapi_processor::ServiceOpenApiSchema,
    profile_cache::ProfileCacheEviction,
    profile_signing::PreparedProfileSigning, rate_limit::PreparedRateLimiting,
    webapp::ServedWebapp,
};

use actix_web::web;
#[cfg(feature = "federation")]
use myc_core::domain::entities::PeerClient;
use myc_core::{
    domain::entities::LoginLocationResolving, models::ServiceTemplates,
};
use serde_json::Value;
use std::sync::Arc;

/// Everything prepared at boot that every server worker mounts into its app
///
/// Cloned once per worker. The `web::Data` and `Arc` members are shared
/// between workers (one staff bootstrap flag, one license verification
/// policy, one profile cache, one refresh throttle, one location resolver
/// for the whole process); everything else is cloned.
///
#[derive(Clone)]
pub(crate) struct GatewayAppState {
    pub(crate) config: ConfigHandler,
    pub(crate) modules: BackendModules,
    pub(crate) boot: BootPreparedState,
    pub(crate) content: ServedContent,

    #[cfg(feature = "federation")]
    pub(crate) federation: FederationAppState,
}

/// Boot results injected into the request handlers
#[derive(Clone)]
pub(crate) struct BootPreparedState {
    pub(crate) profile_signing: PreparedProfileSigning,
    pub(crate) rate_limit: PreparedRateLimiting,
    pub(crate) location_resolver: Arc<dyn LoginLocationResolving>,
    pub(crate) service_templates: web::Data<Option<ServiceTemplates>>,
    pub(crate) staff_bootstrap_claimed: web::Data<StaffBootstrapClaimed>,
    pub(crate) license_verification: web::Data<LicenseVerificationPolicy>,
    pub(crate) profile_cache_eviction: web::Data<ProfileCacheEviction>,
}

/// What the gateway serves besides the APIs: documentation and the webapp
#[derive(Clone)]
pub(crate) struct ServedContent {
    pub(crate) redoc_config: Value,
    pub(crate) tools_registry_schema: ServiceOpenApiSchema,
    pub(crate) served_webapp: Option<ServedWebapp>,
}

/// The federation peer state; both options are `None` without
/// `[core.federation]`
#[cfg(feature = "federation")]
#[derive(Clone)]
pub(crate) struct FederationAppState {
    pub(crate) prepared: Option<PreparedFederation>,
    pub(crate) peer_client: Option<Arc<dyn PeerClient>>,
    pub(crate) refresh_throttle: web::Data<RefreshThrottle>,
}

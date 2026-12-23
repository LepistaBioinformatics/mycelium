use super::GatewayAppState;
use crate::rpc;

use actix_web::web;

/// Register, as app data of one worker, the configuration and the boot
/// results the handlers extract, then the backend modules
pub(super) fn inject_boot_state(
    config: &mut web::ServiceConfig,
    state: &GatewayAppState,
) {
    let core_config = &state.config.core;
    let auth_config = &state.config.auth;
    let boot = &state.boot;
    let modules = &state.modules;

    // ? -----------------------------------------------------------------------
    // ? OpenRPC discovery (server URLs from config / env)
    // ? -----------------------------------------------------------------------
    let openrpc_spec_config =
        rpc::openrpc::OpenRpcSpecConfig::from_api_config(&state.config.api);

    config
        //
        // Inject configuration
        //
        .app_data(web::Data::new(openrpc_spec_config))
        .app_data(web::Data::new(state.content.tools_registry_schema.clone()))
        .app_data(web::Data::new(core_config.account_life_cycle.clone()))
        .app_data(web::Data::new(core_config.service_notifications.clone()))
        .app_data(web::Data::new(core_config.login_tracking.clone()))
        .app_data(web::Data::from(boot.location_resolver.clone()))
        .app_data(boot.service_templates.clone())
        .app_data(web::Data::new(auth_config.to_owned()))
        .app_data(web::Data::new(auth_config.totp.to_owned()))
        .app_data(boot.staff_bootstrap_claimed.clone())
        .app_data(boot.license_verification.clone())
        .app_data(boot.profile_cache_eviction.clone())
        .app_data(web::Data::new(boot.rate_limit.gate.clone()))
        .app_data(web::Data::new(boot.rate_limit.mcp_proof.clone()))
        //
        // Inject modules
        //
        .app_data(web::Data::from(modules.sql_module.clone()))
        .app_data(web::Data::from(modules.notifier_module.clone()))
        .app_data(web::Data::from(modules.kv_module.clone()))
        .app_data(web::Data::from(modules.mem_module.clone()));

    // `SharedAppModule` carries the Redis client and is only meaningful
    // in full mode; nothing resolves it from `app_data` anywhere in this
    // crate, but it's registered for parity/future use.
    #[cfg(feature = "full")]
    config.app_data(web::Data::from(modules.shared_module.clone()));
}

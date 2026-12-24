mod affected_profiles;
mod announce_license_verification_policy;
mod announce_staff_bootstrap_status;
mod callback_engines;
mod client_context;
mod dispatchers;
mod dtos;
#[cfg(feature = "federation")]
mod federation;
mod fire_background_dispatchers;
mod identity_provider_keys;
mod initialize_modules;
mod license_verification_policy;
mod login_tracking;
mod mcp;
mod middleware;
mod models;
mod modifiers;
mod openapi;
mod openapi_processor;
mod otel;
#[cfg(feature = "standalone")]
mod override_standalone_secrets;
#[cfg(feature = "federation")]
mod prepare_instance_federation;
mod profile_cache;
mod profile_signing;
mod propagate_declared_roles_at_boot;
mod rate_limit;
mod rest;
mod router;
mod rpc;
mod serve_gateway;
pub(crate) mod settings;
mod tls;
mod webapp;

// ? ----------------------------------------------------------------------------
// ? Backend feature guards
// ?
// ? Exactly one persistence backend must be selected: `full`
// ? (default; full mode = Postgres + Redis + SMTP), `postgres-only` (Postgres
// ? + Postgres-backed KV cache + SMTP, no Redis; multi-pod), or `standalone`
// ? (SQLite + moka + local email). The two non-default modes must be built with
// ? `--no-default-features --features <mode>`.
// ? ----------------------------------------------------------------------------

#[cfg(all(feature = "standalone", feature = "full"))]
compile_error!(
    "features `standalone` and `full` are mutually exclusive; build \
     standalone with `--no-default-features --features standalone`"
);

#[cfg(all(feature = "postgres-only", feature = "full"))]
compile_error!(
    "features `postgres-only` and `full` are mutually exclusive; \
     build postgres-only with `--no-default-features --features postgres-only`"
);

#[cfg(all(feature = "postgres-only", feature = "standalone"))]
compile_error!(
    "features `postgres-only` and `standalone` are mutually exclusive"
);

#[cfg(all(feature = "federation", feature = "standalone"))]
compile_error!(
    "feature `federation` is not available in `standalone`; build it with \
     `full` (default) or `--no-default-features --features \
     postgres-only,federation`"
);

#[cfg(not(any(
    feature = "standalone",
    feature = "full",
    feature = "postgres-only"
)))]
compile_error!(
    "no persistence backend selected; enable `full` (default), or \
     build with `--no-default-features --features postgres-only` (or \
     `--features standalone`)"
);

use crate::openapi_processor::initialize_tools_registry;

use actix_web::web;
use announce_license_verification_policy::announce_license_verification_policy;
use announce_staff_bootstrap_status::announce_staff_bootstrap_status;
use fire_background_dispatchers::fire_background_dispatchers;
#[cfg(feature = "federation")]
use fire_background_dispatchers::fire_federation_dispatcher;
use initialize_modules::initialize_modules;
use license_verification_policy::LicenseVerificationPolicy;
use middleware::StaffBootstrapClaimed;
use models::config_handler::ConfigHandler;
use models::load_service_templates::load_service_templates;
#[cfg(any(feature = "full", feature = "postgres-only"))]
use myc_config::init_vault_config_from_file;
use myc_core::domain::entities::LoginLocationResolving;
use myc_geoip::build_location_resolver;
use otel::initialize_otel;
#[cfg(feature = "standalone")]
use override_standalone_secrets::override_standalone_secrets;
#[cfg(feature = "federation")]
use prepare_instance_federation::prepare_instance_federation;
use profile_cache::{warm_profile_cache_connection, ProfileCacheEviction};
use profile_signing::prepare_profile_signing;
use propagate_declared_roles_at_boot::propagate_declared_roles_at_boot;
use rate_limit::{
    build_rate_limit_store, build_store_when_configured, prepare_rate_limiter,
};
use serve_gateway::{
    serve_gateway, BootPreparedState, GatewayAppState, ServedContent,
};
use shaku::HasComponent;
use std::{path::PathBuf, sync::Arc};
use tracing::{info, Instrument};
use webapp::ServedWebapp;

#[tokio::main]
pub async fn main() -> std::io::Result<()> {
    // ? -----------------------------------------------------------------------
    // ? LOAD THE REDOC CONFIGURATION
    //
    // Built into the binary unless UTOIPA_REDOC_CONFIG_FILE names a file. An
    // unreadable or invalid file refuses the boot here, before any worker
    // starts.
    //
    // ? -----------------------------------------------------------------------

    let redoc_config = openapi::load_redoc_config()?;

    // ? -----------------------------------------------------------------------
    // ? INITIALIZE SERVICES CONFIGURATION
    //
    // All configurations for the core, ports, and adapters layers should exists
    // into the configuration file. Such file are loaded here.
    //
    // ? -----------------------------------------------------------------------
    info!("Initializing services configuration");

    let env_config_path = match std::env::var("SETTINGS_PATH") {
        Ok(path) => path,
        Err(err) => panic!("Error on get env `SETTINGS_PATH`: {err}"),
    };

    let config =
        match ConfigHandler::init_from_file(PathBuf::from(env_config_path)) {
            Ok(res) => res,
            Err(err) => panic!("Error on init config: {err}"),
        };

    // ? -----------------------------------------------------------------------
    // ? STANDALONE SECRET RESOLUTION (SM-R9)
    //
    // See `override_standalone_secrets` for the resolution order.
    // ? -----------------------------------------------------------------------
    #[cfg(feature = "standalone")]
    let config = override_standalone_secrets(config).await;

    let api_config = config.api.clone();

    // ? -----------------------------------------------------------------------
    // ? CONFIGURE LOGGING AND TELEMETRY
    //
    // The logging and telemetry configuration should be initialized before the
    // server starts. The configuration should be set to the server and the
    // server should be started.
    //
    // IMPORTANT: Does not remove the _guard variable from this context, because
    // it is used to keep the telemetry alive.
    //
    // ? -----------------------------------------------------------------------
    info!("Initializing Logging and Telemetry configuration");

    let _guard = initialize_otel(api_config.to_owned().logging)?;

    let span = tracing::Span::current();

    // ? -----------------------------------------------------------------------
    // ? CHECK THE SERVED WEBAPP
    //
    // Only with `[api.webapp]`: the build must be readable and the `webapp`
    // feature compiled in, or the boot stops (WEBAPP-09).
    //
    // ? -----------------------------------------------------------------------
    let served_webapp =
        ServedWebapp::prepare(config.api.webapp.as_ref(), &config.api.services)
            .map_err(|err| {
                tracing::error!("Error preparing the webapp: {err}");

                std::io::Error::new(std::io::ErrorKind::Other, err)
            })?;

    // ? -----------------------------------------------------------------------
    // ? INITIALIZE VAULT CONFIGURATION
    //
    // The vault configuration should be initialized before the server starts.
    // Vault configurations should be used to store sensitive data. Standalone
    // mode has no Vault at all (SM-R9).
    //
    // ? -----------------------------------------------------------------------
    #[cfg(any(feature = "full", feature = "postgres-only"))]
    {
        info!("Initializing Vault configs");

        init_vault_config_from_file(None, Some(config.vault.to_owned()))
            .instrument(span.to_owned())
            .await;
    }

    // ? -----------------------------------------------------------------------
    // ? PREPARE DOWNSTREAM PROFILE SIGNING
    //
    // Derive one Ed25519 key per connection-string HMAC secret once, after
    // Vault and before any worker accepts traffic. A secret that cannot be
    // resolved or a key that fails its self-test aborts the boot.
    //
    // ? -----------------------------------------------------------------------
    let profile_signing =
        prepare_profile_signing(&config.core.account_life_cycle)
            .instrument(span.to_owned())
            .await
            .map_err(|err| {
                tracing::error!("Error preparing profile signing: {err}");

                std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
            })?;

    // ? -----------------------------------------------------------------------
    // ? CONFIGURE INTERNAL DEPENDENCIES
    // ? -----------------------------------------------------------------------
    info!("Initialize internal dependencies");

    let (modules, resource_audit_log_rx) =
        initialize_modules(&config.to_owned())
            .await
            .map_err(|err| {
                tracing::error!("Error initializing modules: {err}");

                std::io::Error::new(std::io::ErrorKind::Other, err)
            })?;

    // ? -----------------------------------------------------------------------
    // ? PREPARE INSTANCE FEDERATION
    //
    // Only with `[core.federation]`: derive the federation keys from the HMAC
    // secrets and mint (or read back) the instance id. Any failure aborts the
    // boot. Runs after the modules because the instance id is persisted.
    //
    // ? -----------------------------------------------------------------------
    #[cfg(feature = "federation")]
    let federation =
        prepare_instance_federation(&config, &modules.sql_module, &span)
            .await?;

    // ? -----------------------------------------------------------------------
    // ? PROPAGATE DECLARED ROLES TO THE SQL DATABASE
    //
    // The roles propagation was defined as part of the solution for issue #127:
    // - https://github.com/LepistaBioinformatics/mycelium/issues/127
    //
    // ? -----------------------------------------------------------------------
    info!("Propagate declared roles to the SQL database");

    propagate_declared_roles_at_boot(&modules, &span).await?;

    // ? -----------------------------------------------------------------------
    // ? PREPARE RATE LIMITING
    //
    // Builds the backend store only when a limit is declared: a gateway with
    // no `rateLimit` opens no connection, pool or sweeper. Runs before any
    // worker accepts traffic.
    //
    // ? -----------------------------------------------------------------------
    info!("Preparing rate limiting");

    let rate_limit_store = build_store_when_configured(
        &config.api.rate_limit,
        &config.api.services,
        || async {
            build_rate_limit_store(
                &config,
                &modules,
                std::time::Duration::from_millis(
                    config.api.rate_limit.resilience.backend_timeout.millis(),
                ),
            )
            .await
            .map_err(|err| {
                tracing::error!("Error building rate limit store: {err}");

                err
            })
        },
    )
    .await
    .map_err(|err| {
        std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
    })?;

    let rate_limit = prepare_rate_limiter(
        &config.api,
        &config.api.services,
        &config.core.account_life_cycle,
        rate_limit_store,
    )
    .await
    .map_err(|err| {
        tracing::error!("Error preparing rate limiting: {err}");

        std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
    })?;

    // ? -----------------------------------------------------------------------
    // ? INITIALIZE THE TOOLS REGISTRY
    //
    // The tools registry should be initialized before the server starts. The
    // registry should be used to store the tools for the tools endpoints.
    //
    // ? -----------------------------------------------------------------------
    info!("Initializing tools registry");

    let tools_registry_schema =
        initialize_tools_registry(modules.mem_module.clone())
            .instrument(span.to_owned())
            .await
            .map_err(|err| {
                tracing::error!("Error initializing tools registry: {err}");

                std::io::Error::new(std::io::ErrorKind::Other, err)
            })?;

    // ? -----------------------------------------------------------------------
    // ? LOAD THE SERVICE NOTIFICATION TEMPLATES
    //
    // Loaded and validated before the server accepts traffic: a malformed
    // template, or a declared one missing for the default locale, fails the
    // boot. Without any service declaring `notifications`, nothing is loaded
    // and no `templatesDir` is required.
    //
    // ? -----------------------------------------------------------------------
    info!("Loading service notification templates");

    let service_templates = web::Data::new(
        load_service_templates(
            &config.api.services,
            &config.core.service_notifications,
        )
        .map_err(|err| {
            tracing::error!("Error loading service templates: {err}");

            std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
        })?,
    );

    // ? -----------------------------------------------------------------------
    // ? FIRE THE BACKGROUND DISPATCHERS
    //
    // Email, webhook, resource audit log and services health; each one
    // dispatches in a separate thread.
    //
    // ? -----------------------------------------------------------------------
    fire_background_dispatchers(
        &config,
        &modules,
        resource_audit_log_rx,
        &span,
    )
    .await;

    // ? -----------------------------------------------------------------------
    // ? FIRE THE FEDERATION DISPATCHER
    //
    // Stored assertions are dropped first (FED-24). Only when
    // `[core.federation]` is present. The handle is kept and awaited on
    // shutdown.
    //
    // ? -----------------------------------------------------------------------
    #[cfg(feature = "federation")]
    let federation_dispatcher = fire_federation_dispatcher(
        federation.prepared.as_ref(),
        federation.peer_client.clone(),
        &modules.sql_module,
    )
    .await;

    // ? -----------------------------------------------------------------------
    // ? STAFF BOOTSTRAP — CHECK CLAIM STATE
    //
    // Checks whether the `STAFF_BOOTSTRAP_KEY` row exists in the generalized
    // `instance_settings` table -- its presence alone means already claimed,
    // no pre-created row needed. Non-fatal: a missing table (operator
    // upgraded without applying the migration yet) must not abort boot --
    // this backs an optional, opt-in feature, unlike Postgres/Redis/SMTP.
    // ? -----------------------------------------------------------------------
    info!("Checking staff bootstrap state");

    announce_staff_bootstrap_status(
        &modules.sql_module,
        &config.core.account_life_cycle,
    )
    .instrument(span.to_owned())
    .await;

    // ? -----------------------------------------------------------------------
    // ? LICENSE VERIFICATION POLICY
    //
    // One policy for the whole process, read from `instance_settings` and
    // cached for 30 s. The first read happens here and warns when pending
    // invitations still grant access (D1). Non-fatal.
    // ? -----------------------------------------------------------------------
    info!("Reading the license verification policy");

    let license_verification = web::Data::new(LicenseVerificationPolicy::new(
        modules.sql_module.resolve(),
    ));

    announce_license_verification_policy(&license_verification)
        .instrument(span.to_owned())
        .await;

    // ? -----------------------------------------------------------------------
    // ? PREPARE THE PROFILE CACHE
    //
    // One eviction handle for the whole process (PCE). The KV connections are
    // opened here, on the main runtime, so that no actix worker owns them.
    // Non-fatal: a KV store that is down only disables the cache.
    // ? -----------------------------------------------------------------------
    info!("Preparing the profile cache");

    let profile_cache_eviction = web::Data::new(ProfileCacheEviction::new(
        modules.kv_module.clone(),
        modules.sql_module.resolve(),
        config.api.cache.profile_ttl.unwrap_or(60),
    ));

    warm_profile_cache_connection(&modules.kv_module)
        .instrument(span.to_owned())
        .await;

    // ? -----------------------------------------------------------------------
    // ? BUILD THE LOGIN LOCATION RESOLVER
    //
    // Opened once at boot: a configured but unreadable GeoIP database fails
    // the boot instead of silently dropping login locations.
    // ? -----------------------------------------------------------------------
    info!("Building the login location resolver");

    let location_resolver: Arc<dyn LoginLocationResolving> =
        build_location_resolver(&config.core.login_tracking).map_err(
            |err| {
                tracing::error!("Error opening the GeoIP database: {err}");

                std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
            },
        )?;

    // ? -----------------------------------------------------------------------
    // ? CONFIGURE THE SERVER
    // ? -----------------------------------------------------------------------
    info!("Startup the server configuration");

    let state = GatewayAppState {
        config,
        modules,
        boot: BootPreparedState {
            profile_signing,
            rate_limit,
            location_resolver,
            service_templates,
            // Shared by every worker: once one sees the staff bootstrap
            // claimed, the sign-in gate stops reading the database
            // everywhere in this process.
            staff_bootstrap_claimed: web::Data::new(
                StaffBootstrapClaimed::default(),
            ),
            license_verification,
            profile_cache_eviction,
        },
        content: ServedContent {
            redoc_config,
            tools_registry_schema,
            served_webapp,
        },
        #[cfg(feature = "federation")]
        federation,
    };

    serve_gateway(
        state,
        #[cfg(feature = "federation")]
        federation_dispatcher,
    )
    .await
}

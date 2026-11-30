mod callback_engines;
mod client_context;
mod dispatchers;
mod dtos;
#[cfg(feature = "federation")]
mod federation;
mod login_tracking;
mod mcp;
mod middleware;
mod models;
mod modifiers;
mod openapi;
mod openapi_processor;
mod otel;
mod profile_signing;
mod rest;
mod revoke_federated_access;
mod router;
mod rpc;
pub(crate) mod settings;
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

use actix_cors::Cors;
use actix_web::{
    dev::Service,
    middleware::{from_fn, NormalizePath, TrailingSlash},
    web, App, HttpServer,
};
use awc::{error::HeaderValue, Client};
use dispatchers::{
    email_dispatcher, resource_audit_log_dispatcher,
    services_health_dispatcher, webhook_dispatcher,
};
#[cfg(feature = "federation")]
use dispatchers::{
    forget_stored_assertions, spawn_federation_dispatcher, AssertionPurge,
    FailedRevocationPurge, FederationDispatcher, FederationRoundPorts,
    LinkConsentPurge, LinkRequestPurge, RequestNoncePurge, RevocationRound,
    TombstonePurge,
};
#[cfg(feature = "federation")]
use federation::{
    build_peer_client, describe_this_instance, prepare_federation,
    RefreshThrottle, SignedPeerPoster, SignedPeerTombstoneSender,
};
use middleware::{log_served_request, StaffBootstrapClaimed};
use models::active_backend_modules::{KVAppModule, SqlAppModule};
use models::config_handler::ConfigHandler;
use models::load_service_templates::load_service_templates;
#[cfg(feature = "full")]
use myc_adapters_shared_lib::models::{
    SharedAppModule, SharedClientImpl, SharedClientImplParameters,
    SharedClientProvider,
};
#[cfg(any(feature = "full", feature = "postgres-only"))]
use myc_config::init_vault_config_from_file;
use myc_config::optional_config::OptionalConfig;
#[cfg(feature = "standalone")]
use myc_config::resolve_or_generate_standalone_secret;
#[cfg(feature = "standalone")]
use myc_config::secret_resolver::SecretResolver;
#[cfg(feature = "federation")]
use myc_core::domain::entities::AssertionStoreWrite;
#[cfg(feature = "federation")]
use myc_core::domain::entities::GuestRoleFetching;
#[cfg(feature = "federation")]
use myc_core::domain::entities::InstanceSettingsRegistration;
use myc_core::{
    domain::{
        dtos::{
            callback::CallbackExecutor,
            resource_audit_log::NewResourceAuditLogEvent,
        },
        entities::{
            GuestRoleRegistration, InstanceSettingsFetching,
            KnownDeviceRegistration, LocalMessageReading, LocalMessageWrite,
            LoginEventRegistration, LoginLocationResolving,
            NotificationDispatchRegistration, RemoteMessageWrite, ServiceRead,
        },
    },
    models::AccountLifeCycle,
    use_cases::{
        gateway::guest_roles::propagate_declared_roles_to_storage_engine,
        super_users::staff::bootstrap::staff_bootstrap_is_pending,
    },
};
#[cfg(any(feature = "full", feature = "postgres-only"))]
use myc_diesel::repositories::{
    DieselDbPoolProvider, DieselDbPoolProviderParameters,
    LocalMessageReadSqlDbRepository, LocalMessageReadSqlDbRepositoryParameters,
    ResourceAuditLogRegistrationSqlDbRepository,
    ResourceAuditLogRegistrationSqlDbRepositoryParameters,
};
#[cfg(feature = "standalone")]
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
use myc_geoip::build_location_resolver;
#[cfg(feature = "standalone")]
use myc_http_tools::models::internal_auth_config::InternalOauthConfig;
use myc_http_tools::settings::DEFAULT_REQUEST_ID_KEY;
use myc_mem_db::repositories::{
    MemDbAppModule, MemDbPoolProvider, MemDbPoolProviderParameters,
};
#[cfg(feature = "standalone")]
use myc_moka_cache::config::{
    MokaCacheProviderImpl, MokaCacheProviderImplParameters,
};
#[cfg(any(feature = "standalone", feature = "postgres-only"))]
use myc_notifier::repositories::{
    select_local_transport, LocalNotifierAppModule,
    LocalTransportMessageSendingRepository,
    LocalTransportMessageSendingRepositoryParameters,
};
#[cfg(feature = "full")]
use myc_notifier::{
    models::ClientProvider,
    repositories::{
        NotifierAppModule, NotifierClientImpl, NotifierClientImplParameters,
    },
};
#[cfg(feature = "postgres-only")]
use myc_postgres_kv::config::{
    spawn_expiry_sweeper, PgKvPoolProviderImpl, PgKvPoolProviderImplParameters,
};
use mycelium_base::utils::errors::MappedErrors;
use oauth2::http::HeaderName;
use openapi::ApiDoc;
use openssl::{
    pkey::PKey,
    ssl::{SslAcceptor, SslMethod},
    x509::X509,
};
use opentelemetry_instrumentation_actix_web::RequestTracing;
use otel::initialize_otel;
use profile_signing::prepare_profile_signing;
use reqwest::header::{
    ACCEPT, ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_METHODS,
    ACCESS_CONTROL_ALLOW_ORIGIN, CONTENT_LENGTH, CONTENT_TYPE,
};
#[cfg(feature = "federation")]
use rest::federation::configure_federation_endpoints;
#[cfg(feature = "federation")]
use rest::index::{
    instance_self_description_endpoints, role_catalog_endpoints,
};
use rest::{
    audit::resource_audit_trail_endpoints as audit_resource_audit_trail_endpoints,
    hosted_login::configure as configure_hosted_login_endpoints,
    index::{
        app_public_config_endpoints, heath_check_endpoints,
        profile_signing_jwks_endpoints, public_error_code_endpoints,
    },
    instance as instance_endpoints,
    manager::{
        account_endpoints as manager_account_endpoints,
        guest_role_endpoints as manager_guest_role_endpoints,
        tenant_endpoints as manager_tenant_endpoints,
    },
    openid::well_known_endpoints,
    role_scoped::configure as configure_standard_endpoints,
    service::tools_endpoints as service_tools_endpoints,
    shared::insert_role_header,
    staff::account_endpoints as staff_account_endpoints,
    staff::user_endpoints as staff_user_endpoints,
    telegram::configure as configure_telegram_endpoints,
};
use router::route_request;
use settings::{ADMIN_API_SCOPE, TOOLS_API_SCOPE};
use shaku::HasComponent;
use std::{path::PathBuf, str::FromStr, sync::Arc, sync::Mutex};
use tracing::{info, trace, Instrument};
use tracing_actix_web::TracingLogger;
use utoipa::OpenApi;
use utoipa_redoc::{FileConfig, Redoc, Servable};
use utoipa_swagger_ui::{oauth, Config, SwaggerUi};
use uuid::Uuid;
use webapp::{configure_webapp, ServedWebapp};

#[tokio::main]
pub async fn main() -> std::io::Result<()> {
    // ? -----------------------------------------------------------------------
    // ? EXPORT THE UTOIPA_REDOC_CONFIG_FILE ENVIRONMENT VARIABLE
    //
    // The UTOIPA_REDOC_CONFIG_FILE environment variable should be exported
    // before the server starts. The variable should contain the path to the
    // redoc configuration file.
    //
    // ? -----------------------------------------------------------------------

    if let Err(err) = std::env::var("UTOIPA_REDOC_CONFIG_FILE") {
        trace!("Error on get env `UTOIPA_REDOC_CONFIG_FILE`: {err}");
        info!("Env variable `UTOIPA_REDOC_CONFIG_FILE` not set. Setting default value");

        unsafe {
            std::env::set_var(
                "UTOIPA_REDOC_CONFIG_FILE",
                "ports/api/src/openapi/redoc.config.json",
            );
        }
    }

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
    // `tokenSecret`/`hmacSecrets`/`jwtSecret` resolve in this order: an
    // operator-supplied `{ env = "..." }` resolver (explicit, same as full
    // mode) first; otherwise the config file's literal is treated as the
    // shipped placeholder (see settings/config.standalone.example.toml) and
    // the real secret is resolved (or generated, on first boot) from the OS
    // keyring / an encrypted local file next to the SQLite database.
    // ? -----------------------------------------------------------------------
    #[cfg(feature = "standalone")]
    let config = {
        let mut config = config;

        let sqlite_path = match config.sqlite.path.async_get_or_error().await {
            Ok(path) => path,
            Err(err) => panic!("Error on get sqlite path: {err}"),
        };

        let secrets_dir = std::path::Path::new(&sqlite_path)
            .parent()
            .map(|parent| parent.join(".secrets"))
            .unwrap_or_else(|| PathBuf::from(".secrets"));

        let token_secret = match resolve_standalone_secret(
            Some(config.core.account_life_cycle.token_secret_resolver()),
            "mycelium-standalone",
            &secrets_dir,
            "token_secret",
        )
        .await
        {
            Ok(secret) => secret,
            Err(err) => panic!("Error resolving token secret: {err}"),
        };

        let hmac_secret = match resolve_standalone_secret(
            config
                .core
                .account_life_cycle
                .primary_hmac_secret_resolver(),
            "mycelium-standalone",
            &secrets_dir,
            "hmac_secret",
        )
        .await
        {
            Ok(secret) => secret,
            Err(err) => panic!("Error resolving hmac secret: {err}"),
        };

        config.core.account_life_cycle = config
            .core
            .account_life_cycle
            .with_token_secret_override(token_secret)
            .with_hmac_secret_override(hmac_secret);

        // Internal (database-backed) JWT auth is opt-in via
        // `[auth.internal.define]` in the config file -- only resolve/
        // override its `jwtSecret` when the operator has actually enabled
        // it; leave it untouched if disabled.
        if let OptionalConfig::Enabled(internal) = &config.auth.internal {
            let jwt_secret = match resolve_standalone_secret(
                Some(&internal.jwt_secret),
                "mycelium-standalone",
                &secrets_dir,
                "jwt_secret",
            )
            .await
            {
                Ok(secret) => secret,
                Err(err) => panic!("Error resolving jwt secret: {err}"),
            };

            config.auth.internal =
                OptionalConfig::Enabled(InternalOauthConfig {
                    jwt_secret: SecretResolver::Value(jwt_secret),
                    jwt_expires_in: internal.jwt_expires_in.clone(),
                });
        }

        config
    };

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

    #[cfg(feature = "full")]
    let (
        sql_module,
        shared_module,
        notifier_module,
        kv_module,
        mem_module,
        resource_audit_log_rx,
    ) = initialize_modules(&config.to_owned())
        .await
        .map_err(|err| {
            tracing::error!("Error initializing modules: {err}");

            std::io::Error::new(std::io::ErrorKind::Other, err)
        })?;

    #[cfg(any(feature = "standalone", feature = "postgres-only"))]
    let (
        sql_module,
        notifier_module,
        kv_module,
        mem_module,
        resource_audit_log_rx,
    ) = initialize_modules(&config.to_owned())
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
    #[cfg(feature = "federation")]
    let peer_client = federation
        .as_ref()
        .map(build_peer_client)
        .transpose()
        .map_err(|err| {
            tracing::error!("Error building the peer client: {err}");

            std::io::Error::new(std::io::ErrorKind::Other, err.to_string())
        })?;

    // ? -----------------------------------------------------------------------
    // ? PROPAGATE DECLARED ROLES TO THE SQL DATABASE
    //
    // The roles propagation was defined as part of the solution for issue #127:
    // - https://github.com/LepistaBioinformatics/mycelium/issues/127
    //
    // ? -----------------------------------------------------------------------
    info!("Propagate declared roles to the SQL database");

    propagate_declared_roles_to_storage_engine(
        Box::new(mem_module.resolve_ref() as &dyn ServiceRead),
        Box::new(sql_module.resolve_ref() as &dyn GuestRoleRegistration),
    )
    .instrument(span.to_owned())
    .await
    .map_err(|err| {
        tracing::error!(
            "Error propagating declared roles to the SQL database: {err}"
        );

        std::io::Error::new(std::io::ErrorKind::Other, err)
    })?;

    // ? -----------------------------------------------------------------------
    // ? INITIALIZE THE TOOLS REGISTRY
    //
    // The tools registry should be initialized before the server starts. The
    // registry should be used to store the tools for the tools endpoints.
    //
    // ? -----------------------------------------------------------------------
    info!("Initializing tools registry");

    let tools_registry_schema = initialize_tools_registry(mem_module.clone())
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
    // ? FIRE THE EMAIL DISPATCHER
    //
    // The email dispatcher should be fired to allow emails to be sent.
    // Dispatching will occur in a separate thread.
    //
    // ? -----------------------------------------------------------------------
    info!("Fire email dispatcher");

    email_dispatcher(
        config.queue.to_owned(),
        HasComponent::<dyn LocalMessageReading>::resolve(&*sql_module),
        HasComponent::<dyn LocalMessageWrite>::resolve(&*sql_module),
        HasComponent::<dyn RemoteMessageWrite>::resolve(&*notifier_module),
        HasComponent::<dyn NotificationDispatchRegistration>::resolve(
            &*sql_module,
        ),
        config.core.service_notifications.retention_days,
        HasComponent::<dyn LoginEventRegistration>::resolve(&*sql_module),
        HasComponent::<dyn KnownDeviceRegistration>::resolve(&*sql_module),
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

    services_health_dispatcher(config.api.clone(), mem_module.clone())
        .instrument(span.to_owned())
        .await;

    // ? -----------------------------------------------------------------------
    // ? DROP STORED ASSERTIONS BEFORE SERVING
    //
    // This instance cannot know which tombstones it missed while it was down:
    // every federated grant is asked again before it is served (FED-24).
    //
    // ? -----------------------------------------------------------------------
    #[cfg(feature = "federation")]
    if federation.is_some() {
        forget_stored_assertions(
            sql_module.resolve_ref() as &dyn AssertionStoreWrite
        )
        .await;
    }

    // ? -----------------------------------------------------------------------
    // ? FIRE THE FEDERATION DISPATCHER
    //
    // Periodic peer health rounds (re-handshake, key refresh, circuit breaker,
    // nonce purge). Only when `[core.federation]` is present. The handle is
    // kept and awaited on shutdown.
    //
    // ? -----------------------------------------------------------------------
    #[cfg(feature = "federation")]
    let federation_dispatcher = federation
        .as_ref()
        .zip(peer_client.clone())
        .map(|(prepared, peer_client)| {
            info!("Fire federation dispatcher");

            let sender = Arc::new(SignedPeerTombstoneSender {
                poster: SignedPeerPoster {
                    prepared: prepared.clone(),
                    peer_client: peer_client.clone(),
                },
            });

            spawn_federation_dispatcher(
                FederationRoundPorts {
                    peer_read: sql_module.resolve(),
                    peer_write: sql_module.resolve(),
                    purges: vec![
                        Arc::new(RequestNoncePurge(sql_module.resolve())),
                        Arc::new(LinkRequestPurge(sql_module.resolve())),
                        Arc::new(LinkConsentPurge(sql_module.resolve())),
                        Arc::new(AssertionPurge(sql_module.resolve())),
                        Arc::new(TombstonePurge(sql_module.resolve())),
                        Arc::new(FailedRevocationPurge(sql_module.resolve())),
                    ],
                    settings: sql_module.resolve(),
                    peer_client,
                },
                RevocationRound {
                    outbox: sql_module.resolve(),
                    peers: sql_module.resolve(),
                    sender,
                    settings: sql_module.resolve(),
                },
                describe_this_instance(prepared, false).assertion_kinds,
                prepared.config.max_failures_before_open,
            )
        });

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
        &sql_module,
        &config.core.account_life_cycle,
    )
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

    // Shared by every worker: once one sees the staff bootstrap claimed, the
    // sign-in gate stops reading the database everywhere in this process.
    let staff_bootstrap_claimed =
        web::Data::new(StaffBootstrapClaimed::default());

    // One throttle of background federated refreshes for every worker
    #[cfg(feature = "federation")]
    let refresh_throttle = web::Data::new(RefreshThrottle::default());

    let server = HttpServer::new(move || {
        //
        // Here we should clone the config to avoid borrowing issues
        //
        let allowed_origins = config.api.allowed_origins.clone();
        let forward_api_config = config.api.clone();
        let auth_config = config.auth.clone();
        let token_config = config.core.account_life_cycle.clone();
        let service_notifications_config =
            config.core.service_notifications.clone();
        let login_tracking_config = config.core.login_tracking.clone();

        //
        // Configure the CORS policy
        //
        let cors = Cors::default()
            .allowed_origin_fn(move |origin, _| {
                allowed_origins
                    .contains(&origin.to_str().unwrap_or("").to_string())
            })
            .expose_headers(vec![
                ACCESS_CONTROL_ALLOW_CREDENTIALS,
                ACCESS_CONTROL_ALLOW_METHODS,
                ACCESS_CONTROL_ALLOW_ORIGIN,
                CONTENT_LENGTH,
                CONTENT_TYPE,
                ACCEPT,
                HeaderName::from_str(DEFAULT_REQUEST_ID_KEY).unwrap(),
            ])
            .allow_any_header()
            .allow_any_method()
            .max_age(3600);

        trace!("Configured Cors: {:?}", cors);

        // ? -------------------------------------------------------------------
        // ? OpenRPC discovery (server URLs from config / env)
        // ? -------------------------------------------------------------------
        let openrpc_spec_config =
            rpc::openrpc::OpenRpcSpecConfig::from_api_config(&config.api);

        // ? -------------------------------------------------------------------
        // ? Create the basis for the application
        // ? -------------------------------------------------------------------
        let base_app = App::new()
            //
            // Configure CORS policies
            //
            .wrap(cors)
            //
            // Normalize path
            //
            .wrap(NormalizePath::new(TrailingSlash::MergeOnly))
            //
            // Configure tracing and logging
            //
            // One `info` line per served request with the requester identity.
            // Registered before the tracing middlewares so it runs inside the
            // request span (actix runs the last registered wrap first).
            //
            .wrap(from_fn(log_served_request))
            .wrap(RequestTracing::default())
            .wrap(TracingLogger::default())
            //
            // Inject configuration
            //
            .app_data(web::Data::new(openrpc_spec_config))
            .app_data(web::Data::new(tools_registry_schema.clone()))
            .app_data(web::Data::new(token_config).clone())
            .app_data(web::Data::new(service_notifications_config))
            .app_data(web::Data::new(login_tracking_config))
            .app_data(web::Data::from(location_resolver.clone()))
            .app_data(service_templates.clone())
            .app_data(web::Data::new(auth_config.to_owned()).clone())
            .app_data(web::Data::new(auth_config.totp.to_owned()))
            .app_data(staff_bootstrap_claimed.clone())
            //
            // Inject modules
            //
            .app_data(web::Data::from(sql_module.clone()))
            .app_data(web::Data::from(notifier_module.clone()))
            .app_data(web::Data::from(kv_module.clone()))
            .app_data(web::Data::from(mem_module.clone()));

        // `SharedAppModule` carries the Redis client and is only meaningful
        // in full mode; nothing resolves it from `app_data` anywhere in this
        // crate, but it's registered for parity/future use.
        #[cfg(feature = "full")]
        let base_app =
            base_app.app_data(web::Data::from(shared_module.clone()));

        // Instance self-description (FED-03), public like `/app-config`.
        // `None` when `[core.federation]` is absent; the endpoint then and
        // while the runtime switch is off answers 404.
        #[cfg(feature = "federation")]
        let base_app = {
            let instance_settings: Arc<dyn InstanceSettingsFetching> =
                sql_module.resolve();
            let guest_roles: Arc<dyn GuestRoleFetching> = sql_module.resolve();

            let base_app = base_app
                .app_data(web::Data::new(federation.clone()))
                .app_data(refresh_throttle.clone())
                .app_data(web::Data::from(instance_settings))
                .app_data(web::Data::from(guest_roles))
                .configure(instance_self_description_endpoints::configure)
                .configure(role_catalog_endpoints::configure);

            // Peer-authenticated endpoints (`/federation/*`), only when
            // `[core.federation]` is present.
            match federation.as_ref().zip(peer_client.clone()) {
                Some((prepared, peer_client)) => {
                    configure_federation_endpoints(
                        base_app,
                        &sql_module,
                        prepared,
                        peer_client,
                    )
                }
                None => base_app,
            }
        };

        let base_app = base_app
            //
            // Index endpoints
            //
            // Index endpoints allow to check the status of the service
            //
            .service(
                web::scope("/health")
                    .configure(heath_check_endpoints::configure),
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
            .app_data(web::Data::new(profile_signing.published_keys.clone()))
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
            .service(Redoc::with_url_and_config(
                "/doc/redoc",
                ApiDoc::openapi(),
                FileConfig,
            ))
            .service(
                SwaggerUi::new("/doc/swagger/{_:.*}")
                    .url("/doc/openapi.json", ApiDoc::openapi())
                    .oauth(
                        oauth::Config::new()
                            .client_id("client-id")
                            .scopes(vec![String::from("openid")])
                            .use_pkce_with_authorization_code_grant(true),
                    )
                    .config(
                        Config::default()
                            .filter(true)
                            .show_extensions(true)
                            .persist_authorization(true)
                            .show_common_extensions(true)
                            .request_snippets_enabled(true),
                    ),
            );

        // ? -------------------------------------------------------------------
        // ? CREATE THE ADMIN SCOPE
        //
        // Here you can find endpoints for the mycelium management (admin
        // scope). There include super users endpoints endpoints and role scoped
        // endpoints.
        //
        // ? -------------------------------------------------------------------
        let admin_scope = web::scope(ADMIN_API_SCOPE)
            //
            // Super Users
            //
            // Super user endpoints allow to perform manage the staff and
            // manager users actions, including determine new staffs and
            // managers.
            //
            .service(
                web::scope(rest::shared::UrlScope::Staffs.str())
                    //
                    // Inject a header to be collected by the
                    // MyceliumProfileData extractor.
                    //
                    // An empty role header was injected to allow only the
                    // super users with Staff status to access the staff
                    // endpoints.
                    //
                    .wrap_fn(|req, srv| {
                        let req = insert_role_header(req, vec![]);

                        srv.call(req)
                    })
                    //
                    // Configure endpoints
                    //
                    .configure(staff_account_endpoints::configure)
                    .configure(staff_user_endpoints::configure),
            )
            //
            // Manager Users
            //
            .service(
                web::scope(rest::shared::UrlScope::Managers.str())
                    //
                    // Inject a header to be collected by the
                    // MyceliumProfileData extractor.
                    //
                    // An empty role header was injected to allow only the
                    // super users with Managers status to access the
                    // managers endpoints.
                    //
                    .wrap_fn(|req, srv| {
                        let req = insert_role_header(req, vec![]);

                        srv.call(req)
                    })
                    //
                    // Configure endpoints
                    //
                    .configure(manager_tenant_endpoints::configure)
                    .configure(manager_guest_role_endpoints::configure)
                    .configure(manager_account_endpoints::configure),
            )
            //
            // Instance (public, unauthenticated staff bootstrap flow --
            // feature staff-bootstrap. No `wrap_fn`/role header: these
            // routes must work before any Staff account exists.)
            //
            .service(
                web::scope("instance").configure(instance_endpoints::configure),
            )
            //
            // Hosted email login (public -- the gateway pages collect the
            // email and code, then hand the client an authorization code).
            //
            .service(
                web::scope("hosted-login")
                    .configure(configure_hosted_login_endpoints),
            )
            //
            // JSON-RPC (single + batch at _adm/rpc)
            //
            .service(
                web::scope("rpc")
                    .wrap_fn(|req, srv| {
                        let req = insert_role_header(req, vec![]);

                        srv.call(req)
                    })
                    .configure(rpc::configure),
            )
            //
            // Resource audit trail (shared, not role scoped -- staff,
            // tenant owners/managers, and personal-account owners all call
            // this same route; permission branching happens inside
            // `fetch_resource_audit_trail`. No `wrap_fn`/role header, same
            // as `tenant-owner` and `rpc` above.)
            //
            .service(
                web::scope("audit")
                    .configure(audit_resource_audit_trail_endpoints::configure),
            )
            //
            // Downstream service notifications. Authenticated only by a
            // notification connection string inside the handler: no
            // `wrap_fn`/role header and no JWT extractor.
            //
            .service(
                web::scope("notifications")
                    .configure(rest::notifications::configure),
            )
            //
            // Role Scoped Endpoints
            //
            .configure(configure_standard_endpoints);

        // ? -------------------------------------------------------------------
        // ? CONFIGURE INTERNAL AUTHENTICATION
        // ? -------------------------------------------------------------------
        let final_app = match auth_config.internal {
            OptionalConfig::Enabled(config) => {
                //
                // Configure OAuth2 Scope
                //
                info!("Configuring Mycelium Internal authentication");
                base_app.app_data(web::Data::new(config.clone()))
            }
            _ => base_app,
        };

        // ? -------------------------------------------------------------------
        // ? CREATE THE GATEWAY SCOPE
        // ? -------------------------------------------------------------------
        final_app
            //
            // Configure admin routes
            //
            .service(admin_scope)
            //
            // Configure MCP server
            //
            // MCP (Model Context Protocol) exposes downstream service
            // APIs as AI-agent-invocable tools via JSON-RPC 2.0.
            // tools/call uses HTTP loopback through the gateway router
            // so auth, RBAC, and secret injection are fully reused.
            //
            .service(web::scope("/mcp").configure(mcp::endpoints::configure))
            //
            // Telegram auth endpoints (public — no Mycelium profile required)
            //
            .service(
                web::scope("/auth/telegram")
                    .configure(configure_telegram_endpoints),
            )
            //
            // Configure gateway routes
            //
            .app_data(web::Data::new(Client::new()))
            .app_data(web::Data::new(forward_api_config.to_owned()).clone())
            .app_data(web::Data::new(profile_signing.state.clone()))
            .wrap_fn(|mut req, srv| {
                req.headers_mut().insert(
                    HeaderName::from_str(DEFAULT_REQUEST_ID_KEY).unwrap(),
                    HeaderValue::from_str(Uuid::new_v4().to_string().as_str())
                        .unwrap(),
                );

                srv.call(req)
            })
            //
            // The webapp build under /_app, when served
            //
            .configure(|config| configure_webapp(config, served_webapp.clone()))
            .default_service(web::to(route_request))
    });

    // ? -----------------------------------------------------------------------
    // ? FIRE THE SERVER
    // ? -----------------------------------------------------------------------

    let address = (
        api_config.to_owned().service_ip,
        api_config.to_owned().service_port,
    );

    info!("Listening on Address and Port: {:?}: ", address);

    // ? -----------------------------------------------------------------------
    // ? WITH TLS IF CONFIGURED
    // ? -----------------------------------------------------------------------
    if let OptionalConfig::Enabled(tls_config) = api_config.to_owned().tls {
        let api_config = api_config.clone();

        info!("Load TLS cert and key");

        // To create a self-signed temporary cert for testing:
        //
        // openssl req
        //     -x509 \
        //     -newkey rsa:4096 \
        //     -nodes \
        //     -keyout key.pem \
        //     -out cert.pem \
        //     -days 365 \
        //     -subj '/CN=localhost'
        //
        let mut builder =
            SslAcceptor::mozilla_intermediate(SslMethod::tls()).unwrap();

        //
        // Read the certificate content
        //
        let cert_pem = match tls_config.tls_cert.async_get_or_error().await {
            Ok(path) => path,
            Err(err) => panic!("Error on get TLS cert path: {err}"),
        };

        let cert = X509::from_pem(cert_pem.as_bytes())?;

        //
        // Read the certificate key
        //
        let key_pem = match tls_config.tls_key.async_get_or_error().await {
            Ok(path) => path,
            Err(err) => panic!("Error on get TLS key path: {err}"),
        };

        let key = PKey::private_key_from_pem(key_pem.as_bytes())?;

        //
        // Set the certificate and key
        //
        builder.set_certificate(&cert).unwrap();
        builder.set_private_key(&key).unwrap();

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

#[cfg(feature = "federation")]
async fn stop_federation_dispatcher(dispatcher: Option<FederationDispatcher>) {
    let Some(dispatcher) = dispatcher else {
        return;
    };

    info!("Stopping federation dispatcher");
    dispatcher.shutdown().await;
}

/// Resolve one standalone secret (SM-R9), honoring an operator-supplied
/// `Env` resolver as the explicit override -- same precedence full mode
/// gives `SecretResolver::Env`/`Value` -- before falling back to the
/// keyring/file/generate flow. A bare `Value(...)` resolver (the shipped
/// example config's placeholder) is treated as "not configured", not as an
/// explicit secret.
#[cfg(feature = "standalone")]
async fn resolve_standalone_secret(
    existing: Option<&SecretResolver<String>>,
    keyring_service: &str,
    secrets_dir: &std::path::Path,
    name: &str,
) -> Result<String, MappedErrors> {
    if let Some(resolver @ SecretResolver::Env(_)) = existing {
        return resolver.async_get_or_error().await;
    }

    resolve_or_generate_standalone_secret(keyring_service, secrets_dir, name)
}

/// Checks whether the staff bootstrap is still pending and, if the feature
/// is enabled (`staff_bootstrap_secret` configured), logs a reminder with
/// the claim URL -- never the secret itself, since the operator already
/// holds it from their own config.
///
/// Non-fatal by design: any failure (e.g. the migration hasn't been applied
/// yet -- see feature staff-bootstrap design.md SB-R12) is logged and
/// swallowed. This backs an optional, opt-in feature and must never abort
/// boot the way missing Postgres/Redis/SMTP does.
async fn announce_staff_bootstrap_status(
    sql_module: &SqlAppModule,
    account_life_cycle: &AccountLifeCycle,
) {
    let is_pending = match staff_bootstrap_is_pending(Box::new(
        sql_module.resolve_ref() as &dyn InstanceSettingsFetching,
    ))
    .await
    {
        Ok(is_pending) => is_pending,
        Err(err) => {
            tracing::error!(
                %err,
                "staff bootstrap unavailable this boot (instance_settings \
                 table missing or unreachable) -- gateway continues without it"
            );
            return;
        }
    };

    if !is_pending {
        return;
    }

    let Some(secret_resolver) =
        account_life_cycle.staff_bootstrap_secret.as_ref()
    else {
        return;
    };

    if secret_resolver.async_get_or_error().await.is_err() {
        tracing::error!(
            "staff_bootstrap_secret is configured but failed to resolve"
        );
        return;
    }

    let claim_url = match account_life_cycle.domain_url.clone() {
        Some(resolver) => resolver.async_get_or_error().await.ok().map(|url| {
            format!(
                "{}/{}/instance/bootstrap",
                url.trim_end_matches('/'),
                ADMIN_API_SCOPE,
            )
        }),
        None => None,
    };

    match claim_url {
        Some(url) => info!(
            claim_url = %url,
            "staff bootstrap pending -- visit this URL with your configured \
             bootstrap secret to claim the initial staff account"
        ),
        None => info!(
            "staff bootstrap pending -- configure `domainUrl` to see the \
             full claim URL logged here"
        ),
    }
}

/// Build the backend-agnostic in-memory service/callback registry module.
///
/// Identical in both `full` and `standalone` builds -- the
/// service catalog and callback engines have nothing to do with the
/// persistence/cache/notifier backend selection.
async fn build_mem_db_module(config: &ConfigHandler) -> Arc<MemDbAppModule> {
    for service in config.api.services.clone() {
        trace!("Service: {:?}", service);
    }

    // ? -----------------------------------------------------------------------
    // ? CREATE CALLBACK ENGINES FROM CONFIGURED CALLBACKS
    //
    // Convert callbacks configuration into executable engines that can be
    // injected and executed later.
    //
    // ? -----------------------------------------------------------------------
    let callbacks = config.api.to_owned().callbacks.clone().unwrap_or_default();

    let mut engines: Vec<Arc<dyn CallbackExecutor>> = Vec::new();

    for callback in &callbacks {
        match callback_engines::create_engine_from_callback(callback) {
            Ok(engine) => {
                tracing::debug!(
                    "Created engine for callback '{}' (type: {:?})",
                    callback.name,
                    callback.callback_type
                );

                engines.push(engine);
            }
            Err(e) => {
                tracing::warn!(
                    "Failed to create engine for callback '{}': {e}",
                    callback.name,
                );
            }
        }
    }

    Arc::new(
        MemDbAppModule::builder()
            .with_component_parameters::<MemDbPoolProvider>(
                MemDbPoolProviderParameters {
                    services_db: Arc::new(Mutex::new(
                        config.api.services.clone(),
                    )),
                    callbacks_db: Arc::new(Mutex::new(callbacks)),
                    engines: Arc::new(Mutex::new(engines)),
                    mode: Arc::new(Mutex::new(
                        config.api.to_owned().callback_execution_mode.clone(),
                    )),
                },
            )
            .build(),
    )
}

/// Initialize the modules for the application (full mode: PostgreSQL +
/// Redis + SMTP).
///
/// This function initializes the modules for the application based on the
/// configuration provided. The modules are
/// - SQL module
/// - Shared module
/// - Notifier module
/// - KV module
/// - MemDb module
///
/// The function returns a tuple of the initialized modules.
///
#[cfg(feature = "full")]
async fn initialize_modules(
    config: &ConfigHandler,
) -> Result<
    (
        Arc<SqlAppModule>,
        Arc<SharedAppModule>,
        Arc<NotifierAppModule>,
        Arc<KVAppModule>,
        Arc<MemDbAppModule>,
        tokio::sync::mpsc::Receiver<NewResourceAuditLogEvent>,
    ),
    MappedErrors,
> {
    let (resource_audit_log_tx, resource_audit_log_rx) =
        tokio::sync::mpsc::channel::<NewResourceAuditLogEvent>(2048);

    let visibility_timeout_secs = match config
        .queue
        .visibility_timeout_secs
        .async_get_or_error()
        .await
    {
        Ok(secs) => secs,
        Err(err) => panic!("Error on get visibility timeout: {err}"),
    };

    let sql_module = Arc::new(
        SqlAppModule::builder()
            .with_component_parameters::<DieselDbPoolProvider>(
                DieselDbPoolProviderParameters {
                    pool: DieselDbPoolProvider::new(
                        &match config
                            .diesel
                            .database_url
                            .async_get_or_error()
                            .await
                        {
                            Ok(url) => url,
                            Err(err) => {
                                panic!("Error on get database url: {err}")
                            }
                        }
                        .as_str(),
                    ),
                },
            )
            .with_component_parameters::<LocalMessageReadSqlDbRepository>(
                LocalMessageReadSqlDbRepositoryParameters {
                    visibility_timeout_secs,
                },
            )
            .with_component_parameters::<ResourceAuditLogRegistrationSqlDbRepository>(
                ResourceAuditLogRegistrationSqlDbRepositoryParameters {
                    sender: resource_audit_log_tx,
                },
            )
            .build(),
    );

    let shared_provider =
        match SharedClientImpl::new(config.redis.to_owned()).await {
            Ok(provider) => provider,
            Err(err) => panic!("Error on initialize shared provider: {err}"),
        };

    let shared_module = Arc::new(
        SharedAppModule::builder()
            .with_component_parameters::<SharedClientImpl>(
                SharedClientImplParameters {
                    redis_client: shared_provider.get_redis_client(),
                    redis_config: shared_provider.get_redis_config(),
                },
            )
            .build(),
    );

    let notifier_provider = match NotifierClientImpl::new(
        config.queue.to_owned(),
        config.redis.to_owned(),
        config.smtp.to_owned(),
    )
    .await
    {
        Ok(provider) => provider,
        Err(err) => panic!("Error on initialize notifier provider: {err}"),
    };

    let notifier_module = Arc::new(
        NotifierAppModule::builder()
            .with_component_parameters::<SharedClientImpl>(
                SharedClientImplParameters {
                    redis_client: shared_provider.get_redis_client(),
                    redis_config: shared_provider.get_redis_config(),
                },
            )
            .with_component_parameters::<NotifierClientImpl>(
                NotifierClientImplParameters {
                    smtp_client: notifier_provider.get_smtp_client(),
                    queue_config: notifier_provider.get_queue_config(),
                },
            )
            .build(),
    );

    let kv_module = Arc::new(
        KVAppModule::builder()
            .with_component_parameters::<SharedClientImpl>(
                SharedClientImplParameters {
                    redis_client: shared_provider.get_redis_client(),
                    redis_config: shared_provider.get_redis_config(),
                },
            )
            .build(),
    );

    let mem_module = build_mem_db_module(config).await;

    Ok((
        sql_module,
        shared_module,
        notifier_module,
        kv_module,
        mem_module,
        resource_audit_log_rx,
    ))
}

/// Initialize the modules for the application (standalone mode: SQLite +
/// in-process moka cache + stub/file email, no external services).
///
/// Mirrors the full-mode function's role but with no `SharedAppModule` --
/// nothing else in `ports/api` resolves it, since it exists only to carry a
/// Redis client, and standalone has no Redis.
#[cfg(feature = "standalone")]
async fn initialize_modules(
    config: &ConfigHandler,
) -> Result<
    (
        Arc<SqlAppModule>,
        Arc<LocalNotifierAppModule>,
        Arc<KVAppModule>,
        Arc<MemDbAppModule>,
        tokio::sync::mpsc::Receiver<NewResourceAuditLogEvent>,
    ),
    MappedErrors,
> {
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
        sql_module,
        notifier_module,
        kv_module,
        mem_module,
        resource_audit_log_rx,
    ))
}

/// Initialize the modules for the application (postgres-only mode: PostgreSQL
/// persistence + Postgres-backed KV cache + real SMTP, no Redis; multi-pod).
///
/// Mirrors full mode's persistence and SMTP delivery but swaps the Redis KV
/// cache for the `kv_artifact` Postgres table (reusing the SAME connection
/// pool) and drops `SharedAppModule` entirely -- nothing resolves it without
/// Redis. The email queue is the shared `message_queue` table, claimed
/// multi-pod-safe by the diesel `LocalMessageReading` (SELECT ... FOR UPDATE
/// SKIP LOCKED). Returns the same 5-tuple shape as standalone.
#[cfg(feature = "postgres-only")]
async fn initialize_modules(
    config: &ConfigHandler,
) -> Result<
    (
        Arc<SqlAppModule>,
        Arc<LocalNotifierAppModule>,
        Arc<KVAppModule>,
        Arc<MemDbAppModule>,
        tokio::sync::mpsc::Receiver<NewResourceAuditLogEvent>,
    ),
    MappedErrors,
> {
    let (resource_audit_log_tx, resource_audit_log_rx) =
        tokio::sync::mpsc::channel::<NewResourceAuditLogEvent>(2048);

    // ? Build the Postgres pool once and share it between the SQL module and
    // ? the Postgres KV cache adapter -- a single pool, no second set of
    // ? connections.
    let database_url =
        match config.diesel.database_url.async_get_or_error().await {
            Ok(url) => url,
            Err(err) => panic!("Error on get database url: {err}"),
        };

    let pool = DieselDbPoolProvider::new(database_url.as_str());

    let visibility_timeout_secs = match config
        .queue
        .visibility_timeout_secs
        .async_get_or_error()
        .await
    {
        Ok(secs) => secs,
        Err(err) => panic!("Error on get visibility timeout: {err}"),
    };

    let sql_module = Arc::new(
        SqlAppModule::builder()
            .with_component_parameters::<DieselDbPoolProvider>(
                DieselDbPoolProviderParameters { pool: pool.clone() },
            )
            .with_component_parameters::<LocalMessageReadSqlDbRepository>(
                LocalMessageReadSqlDbRepositoryParameters {
                    visibility_timeout_secs,
                },
            )
            .with_component_parameters::<ResourceAuditLogRegistrationSqlDbRepository>(
                ResourceAuditLogRegistrationSqlDbRepositoryParameters {
                    sender: resource_audit_log_tx,
                },
            )
            .build(),
    );

    // ? Postgres-backed KV cache, seeded with the shared pool. A background
    // ? sweeper reclaims expired rows; lazy expiry on read remains the
    // ? correctness source of truth.
    let kv_module = Arc::new(
        KVAppModule::builder()
            .with_component_parameters::<PgKvPoolProviderImpl>(
                PgKvPoolProviderImplParameters { pool: pool.clone() },
            )
            .build(),
    );

    spawn_expiry_sweeper(pool.clone(), 60);

    // ? Real SMTP is required in postgres-only mode (it is full-minus-Redis,
    // ? not standalone). Reuse the local-transport module with SMTP always
    // ? selected; no Redis client is constructed.
    let smtp_transport = match config.smtp.to_owned().build_transport().await {
        Ok(transport) => Some(transport),
        Err(err) => panic!("Error building SMTP transport: {err}"),
    };

    let notifier_module = Arc::new(
        LocalNotifierAppModule::builder()
            .with_component_parameters::<LocalTransportMessageSendingRepository>(
                LocalTransportMessageSendingRepositoryParameters {
                    transport: select_local_transport(smtp_transport, None),
                },
            )
            .build(),
    );

    let mem_module = build_mem_db_module(config).await;

    Ok((
        sql_module,
        notifier_module,
        kv_module,
        mem_module,
        resource_audit_log_rx,
    ))
}

//! Fixtures of the `jsonRpc` HTTP tests: an identity that needs no database
//! (a signed token and a profile already cached) and a downstream that keeps
//! what it received.

// Not every build mode runs every test that uses these.
#![allow(dead_code)]

use super::http_test_support::{route, service};
use crate::{
    models::active_backend_modules::KVAppModule,
    profile_cache::{encode_cached_profile, ProfileCacheEviction},
};

use actix_web::{
    http::header::HeaderMap, web, App, HttpRequest, HttpResponse, HttpServer,
};
use async_trait::async_trait;
use myc_core::domain::{
    dtos::{
        http::HttpMethod, route::Route, security_group::SecurityGroup,
        service::Service,
    },
    entities::{KVArtifactRead, KVArtifactWrite, ProfileSubjectsFetching},
};
use myc_http_tools::Profile;
use mycelium_base::{
    entities::{CreateResponseKind, FetchResponseKind},
    utils::errors::MappedErrors,
};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

pub(super) const EMAIL: &str = "user@example.com";

// ? ---------------------------------------------------------------------------
// ? Identity
// ? ---------------------------------------------------------------------------

/// Answers every profile lookup with the same cached entry, or a miss.
#[derive(Clone)]
struct CachedProfileKv(Option<String>);

#[async_trait]
impl KVArtifactRead for CachedProfileKv {
    async fn get_encoded_artifact(
        &self,
        key: String,
    ) -> Result<FetchResponseKind<String, String>, MappedErrors> {
        Ok(FetchResponseKind::NotFound(Some(key)))
    }

    async fn get_encoded_artifact_with_generation(
        &self,
        _: String,
        _: String,
    ) -> Result<(Option<String>, u64), MappedErrors> {
        Ok((self.0.clone(), 0))
    }
}

#[async_trait]
impl KVArtifactWrite for CachedProfileKv {
    async fn set_encoded_artifact(
        &self,
        key: String,
        _: String,
        _: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors> {
        Ok(CreateResponseKind::Created(key))
    }

    async fn set_encoded_artifact_with_generation(
        &self,
        key: String,
        _: String,
        _: u64,
        _: String,
        _: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors> {
        Ok(CreateResponseKind::Created(key))
    }

    async fn bump_generations(
        &self,
        _: Vec<String>,
        _: u64,
    ) -> Result<(), MappedErrors> {
        Ok(())
    }
}

/// Nothing is evicted in these tests.
struct NoSubjects;

#[async_trait]
impl ProfileSubjectsFetching for NoSubjects {
    async fn emails_of_account(
        &self,
        _: Uuid,
    ) -> Result<Vec<String>, MappedErrors> {
        unreachable!()
    }

    async fn emails_of_guest_role(
        &self,
        _: Uuid,
    ) -> Result<Vec<String>, MappedErrors> {
        unreachable!()
    }

    async fn emails_of_tenant_owners(
        &self,
        _: Uuid,
    ) -> Result<Vec<String>, MappedErrors> {
        unreachable!()
    }

    async fn email_of_user(
        &self,
        _: Uuid,
    ) -> Result<Option<String>, MappedErrors> {
        unreachable!()
    }

    async fn email_of_guest_user(
        &self,
        _: Uuid,
    ) -> Result<Option<String>, MappedErrors> {
        unreachable!()
    }

    async fn emails_sharing_account_with(
        &self,
        _: &[String],
    ) -> Result<Vec<String>, MappedErrors> {
        unreachable!()
    }
}

/// The profile the gateway finds for whoever signs in; `None` is a user
/// without an account.
pub(super) async fn profile_cache(
    profile: Option<&Profile>,
) -> ProfileCacheEviction {
    let entry = profile.map(|p| encode_cached_profile(0, p).unwrap());
    let kv = CachedProfileKv(entry);
    let module = with_unused_client(KVAppModule::builder())
        .await
        .with_component_override::<dyn KVArtifactRead>(Box::new(kv.clone()))
        .with_component_override::<dyn KVArtifactWrite>(Box::new(kv))
        .build();

    ProfileCacheEviction::new(Arc::new(module), Arc::new(NoSubjects), 60)
}

/// The store's own client is replaced by one that never connects.
#[cfg(feature = "full")]
async fn with_unused_client(
    builder: shaku::ModuleBuilder<KVAppModule>,
) -> shaku::ModuleBuilder<KVAppModule> {
    use myc_adapters_shared_lib::models::{
        SharedClientImpl, SharedClientImplParameters, SharedClientProvider,
    };

    let config = serde_json::from_value(serde_json::json!({
        "protocol": "redis",
        "hostname": "127.0.0.1",
        "password": "unused",
    }))
    .unwrap();
    let client = SharedClientImpl::new(config).await.unwrap();

    builder.with_component_parameters::<SharedClientImpl>(
        SharedClientImplParameters {
            redis_client: client.get_redis_client(),
            redis_config: client.get_redis_config(),
        },
    )
}

#[cfg(feature = "postgres-only")]
async fn with_unused_client(
    builder: shaku::ModuleBuilder<KVAppModule>,
) -> shaku::ModuleBuilder<KVAppModule> {
    use myc_postgres_kv::config::{DbPool, PgKvPoolProvider};

    struct UnusedPool;

    impl PgKvPoolProvider for UnusedPool {
        fn get_pool(&self) -> DbPool {
            unreachable!("the KV store is overridden")
        }
    }

    builder
        .with_component_override::<dyn PgKvPoolProvider>(Box::new(UnusedPool))
}

#[cfg(feature = "standalone")]
async fn with_unused_client(
    builder: shaku::ModuleBuilder<KVAppModule>,
) -> shaku::ModuleBuilder<KVAppModule> {
    use myc_moka_cache::config::{MokaCacheProvider, MokaCacheProviderImpl};

    builder.with_component_override::<dyn MokaCacheProvider>(Box::new(
        MokaCacheProviderImpl::new(),
    ))
}

// ? ---------------------------------------------------------------------------
// ? Downstream
// ? ---------------------------------------------------------------------------

#[derive(Clone)]
pub(super) struct Received {
    pub(super) headers: HeaderMap,
    pub(super) body: web::Bytes,
}

#[derive(Clone, Default)]
pub(super) struct Downstream {
    requests: Arc<Mutex<Vec<Received>>>,
    failures_left: Arc<Mutex<usize>>,
}

impl Downstream {
    pub(super) fn requests(&self) -> Vec<Received> {
        self.requests.lock().unwrap().clone()
    }

    /// Answer `503` to the next `times` requests.
    pub(super) fn fail_next(&self, times: usize) {
        *self.failures_left.lock().unwrap() = times;
    }
}

async fn record(
    downstream: web::Data<Downstream>,
    req: HttpRequest,
    body: web::Bytes,
) -> HttpResponse {
    downstream.requests.lock().unwrap().push(Received {
        headers: req.headers().clone(),
        body,
    });

    let mut failures_left = downstream.failures_left.lock().unwrap();
    if *failures_left > 0 {
        *failures_left -= 1;
        return HttpResponse::ServiceUnavailable().finish();
    }

    HttpResponse::Ok().finish()
}

pub(super) async fn start_recording_downstream() -> (u16, Downstream) {
    let downstream = Downstream::default();
    let shared = downstream.clone();
    let server = HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(shared.clone()))
            .app_data(web::PayloadConfig::new(8 * 1024 * 1024))
            .default_service(web::to(record))
    })
    .workers(1)
    .bind(("127.0.0.1", 0))
    .unwrap();
    let port = server.addrs()[0].port();
    tokio::spawn(server.run());

    (port, downstream)
}

// ? ---------------------------------------------------------------------------
// ? Catalog
// ? ---------------------------------------------------------------------------

/// `POST /svc/rpc`, a public route unless a rule says otherwise.
pub(super) fn rpc_route(
    group: SecurityGroup,
    policy: serde_json::Value,
) -> Route {
    let mut route = route("/rpc", group, None);
    route.methods = vec![HttpMethod::Post];
    route.json_rpc = Some(serde_json::from_value(policy).unwrap());
    route
}

pub(super) fn rpc_service(port: u16, routes: Vec<Route>) -> Vec<Service> {
    vec![service(port, routes)]
}

macro_rules! rpc_app {
    ($config:expr, $services:expr, $profile:expr, $gate:expr) => {
        rpc_app!(
            $config,
            $services,
            $profile,
            $gate,
            $crate::middleware::connection_string_test_fixtures::life_cycle()
        )
    };
    ($config:expr, $services:expr, $profile:expr, $gate:expr, $cycle:expr) => {{
        use actix_web::web::Data;
        actix_web::test::init_service(
            actix_web::App::new()
                .app_data(Data::new(awc::Client::default()))
                .app_data(Data::new($config))
                .app_data(Data::new(
                    $crate::router::http_test_support::mem_module($services),
                ))
                .app_data(Data::new(
                    myc_http_tools::models::ProfileSigningState::Disabled,
                ))
                .app_data(Data::new(
                    $crate::router::http_test_support::auth_config(),
                ))
                .app_data(Data::new(serde_json::from_value::<
                    myc_http_tools::models::internal_auth_config::
                        InternalOauthConfig,
                >(serde_json::json!({
                    "jwtSecret": "0123456789abcdef0123456789abcdef"
                }))
                .unwrap()))
                .app_data(Data::new($cycle))
                .app_data(Data::new(
                    $crate::router::json_rpc_test_support::profile_cache(
                        $profile,
                    )
                    .await,
                ))
                .app_data(Data::new($gate))
                .app_data(Data::new(
                    $crate::rate_limit::McpLoopbackProof::generate(),
                ))
                .default_service(actix_web::web::to(
                    $crate::router::route_request,
                )),
        )
        .await
    }};
}
pub(super) use rpc_app;

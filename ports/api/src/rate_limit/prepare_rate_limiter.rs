use super::{
    mcp_loopback_proof::McpLoopbackProof, rate_limit_gate::RateLimitGate,
    rate_limiter::RateLimiter,
    resilient_rate_limit_store::ResilientRateLimitStore,
    warn_policy_clamps::warn_policy_clamps,
};
use crate::models::api_config::ApiConfig;

use myc_core::{
    domain::{
        dtos::{
            rate_limit::{
                global_rate_limits::GlobalRateLimits,
                rate_limit_settings::RateLimitSettings,
                route_rate_limit::RouteRateLimit,
                subject_hashing_key::SubjectHashingKey,
            },
            service::Service,
        },
        entities::RateLimitStore,
    },
    models::AccountLifeCycle,
    use_cases::gateway::rate_limit::list_policy_clamps::list_policy_clamps,
};
use myc_http_tools::functions::derive_rate_limit_subject_key;
use mycelium_base::utils::errors::{creation_err, MappedErrors};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;

/// Upper bound for resolving the HMAC secrets (env or Vault), as in the
/// profile signing preparation.
const RESOLUTION_BUDGET: Duration = Duration::from_secs(60);

/// What the boot prepares for the router and the MCP handler.
#[derive(Clone)]
pub(crate) struct PreparedRateLimiting {
    pub(crate) gate: RateLimitGate,
    pub(crate) mcp_proof: McpLoopbackProof,
}

/// Whether any limit is declared: `max`, `default`, `perClientIp`, a
/// service `rateLimit`, or a route with a policy (not `"unlimited"`).
pub(crate) fn is_rate_limit_configured(
    settings: &RateLimitSettings,
    services: &[Service],
) -> bool {
    has_global_limit(&settings.limits)
        || services.iter().any(|service| {
            service.rate_limit.is_some()
                || service.routes.iter().any(|route| {
                    matches!(route.rate_limit, Some(RouteRateLimit::Limited(_)))
                })
        })
}

fn has_global_limit(limits: &GlobalRateLimits) -> bool {
    limits.max.is_some()
        || limits.default.is_some()
        || limits.per_client_ip.is_some()
}

/// Builds the backend store only when a limit is declared.
///
/// `build` runs only in that case, so a gateway without limits opens no
/// connection, pool or sweeper.
#[cfg(feature = "rate-limit")]
pub(crate) async fn build_store_when_configured<F, Fut>(
    settings: &RateLimitSettings,
    services: &[Service],
    build: F,
) -> Result<Option<Arc<dyn RateLimitStore>>, MappedErrors>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<
        Output = Result<Arc<dyn RateLimitStore>, MappedErrors>,
    >,
{
    match is_rate_limit_configured(settings, services) {
        false => Ok(None),
        true => build().await.map(Some),
    }
}

/// Without the `rate-limit` feature a declared limit cannot be enforced, so
/// the boot refuses it instead of running with the limits silently off.
#[cfg(not(feature = "rate-limit"))]
pub(crate) async fn build_store_when_configured<F, Fut>(
    settings: &RateLimitSettings,
    services: &[Service],
    _build: F,
) -> Result<Option<Arc<dyn RateLimitStore>>, MappedErrors>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<
        Output = Result<Arc<dyn RateLimitStore>, MappedErrors>,
    >,
{
    match is_rate_limit_configured(settings, services) {
        false => Ok(None),
        true => Err(creation_err(
            "[api.rateLimit] is declared, but this build does not include the \
             `rate-limit` feature",
        )),
    }
}

/// Prepares the limiter once, at boot, after the modules and before traffic.
///
/// `store` is `None` when no limit is declared: then nothing is built, and
/// the gate is empty. The MCP proof is always created, so the handler never
/// needs to know whether limits are on.
#[tracing::instrument(name = "prepare_rate_limiter", skip_all)]
pub(crate) async fn prepare_rate_limiter(
    api_config: &ApiConfig,
    services: &[Service],
    life_cycle: &AccountLifeCycle,
    store: Option<Arc<dyn RateLimitStore>>,
) -> Result<PreparedRateLimiting, MappedErrors> {
    let mcp_proof = McpLoopbackProof::generate();
    let gate = match store {
        None => RateLimitGate::disabled(),
        Some(store) => RateLimitGate::enabled(
            build_limiter(api_config, services, life_cycle, store).await?,
        ),
    };

    Ok(PreparedRateLimiting { gate, mcp_proof })
}

async fn build_limiter(
    api_config: &ApiConfig,
    services: &[Service],
    life_cycle: &AccountLifeCycle,
    store: Arc<dyn RateLimitStore>,
) -> Result<RateLimiter, MappedErrors> {
    let settings = &api_config.rate_limit;

    warn_policy_clamps(&list_policy_clamps(services, &settings.limits));

    Ok(RateLimiter::new(
        settings.mode,
        settings.keying.clone(),
        settings.headers,
        derive_subject_hashing_key(life_cycle).await?,
        ResilientRateLimitStore::new(store, &settings.resilience),
    ))
}

/// The HMAC key of the primary secret version: every replica derives the
/// same key, so subjects get the same tags everywhere.
async fn derive_subject_hashing_key(
    life_cycle: &AccountLifeCycle,
) -> Result<SubjectHashingKey, MappedErrors> {
    let primary = life_cycle.hmac_primary_version();
    let secrets = timeout(RESOLUTION_BUDGET, life_cycle.hmac_signing_keys())
        .await
        .map_err(|_| {
            creation_err("Rate limit secret resolution timed out")
        })??;
    let (_, secret) = secrets
        .iter()
        .find(|(version, _)| *version == primary)
        .ok_or_else(|| {
        creation_err(format!(
            "Rate limit needs the primary HMAC secret (version {primary})"
        ))
    })?;
    let key = derive_rate_limit_subject_key(secret).ok_or_else(|| {
        creation_err("Rate limit subject key derivation failed")
    })?;

    Ok(SubjectHashingKey::new(primary, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_core::domain::dtos::rate_limit::{
        global_rate_limits::GlobalRateLimits,
        rate_limit_policy::{RateLimitPolicy, RateLimitPolicyConfig},
    };

    fn policy() -> RateLimitPolicy {
        RateLimitPolicy::try_from(RateLimitPolicyConfig {
            requests: 10,
            period_secs: 60,
            burst: None,
            shadow: false,
        })
        .unwrap()
    }

    #[tokio::test]
    async fn the_store_is_not_built_when_nothing_is_declared() {
        let built = build_store_when_configured(
            &RateLimitSettings::default(),
            &[],
            || async { panic!("the store must not be built") },
        )
        .await
        .unwrap();

        assert!(built.is_none());
    }

    #[test]
    fn nothing_declared_means_disabled() {
        assert!(!is_rate_limit_configured(
            &RateLimitSettings::default(),
            &[]
        ));
    }

    #[test]
    fn any_global_limit_enables_it() {
        let settings = RateLimitSettings {
            limits: GlobalRateLimits {
                per_client_ip: Some(policy()),
                ..Default::default()
            },
            ..Default::default()
        };

        assert!(is_rate_limit_configured(&settings, &[]));
    }
}

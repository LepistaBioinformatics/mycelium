use crate::{
    client_context::build_login_client_context,
    login_tracking::record_login,
    models::{active_backend_modules::SqlAppModule, api_config::ApiConfig},
};

use actix_web::HttpRequest;
use myc_core::{
    domain::{
        dtos::login_tracking::LoginChannel,
        entities::{AccountFetching, LoginLocationResolving},
    },
    models::{AccountLifeCycle, LoginTrackingConfig},
    use_cases::gateway::telegram::resolve_telegram_login_user,
};
use shaku::HasComponent;
use tracing::{debug, warn};
use uuid::Uuid;

/// Record a Telegram login for the principal owner of the linked account,
/// best-effort. There is no device cookie: novelty is decided by the
/// fingerprint and the channel.
#[tracing::instrument(name = "record_telegram_login", skip_all)]
pub(super) async fn record_telegram_login(
    account_id: Uuid,
    req: &HttpRequest,
    api_config: &ApiConfig,
    config: &LoginTrackingConfig,
    life_cycle_settings: &AccountLifeCycle,
    location_resolving: &dyn LoginLocationResolving,
    sql_app_module: &SqlAppModule,
) {
    let user = match resolve_telegram_login_user(
        account_id,
        Box::new(&*sql_app_module.resolve_ref() as &dyn AccountFetching),
    )
    .await
    {
        Ok(Some(user)) => user,
        Ok(None) => {
            debug!("Telegram login not recorded: no principal owner");
            return;
        }
        Err(err) => {
            warn!("Telegram login not recorded: {err}");
            return;
        }
    };

    let context = build_login_client_context(
        req,
        None,
        &api_config.trusted_proxies,
        api_config.trusted_proxy_header,
    );

    record_login(
        &user,
        context,
        LoginChannel::Telegram,
        config,
        life_cycle_settings,
        location_resolving,
        sql_app_module,
    )
    .await
}

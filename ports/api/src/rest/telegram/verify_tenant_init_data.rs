use crate::models::active_backend_modules::SqlAppModule;

use actix_web::HttpResponse;
use chrono::Utc;
use myc_core::{
    domain::{
        dtos::telegram::TelegramUser,
        entities::{TelegramConfig, TenantFetching},
    },
    models::AccountLifeCycle,
};
use myc_http_tools::{
    telegram::{
        types::{BotToken, InitData},
        verify_init_data,
    },
    utils::HttpJsonResponse,
};
use myc_svc::repositories::TelegramConfigSvcRepo;
use mycelium_base::entities::FetchResponseKind;
use secrecy::SecretString;
use shaku::HasComponent;
use tracing::warn;
use uuid::Uuid;

/// Why a Telegram Mini App initData could not be trusted for a tenant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TelegramInitDataError {
    TenantNotFound,
    FailedToFetchTenant,
    NotConfiguredForTenant,
    FailedToResolveBotToken,
    InvalidInitData,
}

impl TelegramInitDataError {
    /// The stable message both the REST and the JSON-RPC surfaces answer with.
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::TenantNotFound => "tenant_not_found",
            Self::FailedToFetchTenant => "failed_to_fetch_tenant",
            Self::NotConfiguredForTenant => {
                "telegram_not_configured_for_tenant"
            }
            Self::FailedToResolveBotToken => "failed_to_resolve_bot_token",
            Self::InvalidInitData => "invalid_telegram_init_data",
        }
    }

    pub(crate) fn to_http_response(self) -> HttpResponse {
        let body = HttpJsonResponse::new_message(self.message());

        match self {
            Self::TenantNotFound => HttpResponse::NotFound().json(body),
            Self::NotConfiguredForTenant => {
                HttpResponse::UnprocessableEntity().json(body)
            }
            Self::InvalidInitData => HttpResponse::Unauthorized().json(body),
            Self::FailedToFetchTenant | Self::FailedToResolveBotToken => {
                HttpResponse::InternalServerError().json(body)
            }
        }
    }
}

/// Verify a Mini App initData against the bot of `tenant_id`
///
/// Loads the tenant's Telegram configuration, decrypts its bot token and
/// checks the initData HMAC. The returned user is safe to link or log in.
///
pub(crate) async fn verify_tenant_init_data(
    tenant_id: Uuid,
    init_data: &str,
    life_cycle_settings: &AccountLifeCycle,
    sql_app_module: &SqlAppModule,
) -> Result<TelegramUser, TelegramInitDataError> {
    let tenant_fetching: &dyn TenantFetching = sql_app_module.resolve_ref();

    let tenant = match tenant_fetching.get_tenant_public_by_id(tenant_id).await
    {
        Ok(FetchResponseKind::Found(tenant)) => tenant,
        Ok(FetchResponseKind::NotFound(_)) => {
            return Err(TelegramInitDataError::TenantNotFound)
        }
        Err(err) => {
            warn!("failed to fetch tenant: {:?}", err);
            return Err(TelegramInitDataError::FailedToFetchTenant);
        }
    };

    let meta = tenant
        .meta
        .ok_or(TelegramInitDataError::NotConfiguredForTenant)?;

    let config_repo = TelegramConfigSvcRepo::from_tenant_meta(
        &meta,
        tenant_id,
        life_cycle_settings.clone(),
        sql_app_module.resolve_ref(),
    )
    .await
    .map_err(|err| {
        warn!("telegram config missing: {:?}", err);
        TelegramInitDataError::NotConfiguredForTenant
    })?;

    let bot_token =
        config_repo.get_bot_token(tenant_id).await.map_err(|err| {
            warn!("failed to resolve bot token: {:?}", err);
            TelegramInitDataError::FailedToResolveBotToken
        })?;

    verify_init_data(
        &InitData(init_data.to_string()),
        &BotToken(SecretString::new(bot_token.into())),
        Utc::now(),
    )
    .map_err(|err| {
        warn!("telegram initData verification failed: {:?}", err);
        TelegramInitDataError::InvalidInitData
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::http::StatusCode;

    #[test]
    fn each_error_keeps_the_status_the_rest_endpoints_answered_with() {
        for (error, status) in [
            (TelegramInitDataError::TenantNotFound, StatusCode::NOT_FOUND),
            (
                TelegramInitDataError::FailedToFetchTenant,
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
            (
                TelegramInitDataError::NotConfiguredForTenant,
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                TelegramInitDataError::FailedToResolveBotToken,
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
            (
                TelegramInitDataError::InvalidInitData,
                StatusCode::UNAUTHORIZED,
            ),
        ] {
            assert_eq!(error.to_http_response().status(), status, "{error:?}");
        }
    }
}

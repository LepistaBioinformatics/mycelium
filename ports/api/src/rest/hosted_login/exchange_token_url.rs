use crate::{
    affected_profiles::AffectedProfiles, login_tracking::record_login,
    middleware::sign_in_blocked_by_staff_bootstrap,
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{
    http::header::{HeaderValue, CACHE_CONTROL},
    post, web, HttpRequest, HttpResponse, Responder,
};
use myc_core::{
    domain::{
        dtos::{
            hosted_login::HostedLoginExchange, login_tracking::LoginChannel,
            user::User,
        },
        entities::LoginLocationResolving,
    },
    models::{AccountLifeCycle, LoginTrackingConfig},
    use_cases::role_scoped::beginner::hosted_login::exchange_hosted_login_code,
};
use myc_http_tools::{
    functions::encode_jwt, models::internal_auth_config::InternalOauthConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shaku::HasComponent;
use tracing::{debug, warn};

/// Access token request (RFC 6749 §4.1.3, RFC 7636 §4.5).
#[derive(Deserialize)]
pub struct TokenForm {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    client_id: Option<String>,
    code_verifier: Option<String>,
}

/// Successful token response (RFC 6749 §5.1) plus the Mycelium user.
#[derive(Serialize)]
struct TokenResponse {
    access_token: String,
    token_type: &'static str,
    expires_in: i64,
    user: User,
}

/// Exchange the one-time authorization code for a Mycelium session token.
#[post("/token")]
pub async fn exchange_token_url(
    req: HttpRequest,
    form: web::Form<TokenForm>,
    sql_app_module: web::Data<SqlAppModule>,
    auth_config: web::Data<InternalOauthConfig>,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    login_tracking_config: web::Data<LoginTrackingConfig>,
    location_resolving: web::Data<dyn LoginLocationResolving>,
    eviction: Option<web::Data<ProfileCacheEviction>>,
) -> impl Responder {
    if sign_in_blocked_by_staff_bootstrap(&req).await {
        return token_error("access_denied");
    }

    let form = form.into_inner();

    if form.grant_type.as_deref() != Some("authorization_code") {
        return token_error("unsupported_grant_type");
    }

    let (Some(code), Some(redirect_uri), Some(client_id), Some(verifier)) = (
        form.code,
        form.redirect_uri,
        form.client_id,
        form.code_verifier,
    ) else {
        return token_error("invalid_request");
    };

    let exchange = match exchange_hosted_login_code(
        client_id,
        redirect_uri,
        code,
        verifier,
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(exchange) => exchange,
        Err(err) => {
            warn!("Hosted login code exchange refused: {}", err);
            return token_error("invalid_grant");
        }
    };

    let HostedLoginExchange {
        user,
        client_context,
        principal_upgraded,
    } = exchange;

    // The upgrade is stored: evict before any later step can fail
    if principal_upgraded {
        AffectedProfiles::of_principal_upgrade(user.email.email())
            .evict_if_registered(eviction.as_ref().map(|data| data.get_ref()))
            .await;
    }

    let (token, duration) = match encode_jwt(
        user.to_owned(),
        auth_config.get_ref().to_owned(),
        life_cycle_settings.get_ref().to_owned(),
    )
    .await
    {
        Err(response) => return response,
        Ok(minted) => minted,
    };

    // Sessions created before login tracking carry no context: recording
    // them would report every such login as a new device
    match client_context {
        None => debug!("Login not recorded: session without client context"),
        Some(context) => {
            record_login(
                &user,
                context,
                LoginChannel::HostedLogin,
                &login_tracking_config,
                &life_cycle_settings,
                location_resolving.get_ref(),
                &sql_app_module,
            )
            .await
        }
    }

    HttpResponse::Ok()
        .insert_header((CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .json(TokenResponse {
            access_token: token,
            token_type: "Bearer",
            expires_in: duration.num_seconds(),
            user,
        })
}

/// Error response (RFC 6749 §5.2).
fn token_error(error: &str) -> HttpResponse {
    HttpResponse::BadRequest()
        .insert_header((CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .json(json!({ "error": error }))
}

use super::{
    consumer_link_pages::{instance_name, peer_name},
    enabled_federation::enabled_federation,
    render_link_page::{render_link_error, render_link_page},
};
use crate::{
    affected_profiles::AffectedProfiles,
    federation::{link_callback_url, PreparedFederation, LINK_LOGIN_CLIENT_ID},
    login_tracking::record_login,
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{http::StatusCode, web, HttpResponse};
use myc_core::{
    domain::{
        dtos::{
            federation::{FederationPeer, LinkConsent},
            hosted_login::HostedLoginExchange,
            login_tracking::LoginChannel,
        },
        entities::LoginLocationResolving,
    },
    models::{AccountLifeCycle, LoginTrackingConfig},
    use_cases::{
        federation::{accept_link_login, LinkingUser},
        role_scoped::beginner::hosted_login::exchange_hosted_login_code,
    },
};
use myc_http_tools::{
    federation::{derive_link_secret, LinkSecretPurpose},
    settings::FEDERATION_LINK_APPROVE_PATH,
};
use serde::Deserialize;
use shaku::HasComponent;
use tera::Context as TeraContext;
use tracing::debug;
use uuid::Uuid;

const REFUSED: &str = "The sign-in did not complete, the accounts' emails \
                       differ, or this link was already used. Start again \
                       from the application.";

#[derive(Deserialize)]
pub(crate) struct LinkCallbackQuery {
    code: String,
    state: Uuid,
}

/// The hosted login brings the linking user back: exchange the code here,
/// apply the same-email rule and ask for confirmation (FED-44 … FED-46)
#[tracing::instrument(name = "link_callback", skip_all)]
pub(crate) async fn link_callback(
    query: web::Query<LinkCallbackQuery>,
    prepared: web::Data<Option<PreparedFederation>>,
    sql_module: web::Data<SqlAppModule>,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    login_tracking_config: web::Data<LoginTrackingConfig>,
    location_resolving: web::Data<dyn LoginLocationResolving>,
    eviction: Option<web::Data<ProfileCacheEviction>>,
) -> HttpResponse {
    let Some(prepared) = enabled_federation(&prepared, &sql_module).await
    else {
        return HttpResponse::NotFound().finish();
    };
    let query = query.into_inner();
    let Some(exchange) = signed_in_user(prepared, &query, &sql_module).await
    else {
        return render_link_error(REFUSED);
    };
    // The upgrade is stored: evict before any refusal below
    if exchange.principal_upgraded {
        AffectedProfiles::of_principal_upgrade(exchange.user.email.email())
            .evict_if_registered(eviction.as_ref().map(|data| data.get_ref()))
            .await;
    }
    let user = &exchange.user;
    let (Some(id), email) = (user.id, user.email.email()) else {
        return render_link_error(REFUSED);
    };

    match accept_link_login(
        query.state,
        LinkingUser {
            id,
            email: email.clone(),
        },
        Box::new(sql_module.resolve_ref()),
        Box::new(sql_module.resolve_ref()),
    )
    .await
    {
        Ok((consent, peer)) => {
            record_link_login(
                exchange,
                &login_tracking_config,
                &life_cycle_settings,
                location_resolving.get_ref(),
                &sql_module,
            )
            .await;
            confirm_page(prepared, &consent, &peer, &email)
        }
        Err(_) => render_link_error(REFUSED),
    }
}

/// Best-effort; sessions created before login tracking are not recorded
async fn record_link_login(
    exchange: HostedLoginExchange,
    config: &LoginTrackingConfig,
    life_cycle_settings: &AccountLifeCycle,
    location_resolving: &dyn LoginLocationResolving,
    sql_module: &SqlAppModule,
) {
    let Some(context) = exchange.client_context else {
        debug!("Link login not recorded: session without client context");
        return;
    };

    record_login(
        &exchange.user,
        context,
        LoginChannel::FederationLink,
        config,
        life_cycle_settings,
        location_resolving,
        sql_module,
    )
    .await
}

async fn signed_in_user(
    prepared: &PreparedFederation,
    query: &LinkCallbackQuery,
    sql_module: &SqlAppModule,
) -> Option<HostedLoginExchange> {
    let verifier = derive_link_secret(
        &prepared.signing.link_secrets,
        LinkSecretPurpose::Pkce,
        query.state,
    )
    .ok()?;

    exchange_hosted_login_code(
        LINK_LOGIN_CLIENT_ID.to_string(),
        link_callback_url(prepared),
        query.code.clone(),
        verifier,
        Box::new(sql_module.resolve_ref()),
        Box::new(sql_module.resolve_ref()),
        Box::new(sql_module.resolve_ref()),
        Box::new(sql_module.resolve_ref()),
    )
    .await
    .ok()
}

/// Names the local account, the peer's account and the peer (FED-46)
fn confirm_page(
    prepared: &PreparedFederation,
    consent: &LinkConsent,
    peer: &FederationPeer,
    local_email: &str,
) -> HttpResponse {
    let Ok(csrf_token) = derive_link_secret(
        &prepared.signing.link_secrets,
        LinkSecretPurpose::Csrf,
        consent.id,
    ) else {
        return HttpResponse::InternalServerError().finish();
    };

    let mut context = TeraContext::new();
    context.insert("instance_name", &instance_name(prepared));
    context.insert("peer_name", &peer_name(peer));
    context.insert("local_email", local_email);
    context.insert("peer_email", &consent.peer_email);
    context.insert("consent", &consent.id.to_string());
    context.insert("csrf_token", &csrf_token);
    context.insert("action", FEDERATION_LINK_APPROVE_PATH);

    render_link_page(
        StatusCode::OK,
        "web/federation-link-confirm.html",
        &context,
    )
}

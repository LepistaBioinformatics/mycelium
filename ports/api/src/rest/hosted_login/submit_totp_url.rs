use super::{
    hosted_login_session_cookie::read_hosted_login_session_id,
    redirect_to_client::redirect_to_client,
    render_hosted_login_page::{domain_name, render_hosted_login_error},
    render_second_factor_page::render_second_factor_page,
};
use crate::{
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{post, web, HttpRequest, Responder};
use myc_core::{
    domain::dtos::hosted_login::HostedLoginSecondFactorCheck,
    models::AccountLifeCycle,
    use_cases::role_scoped::beginner::hosted_login::verify_hosted_login_totp,
};
use serde::Deserialize;
use shaku::HasComponent;
use tracing::warn;

const TOTP_REJECTED_MESSAGE: &str =
    "That code is not right. Check your authenticator app and try again.";

#[derive(Deserialize)]
pub struct TotpForm {
    csrf_token: String,
    code: String,
}

/// Check the authenticator code. On success send the browser back to the
/// client with a one-time authorization code.
#[post("/totp")]
pub async fn submit_totp_url(
    req: HttpRequest,
    form: web::Form<TotpForm>,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    sql_app_module: web::Data<SqlAppModule>,
    eviction: Option<web::Data<ProfileCacheEviction>>,
) -> impl Responder {
    let domain_name = domain_name(&life_cycle_settings).await;
    let form = form.into_inner();

    let Some(session_id) = read_hosted_login_session_id(&req) else {
        return render_hosted_login_error(&domain_name);
    };

    match verify_hosted_login_totp(
        session_id,
        form.csrf_token,
        form.code.trim().to_owned(),
        &life_cycle_settings,
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(HostedLoginSecondFactorCheck::Verified(session)) => {
            redirect_to_client(&session, &domain_name)
        }
        Ok(HostedLoginSecondFactorCheck::Rejected(session)) => {
            render_second_factor_page(
                &session,
                Some(TOTP_REJECTED_MESSAGE),
                &domain_name,
                &life_cycle_settings,
                &sql_app_module,
                eviction.as_ref().map(|data| data.get_ref()),
            )
            .await
        }
        Ok(HostedLoginSecondFactorCheck::NotFound) => {
            render_hosted_login_error(&domain_name)
        }
        Err(err) => {
            warn!("Hosted login TOTP check failed: {}", err);
            render_hosted_login_error(&domain_name)
        }
    }
}

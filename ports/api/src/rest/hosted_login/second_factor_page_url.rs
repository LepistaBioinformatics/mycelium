use super::{
    hosted_login_session_cookie::read_hosted_login_session_id,
    render_hosted_login_page::{domain_name, render_hosted_login_error},
    render_second_factor_page::render_second_factor_page,
};
use crate::{
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{get, web, HttpRequest, Responder};
use myc_core::{
    models::AccountLifeCycle,
    use_cases::role_scoped::beginner::hosted_login::fetch_pending_hosted_login_second_factor,
};
use shaku::HasComponent;
use tracing::warn;

/// The TOTP page the emailed-code step redirects to: asks for the
/// authenticator code, or shows the secret to enroll first.
#[get("/totp")]
pub async fn second_factor_page_url(
    req: HttpRequest,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    sql_app_module: web::Data<SqlAppModule>,
    eviction: Option<web::Data<ProfileCacheEviction>>,
) -> impl Responder {
    let domain_name = domain_name(&life_cycle_settings).await;

    let Some(session_id) = read_hosted_login_session_id(&req) else {
        return render_hosted_login_error(&domain_name);
    };

    let session = match fetch_pending_hosted_login_second_factor(
        session_id,
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(Some(session)) => session,
        Ok(None) => return render_hosted_login_error(&domain_name),
        Err(err) => {
            warn!("Hosted login second factor not loaded: {}", err);
            return render_hosted_login_error(&domain_name);
        }
    };

    render_second_factor_page(
        &session,
        None,
        &domain_name,
        &life_cycle_settings,
        &sql_app_module,
        eviction.as_ref().map(|data| data.get_ref()),
    )
    .await
}

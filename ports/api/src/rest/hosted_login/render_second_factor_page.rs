use super::{
    otpauth_manual_entry_secret::otpauth_manual_entry_secret,
    render_hosted_login_page::{
        render_hosted_login_error, render_hosted_login_page,
    },
    HOSTED_LOGIN_PATH,
};
use crate::{
    affected_profiles::AffectedProfiles,
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{http::StatusCode, HttpResponse};
use myc_core::{
    domain::dtos::hosted_login::{
        HostedLoginSecondFactorStage, HostedLoginSession,
    },
    models::AccountLifeCycle,
    use_cases::role_scoped::beginner::hosted_login::prepare_hosted_login_totp_enrollment,
};
use shaku::HasComponent;
use tera::Context as TeraContext;
use tracing::warn;

/// Render the TOTP page of a session waiting for its second factor: the
/// code prompt (Challenge) or the QR code and secret to enroll first
/// (Enrollment). Shared by the GET page and the POST re-render on error.
pub(super) async fn render_second_factor_page(
    session: &HostedLoginSession,
    error: Option<&str>,
    domain_name: &str,
    life_cycle_settings: &AccountLifeCycle,
    sql_app_module: &SqlAppModule,
    eviction: Option<&ProfileCacheEviction>,
) -> HttpResponse {
    let Some(second_factor) = session.pending_second_factor() else {
        return render_hosted_login_error(domain_name);
    };

    let mut context = TeraContext::new();
    context.insert("domain_name", domain_name);
    context.insert("csrf_token", &session.csrf_token);
    context.insert("form_action", &format!("{HOSTED_LOGIN_PATH}/totp"));
    context.insert("error", &error);

    let status = error
        .map(|_| StatusCode::BAD_REQUEST)
        .unwrap_or(StatusCode::OK);

    match second_factor.stage {
        HostedLoginSecondFactorStage::Challenge => render_hosted_login_page(
            status,
            "web/hosted-login-totp.html",
            &context,
        ),
        HostedLoginSecondFactorStage::Enrollment => {
            render_enrollment_page(
                session,
                status,
                context,
                domain_name,
                life_cycle_settings,
                sql_app_module,
                eviction,
            )
            .await
        }
    }
}

/// The enrollment page shows the session's secret; a reload shows the same
/// secret again (see `prepare_hosted_login_totp_enrollment`).
async fn render_enrollment_page(
    session: &HostedLoginSession,
    status: StatusCode,
    mut context: TeraContext,
    domain_name: &str,
    life_cycle_settings: &AccountLifeCycle,
    sql_app_module: &SqlAppModule,
    eviction: Option<&ProfileCacheEviction>,
) -> HttpResponse {
    let prepared = match prepare_hosted_login_totp_enrollment(
        session.session_id.to_owned(),
        life_cycle_settings,
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(prepared) => prepared,
        Err(err) => {
            warn!("Hosted login TOTP enrollment not prepared: {}", err);
            return render_hosted_login_error(domain_name);
        }
    };

    if prepared.principal_upgraded {
        evict_enrolling_user(session, eviction).await;
    }

    let Some(pending) = prepared.pending else {
        return render_hosted_login_error(domain_name);
    };

    context.insert("qr_code", &pending.qr_code);
    context
        .insert("secret", &otpauth_manual_entry_secret(&pending.otpauth_url));

    render_hosted_login_page(
        status,
        "web/hosted-login-totp-enroll.html",
        &context,
    )
}

/// The enrolling user was just made an active principal: its cached
/// profiles carry the old `owner_is_active`
async fn evict_enrolling_user(
    session: &HostedLoginSession,
    eviction: Option<&ProfileCacheEviction>,
) {
    let Some(second_factor) = session.pending_second_factor() else {
        return;
    };

    AffectedProfiles::of_principal_upgrade(second_factor.email.email())
        .evict_if_registered(eviction)
        .await;
}

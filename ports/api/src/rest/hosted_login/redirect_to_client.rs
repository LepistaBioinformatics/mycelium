use super::{
    build_client_redirect::build_client_redirect,
    hosted_login_session_cookie::hosted_login_session_cookie,
    render_hosted_login_page::render_hosted_login_error,
};

use actix_web::{http::header::LOCATION, HttpResponse};
use myc_core::domain::dtos::hosted_login::HostedLoginSession;

/// Send the browser back to the client with the authorization code.
///
/// 303 so the browser follows with a GET (RFC 9110 §15.4.4). The session
/// cookie is dropped: the session is done.
pub(super) fn redirect_to_client(
    session: &HostedLoginSession,
    domain_name: &str,
) -> HttpResponse {
    let Some(authorization) = &session.authorization else {
        return render_hosted_login_error(domain_name);
    };

    let Some(location) = build_client_redirect(
        &session.request.redirect_uri,
        &authorization.code,
        &session.request.state,
    ) else {
        return render_hosted_login_error(domain_name);
    };

    let mut cookie = hosted_login_session_cookie("", false);
    cookie.make_removal();

    HttpResponse::SeeOther()
        .insert_header((LOCATION, location))
        .cookie(cookie)
        .finish()
}

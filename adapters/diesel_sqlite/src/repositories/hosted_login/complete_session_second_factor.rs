use super::hosted_login_session_record::{
    find_active_session, save_session_with_expiration, Rollback,
};

use chrono::{DateTime, Local};
use diesel::SqliteConnection;
use myc_core::domain::dtos::hosted_login::HostedLoginSession;
use mycelium_base::entities::FetchResponseKind;

/// Replace the pending second factor of the locked session row by an
/// authorization, moving the expiration to the authorization-code TTL.
pub(super) fn complete_session_second_factor(
    conn: &mut SqliteConnection,
    session_id: &str,
    authorization_code: String,
    authorization_code_expires: DateTime<Local>,
) -> Result<FetchResponseKind<HostedLoginSession, String>, Rollback> {
    let Some((id, mut session)) = find_active_session(conn, session_id)? else {
        return Ok(FetchResponseKind::NotFound(None));
    };

    if !session.complete_second_factor(authorization_code) {
        return Ok(FetchResponseKind::NotFound(None));
    }

    save_session_with_expiration(
        conn,
        id,
        &session,
        authorization_code_expires,
    )?;

    Ok(FetchResponseKind::Found(session))
}

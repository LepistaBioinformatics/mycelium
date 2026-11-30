use super::hosted_login_session_record::{
    find_active_session, save_session, Rollback,
};

use diesel::SqliteConnection;
use myc_core::domain::dtos::hosted_login::HostedLoginSession;
use mycelium_base::entities::FetchResponseKind;

/// Charge one second-factor attempt on the locked session row and persist
/// it before the session is returned. An exhausted session is left as is,
/// so it keeps counting against the per-email cap until it expires.
pub(super) fn reserve_session_second_factor_attempt(
    conn: &mut SqliteConnection,
    session_id: &str,
) -> Result<FetchResponseKind<HostedLoginSession, String>, Rollback> {
    let Some((id, mut session)) = find_active_session(conn, session_id)? else {
        return Ok(FetchResponseKind::NotFound(None));
    };

    if !session.reserve_second_factor_attempt() {
        return Ok(FetchResponseKind::NotFound(None));
    }

    save_session(conn, id, &session)?;

    Ok(FetchResponseKind::Found(session))
}

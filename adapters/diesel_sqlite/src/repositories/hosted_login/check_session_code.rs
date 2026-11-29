use super::hosted_login_session_record::{
    find_active_session, save_session, save_session_with_expiration, Rollback,
};

use chrono::{DateTime, Local};
use diesel::SqliteConnection;
use myc_core::domain::dtos::hosted_login::{
    HostedLoginCodeCheck, HostedLoginCodeOutcome, HostedLoginSecondFactorStage,
};

/// Apply a typed code to the locked session row and persist the outcome.
pub(super) fn check_session_code(
    conn: &mut SqliteConnection,
    session_id: &str,
    code: &str,
    authorization_code: String,
    authorization_code_expires: DateTime<Local>,
    second_factor: Option<HostedLoginSecondFactorStage>,
    second_factor_expires: DateTime<Local>,
) -> Result<HostedLoginCodeCheck, Rollback> {
    let Some((id, mut session)) = find_active_session(conn, session_id)? else {
        return Ok(HostedLoginCodeCheck::NotFound);
    };

    match session.check_code(code, authorization_code, second_factor) {
        HostedLoginCodeOutcome::Verified => {
            save_session_with_expiration(
                conn,
                id,
                &session,
                authorization_code_expires,
            )?;
            Ok(HostedLoginCodeCheck::Verified(session))
        }
        HostedLoginCodeOutcome::SecondFactorRequired => {
            save_session_with_expiration(
                conn,
                id,
                &session,
                second_factor_expires,
            )?;
            Ok(HostedLoginCodeCheck::SecondFactorRequired(session))
        }
        HostedLoginCodeOutcome::Rejected => {
            save_session(conn, id, &session)?;
            Ok(HostedLoginCodeCheck::Rejected(session))
        }
        // Kept until it expires so it still counts against the per-email cap
        HostedLoginCodeOutcome::Exhausted => {
            save_session(conn, id, &session)?;
            Ok(HostedLoginCodeCheck::NotFound)
        }
        HostedLoginCodeOutcome::NoCodeSent => {
            Ok(HostedLoginCodeCheck::NotFound)
        }
    }
}

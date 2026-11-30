use super::hosted_login_session_record::{
    count_pending_codes_for_email, find_active_session, lock_email,
    save_session, Rollback,
};
use crate::models::config::DbPoolProvider;

use async_trait::async_trait;
use diesel::{Connection, PgConnection};
use myc_core::domain::{
    dtos::{
        hosted_login::{
            HostedLoginCodeAttachment, HostedLoginEmailCode, HostedLoginSession,
        },
        login_tracking::LoginClientContext,
        native_error_codes::NativeErrorCodes,
        totp_secret_digest::TotpSecretDigest,
    },
    entities::HostedLoginSessionUpdating,
};
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{updating_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;

#[derive(Component)]
#[shaku(interface = HostedLoginSessionUpdating)]
pub struct HostedLoginSessionUpdatingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
}

#[async_trait]
impl HostedLoginSessionUpdating for HostedLoginSessionUpdatingSqlDbRepository {
    #[tracing::instrument(name = "attach_hosted_login_email_code", skip_all)]
    async fn attach_email_code(
        &self,
        session_id: &str,
        email_code: HostedLoginEmailCode,
        client_context: LoginClientContext,
        max_pending_per_email: u8,
    ) -> Result<HostedLoginCodeAttachment, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        // The per-email advisory lock serializes the count and the write,
        // so parallel requests cannot all pass the cap.
        conn.transaction(|conn| {
            attach_within_cap(
                conn,
                session_id,
                email_code,
                client_context,
                max_pending_per_email,
            )
        })
        .or_else(|e| {
            updating_err(format!(
                "Unexpected error on attaching hosted login code: {}",
                e
            ))
            .as_error()
        })
    }

    #[tracing::instrument(
        name = "set_hosted_login_enrollment_secret_digest",
        skip_all
    )]
    async fn set_enrollment_secret_digest(
        &self,
        session_id: &str,
        digest: TotpSecretDigest,
    ) -> Result<FetchResponseKind<HostedLoginSession, String>, MappedErrors>
    {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        conn.transaction(|conn| set_digest(conn, session_id, digest))
            .or_else(|e| {
                updating_err(format!(
                    "Unexpected error on setting enrollment secret digest: {}",
                    e
                ))
                .as_error()
            })
    }
}

fn attach_within_cap(
    conn: &mut PgConnection,
    session_id: &str,
    email_code: HostedLoginEmailCode,
    client_context: LoginClientContext,
    max_pending_per_email: u8,
) -> Result<HostedLoginCodeAttachment, Rollback> {
    let Some((id, mut session)) = find_active_session(conn, session_id)? else {
        return Ok(HostedLoginCodeAttachment::NotFound);
    };

    if session.code_already_sent() {
        return Ok(HostedLoginCodeAttachment::AlreadySent);
    }

    lock_email(conn, &email_code.email)?;

    let pending = count_pending_codes_for_email(conn, &email_code.email)?;

    if pending >= usize::from(max_pending_per_email) {
        return Ok(HostedLoginCodeAttachment::EmailCapReached);
    }

    session.attach_email_code(email_code, client_context);
    save_session(conn, id, &session)?;

    Ok(HostedLoginCodeAttachment::Attached)
}

fn set_digest(
    conn: &mut PgConnection,
    session_id: &str,
    digest: TotpSecretDigest,
) -> Result<FetchResponseKind<HostedLoginSession, String>, Rollback> {
    let Some((id, mut session)) = find_active_session(conn, session_id)? else {
        return Ok(FetchResponseKind::NotFound(None));
    };

    if !session.set_enrollment_secret_digest(digest) {
        return Ok(FetchResponseKind::NotFound(None));
    }

    save_session(conn, id, &session)?;

    Ok(FetchResponseKind::Found(session))
}

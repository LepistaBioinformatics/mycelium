use crate::domain::dtos::{
    hosted_login::{
        HostedLoginCodeAttachment, HostedLoginEmailCode, HostedLoginSession,
    },
    login_tracking::LoginClientContext,
    totp_secret_digest::TotpSecretDigest,
};

use async_trait::async_trait;
#[cfg(test)]
use mockall::automock;
use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};
use shaku::Interface;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait HostedLoginSessionUpdating: Interface + Send + Sync {
    /// Attach the emailed code to an active session.
    ///
    /// Refuses when the session already got a code, is in the second-factor
    /// stage, or was verified (`AlreadySent`), or when
    /// `max_pending_per_email` active sessions for the same email are still
    /// pending: holding an unused code or a second factor not yet passed,
    /// exhausted ones included (`EmailCapReached`). Counting second-factor
    /// sessions bounds the TOTP guesses per email, not only the email-code
    /// guesses.
    /// On success `client_context` is stored with the code, for recording
    /// the login when it completes.
    /// The count and the write must run under a lock keyed on the email, so
    /// parallel requests cannot all pass the cap.
    async fn attach_email_code(
        &self,
        session_id: &str,
        email_code: HostedLoginEmailCode,
        client_context: LoginClientContext,
        max_pending_per_email: u8,
    ) -> Result<HostedLoginCodeAttachment, MappedErrors>;

    /// Store the digest of the TOTP secret this session generated, under a
    /// write lock. NotFound unless the session is active and has a pending
    /// enrollment with attempts left.
    async fn set_enrollment_secret_digest(
        &self,
        session_id: &str,
        digest: TotpSecretDigest,
    ) -> Result<FetchResponseKind<HostedLoginSession, String>, MappedErrors>;
}

use crate::domain::dtos::hosted_login::{
    HostedLoginCodeCheck, HostedLoginSecondFactorStage, HostedLoginSession,
};

use async_trait::async_trait;
use chrono::{DateTime, Local};
#[cfg(test)]
use mockall::automock;
use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};
use shaku::Interface;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait HostedLoginSessionInvalidation: Interface + Send + Sync {
    /// Check a typed code against an active session, under a write lock.
    ///
    /// Applies `HostedLoginSession::check_code` and persists the outcome:
    /// verified → store `authorization_code` and move the expiration to
    /// `authorization_code_expires`; second factor required (only when
    /// `second_factor` is given) → store the stage and move the expiration
    /// to `second_factor_expires`; rejected → store the attempt count;
    /// exhausted → store the attempt count and keep the row until it
    /// expires, so it keeps counting against the per-email cap.
    async fn check_code_and_issue_authorization_code(
        &self,
        session_id: &str,
        code: &str,
        authorization_code: String,
        authorization_code_expires: DateTime<Local>,
        second_factor: Option<HostedLoginSecondFactorStage>,
        second_factor_expires: DateTime<Local>,
    ) -> Result<HostedLoginCodeCheck, MappedErrors>;

    /// Charge one second-factor attempt, under a write lock, and persist it
    /// before returning the session, so parallel guesses cannot exceed the
    /// limit while the TOTP code is checked outside the lock.
    ///
    /// NotFound when the session is absent or expired, has no pending second
    /// factor, or is out of attempts. An exhausted session is kept until it
    /// expires, so it keeps counting against the per-email cap.
    async fn reserve_second_factor_attempt(
        &self,
        session_id: &str,
    ) -> Result<FetchResponseKind<HostedLoginSession, String>, MappedErrors>;

    /// Replace the pending second factor by an authorization holding
    /// `authorization_code`, under a write lock, and move the expiration to
    /// `authorization_code_expires`.
    ///
    /// The caller must have reserved an attempt first; attempts are not
    /// checked here, since the last reserved one may be the right code.
    /// NotFound when the session is absent or expired, or has no pending
    /// second factor.
    async fn complete_second_factor(
        &self,
        session_id: &str,
        authorization_code: String,
        authorization_code_expires: DateTime<Local>,
    ) -> Result<FetchResponseKind<HostedLoginSession, String>, MappedErrors>;

    /// Delete the active session holding `authorization_code` and return it.
    /// Single use: a second call with the same code finds nothing.
    async fn consume_authorization_code(
        &self,
        authorization_code: &str,
    ) -> Result<FetchResponseKind<HostedLoginSession, String>, MappedErrors>;
}

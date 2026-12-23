use crate::domain::dtos::email::Email;

use async_trait::async_trait;
#[cfg(test)]
use mockall::automock;
use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};
use shaku::Interface;
use uuid::Uuid;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait TokenInvalidation: Interface + Send + Sync {
    /// Consume an email ownership code, delete the record
    ///
    /// Looks at the active records of the email that carry a code, no
    /// legacy display token (token IS NULL) and no account (account email
    /// codes are never accepted here). If one of them holds the code,
    /// deletes it and returns `Found(())`. Otherwise counts a failed attempt
    /// on every active record, deletes the ones that reached
    /// `MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS`, and returns `NotFound`. The whole
    /// check must run under a write lock so concurrent guesses cannot skip
    /// the counter.
    async fn get_and_invalidate_email_ownership_code(
        &self,
        email: &Email,
        code: &str,
    ) -> Result<FetchResponseKind<(), String>, MappedErrors>;

    /// Consume an account email code, delete the record
    ///
    /// Same check as `get_and_invalidate_email_ownership_code`, over the
    /// active records bound to `account_id` and `email` only. Bootstrap codes
    /// and codes of other accounts never match. An exhausted account code is
    /// not deleted: it stays, never accepted, until it expires, so it still
    /// counts toward the throttle of `create_account_email_code`.
    async fn get_and_invalidate_account_email_code(
        &self,
        account_id: Uuid,
        email: &Email,
        code: &str,
    ) -> Result<FetchResponseKind<(), String>, MappedErrors>;
}

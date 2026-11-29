use crate::domain::dtos::email::Email;

use async_trait::async_trait;
#[cfg(test)]
use mockall::automock;
use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};
use shaku::Interface;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait TokenInvalidation: Interface + Send + Sync {
    /// Consume an email ownership code, delete the record
    ///
    /// Looks at the active records of the email that carry a code and no
    /// legacy display token (token IS NULL). If one of them holds the code,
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
}

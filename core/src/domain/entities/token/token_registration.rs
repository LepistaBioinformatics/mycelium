use crate::domain::dtos::token::{
    AccountEmailCodeIssuance, EmailOwnershipTokenMeta, Token,
    UserAccountConnectionString,
};

use async_trait::async_trait;
use chrono::{DateTime, Local};
#[cfg(test)]
use mockall::automock;
use mycelium_base::{
    entities::CreateResponseKind, utils::errors::MappedErrors,
};
use shaku::Interface;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait TokenRegistration: Interface + Send + Sync {
    async fn create_connection_string(
        &self,
        meta: UserAccountConnectionString,
        expires: DateTime<Local>,
    ) -> Result<CreateResponseKind<Token>, MappedErrors>;

    async fn create_email_ownership_token(
        &self,
        meta: EmailOwnershipTokenMeta,
        expires: DateTime<Local>,
    ) -> Result<CreateResponseKind<Token>, MappedErrors>;

    /// Store a code confirming the addition of `meta.email` to
    /// `meta.account_id`.
    ///
    /// In one transaction, serialized per account: refuses with `Throttled`
    /// when a code for the same account and address expires less than
    /// `ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS` before `expires` (every code has
    /// the same lifetime, so it was issued less than that ago), or when the
    /// account holds `MAX_PENDING_ACCOUNT_EMAIL_CODES` unexpired codes.
    /// Otherwise deletes the earlier codes of the same account and address
    /// and stores this one.
    async fn create_account_email_code(
        &self,
        meta: EmailOwnershipTokenMeta,
        expires: DateTime<Local>,
    ) -> Result<AccountEmailCodeIssuance, MappedErrors>;
}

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
    /// In one transaction, serialized per account and per address: refuses
    /// with `Throttled` when any limit of `AccountEmailCodeIssuance` is hit
    /// (cooldown and failed attempts per account and address, unexpired
    /// codes per account, unexpired codes and failed attempts per address
    /// over every account). Otherwise marks the earlier codes of the same
    /// account and address superseded and stores this one.
    async fn create_account_email_code(
        &self,
        meta: EmailOwnershipTokenMeta,
        expires: DateTime<Local>,
    ) -> Result<AccountEmailCodeIssuance, MappedErrors>;
}

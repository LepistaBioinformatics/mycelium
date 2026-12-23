use crate::domain::dtos::user::{MultiFactorAuthentication, User};

use async_trait::async_trait;
#[cfg(test)]
use mockall::automock;
use mycelium_base::{
    entities::UpdatingResponseKind, utils::errors::MappedErrors,
};
use shaku::Interface;
use uuid::Uuid;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait UserUpdating: Interface + Send + Sync {
    async fn update(
        &self,
        user: User,
    ) -> Result<UpdatingResponseKind<User>, MappedErrors>;

    async fn update_mfa(
        &self,
        user_id: Uuid,
        mfa: MultiFactorAuthentication,
    ) -> Result<UpdatingResponseKind<bool>, MappedErrors>;

    /// Write `mfa` only when the stored value still equals `expected`.
    ///
    /// Returns `false` (nothing written) when the stored value changed
    /// since it was read, e.g. a concurrent reset, disable or accepted code.
    async fn compare_and_update_mfa(
        &self,
        user_id: Uuid,
        expected: MultiFactorAuthentication,
        mfa: MultiFactorAuthentication,
    ) -> Result<bool, MappedErrors>;

    /// Make `new_principal_id` the principal user of `account_id`
    ///
    /// In one transaction: the old principal becomes non-principal, the new
    /// one principal; the MFA moves to the new principal (cleared on the old
    /// one); known devices move too (the old principal's devices whose digest
    /// the new one already knows are dropped), and so do the login events.
    /// Returns `false` (nothing written) when the user is not a non-principal
    /// user of the account, or the account has no principal.
    async fn transfer_principal(
        &self,
        account_id: Uuid,
        new_principal_id: Uuid,
    ) -> Result<bool, MappedErrors>;
}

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
}

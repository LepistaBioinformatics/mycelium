use crate::domain::dtos::{
    email::Email, secondary_user_attachment::SecondaryUserAttachment,
    user::User,
};

use async_trait::async_trait;
#[cfg(test)]
use mockall::automock;
use mycelium_base::{
    entities::GetOrCreateResponseKind, utils::errors::MappedErrors,
};
use shaku::Interface;
use uuid::Uuid;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait UserRegistration: Interface + Send + Sync {
    async fn get_or_create(
        &self,
        user: User,
    ) -> Result<GetOrCreateResponseKind<User>, MappedErrors>;

    /// Put `email` on the account as an active, non-principal user
    ///
    /// Inserts a user with the internal provider, or attaches the oldest
    /// user of the address that has no account, clearing its MFA and
    /// deleting its known devices. `AddressTaken` when the address already
    /// belongs to an account (the unique constraint decides races).
    async fn attach_secondary_user(
        &self,
        account_id: Uuid,
        email: Email,
    ) -> Result<SecondaryUserAttachment, MappedErrors>;
}

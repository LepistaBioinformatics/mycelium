use crate::domain::dtos::{
    email::Email, guest_user_on_account::GuestUserOnAccount,
};

use async_trait::async_trait;
use mycelium_base::{
    entities::{FetchManyResponseKind, FetchResponseKind},
    utils::errors::MappedErrors,
};
use shaku::Interface;
use uuid::Uuid;

#[async_trait]
pub trait GuestUserOnAccountFetching: Interface + Send + Sync {
    async fn list_by_guest_role_id(
        &self,
        guest_role_id: Uuid,
        account_id: Uuid,
    ) -> Result<FetchManyResponseKind<GuestUserOnAccount>, MappedErrors>;

    /// The guest of `account_id` whose email is `email` and whose role is
    /// `guest_role_id`
    ///
    /// The email is compared in its normalised form (`Email::email`), as the
    /// guest registration stores it. At most one guest matches: a guest is
    /// unique by email and role, and linked once per account.
    async fn get_by_guest_email(
        &self,
        email: Email,
        guest_role_id: Uuid,
        account_id: Uuid,
    ) -> Result<FetchResponseKind<GuestUserOnAccount, String>, MappedErrors>;
}

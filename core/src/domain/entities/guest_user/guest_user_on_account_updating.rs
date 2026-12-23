use crate::domain::dtos::{
    email::Email, guest_flags_change::GuestFlagsChange,
    guest_flags_etag::GuestFlagsEtag,
    guest_flags_transition::GuestFlagsTransition,
    guest_user_on_account::GuestUserOnAccount,
};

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
pub trait GuestUserOnAccountUpdating: Interface + Send + Sync {
    /// Mark the caller's own pending invitation as verified
    ///
    /// Only the unverified guest of `account_id` whose email is one of
    /// `guest_emails` and whose role is `guest_role_id` is touched; its role
    /// is not changed. Returns the id of the verified guest user.
    async fn accept_invitation(
        &self,
        guest_emails: Vec<Email>,
        account_id: Uuid,
        guest_role_id: Uuid,
    ) -> Result<UpdatingResponseKind<Uuid>, MappedErrors>;

    async fn update(
        &self,
        guest_user_on_account: GuestUserOnAccount,
    ) -> Result<UpdatingResponseKind<GuestUserOnAccount>, MappedErrors>;

    /// Apply a flags change to the guest of `account_id`
    ///
    /// The adapter locks the guest's row, applies
    /// `GuestFlagsChange::apply_to` to the stored lists and writes the result
    /// only when it differs, so concurrent partial changes never lose a flag.
    /// Returns `Updated(transition)` when the lists changed and were written,
    /// and `NotUpdated(transition, msg)` when nothing changed and nothing is
    /// written. `transition` holds the lists read under the lock and the
    /// record after the change; both match when nothing changed.
    ///
    /// With `expected_etag`, the adapter checks
    /// `GuestFlagsEtag::admits` on the lists read under the lock, before
    /// applying the change. When they no longer match, nothing is written and
    /// the call fails with `GuestFlagsEtag::stale_error` (`MYC00049`).
    async fn change_flags(
        &self,
        guest_user_id: Uuid,
        account_id: Uuid,
        change: GuestFlagsChange,
        expected_etag: Option<GuestFlagsEtag>,
    ) -> Result<UpdatingResponseKind<GuestFlagsTransition>, MappedErrors>;
}

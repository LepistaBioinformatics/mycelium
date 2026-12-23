use super::{
    guest_flags_change::GuestFlags, guest_flags_diff::GuestFlagsDiff,
    guest_user_on_account::GuestUserOnAccount,
};

use serde::Serialize;

/// A guest's flags before and after a flags change
///
/// `previous` holds the lists read under the same lock as the write, so the
/// diff describes exactly what this change did.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GuestFlagsTransition {
    /// The lists before the change
    pub previous: GuestFlags,

    /// The guest with its lists after the change
    pub guest: GuestUserOnAccount,
}

impl GuestFlagsTransition {
    /// A transition that left the guest's lists as they were
    pub fn unchanged(guest: GuestUserOnAccount) -> Self {
        Self {
            previous: flags_of(&guest),
            guest,
        }
    }

    /// The flags added and removed by the change, per kind
    pub fn diff(&self) -> GuestFlagsDiff {
        GuestFlagsDiff::between(&self.previous, &flags_of(&self.guest))
    }
}

fn flags_of(guest: &GuestUserOnAccount) -> GuestFlags {
    GuestFlags {
        permit: guest.permit_flags.to_owned(),
        deny: guest.deny_flags.to_owned(),
    }
}

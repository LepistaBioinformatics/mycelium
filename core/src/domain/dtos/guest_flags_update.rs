use super::guest_user_on_account::GuestUserOnAccount;

/// The outcome of a guest flags update
#[derive(Clone, Debug)]
pub struct GuestFlagsUpdate {
    /// The guest with its lists after the update
    pub guest: GuestUserOnAccount,

    /// Whether the lists changed and were written
    pub changed: bool,
}

// ? ---------------------------------------------------------------------------
// ? SecondaryUserAttachment
//
// Outcome of putting a verified address on an account as a non-principal
// user: a new user, or a user that existed without an account (absorbed, its
// own second factor and known devices discarded). `AddressTaken` when the
// address already belongs to an account.
//
// ? ---------------------------------------------------------------------------

use super::user::User;

#[derive(Debug, Clone)]
pub enum SecondaryUserAttachment {
    Attached(User),
    AddressTaken,
}

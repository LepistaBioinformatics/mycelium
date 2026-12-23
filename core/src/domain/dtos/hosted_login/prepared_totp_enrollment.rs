use crate::domain::dtos::pending_totp::PendingTotp;

/// The TOTP secret a hosted login session must enroll, if any, and whether
/// preparing it made the user an active principal
#[derive(Debug, Clone)]
pub struct PreparedTotpEnrollment {
    /// `None` when the session has no pending enrollment
    pub pending: Option<PendingTotp>,

    /// Whether an existing user was just made an active principal, which
    /// changes its profile (`owner_is_active`)
    pub principal_upgraded: bool,
}

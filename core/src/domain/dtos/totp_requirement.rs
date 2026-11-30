/// What a user must do with TOTP before a session is issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotpRequirement {
    /// Neither enrolled nor covered by `[auth.totp] requiredFor`.
    NotRequired,

    /// TOTP is enabled and verified: the current code must be checked.
    Challenge,

    /// Covered by the policy without a verified TOTP: must enroll first.
    Enrollment,
}

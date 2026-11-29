use super::HostedLoginSession;

/// Outcome of a TOTP code typed on the hosted login second-factor page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostedLoginSecondFactorCheck {
    /// The code matched: the session now holds an authorization code.
    Verified(HostedLoginSession),

    /// The code did not match; an attempt was spent.
    Rejected(HostedLoginSession),

    /// No second factor is pending: unknown or expired session, or no
    /// attempt left.
    NotFound,
}

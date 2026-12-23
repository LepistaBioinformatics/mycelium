// ? ---------------------------------------------------------------------------
// ? AccountEmailCodeIssuance
//
// Outcome of storing a code that confirms adding an address to an account.
// The store refuses (Throttled) when a code for the same account and address
// was issued less than `ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS` ago, or when the
// account already holds `MAX_PENDING_ACCOUNT_EMAIL_CODES` unexpired codes.
// Otherwise it replaces the earlier codes of the same account and address.
//
// ? ---------------------------------------------------------------------------

/// Seconds before another code for the same account and address is issued.
pub const ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS: i64 = 60;

/// Unexpired account email codes one account may hold.
pub const MAX_PENDING_ACCOUNT_EMAIL_CODES: i64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountEmailCodeIssuance {
    /// The code was stored; earlier codes of the same address were dropped.
    Created,

    /// Nothing was stored: too many codes requested.
    Throttled,
}

// ? ---------------------------------------------------------------------------
// ? AccountEmailCodeIssuance
//
// Outcome of storing a code that confirms adding an address to an account.
// The store refuses (Throttled) when:
//
// - a code for the same account and address was issued less than
//   `ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS` ago;
// - the unexpired codes of the same account and address already took
//   `MAX_FAILED_PAIR_EMAIL_CODE_ATTEMPTS` wrong codes;
// - the account already holds `MAX_PENDING_ACCOUNT_EMAIL_CODES` unexpired
//   codes;
// - the address already has `MAX_PENDING_ADDRESS_EMAIL_CODES` unexpired
//   account codes, over every account; or
// - the unexpired account codes of the address, over every account, already
//   took `MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS` wrong codes.
//
// The address-wide ceilings sit well above the limits of one account, so one
// account spending its own budget blocks only itself, never the other
// accounts adding the same address; only several accounts together reach
// them.
//
// Otherwise it marks the earlier codes of the same account and address
// superseded (never accepted again, kept until they expire so they still
// count toward these limits) and stores the new one.
//
// ? ---------------------------------------------------------------------------

/// Seconds before another code for the same account and address is issued.
pub const ACCOUNT_EMAIL_CODE_COOLDOWN_SECONDS: i64 = 60;

/// Wrong codes the unexpired account email codes of one account and address
/// may take before no new code is issued for that pair.
pub const MAX_FAILED_PAIR_EMAIL_CODE_ATTEMPTS: i64 = 5;

/// Unexpired account email codes one account may hold.
pub const MAX_PENDING_ACCOUNT_EMAIL_CODES: i64 = 5;

/// Unexpired account email codes one address may hold, over every account.
pub const MAX_PENDING_ADDRESS_EMAIL_CODES: i64 = 20;

/// Wrong codes the unexpired account email codes of one address may take,
/// over every account, before no new code is issued for it. One account
/// stops at `MAX_FAILED_PAIR_EMAIL_CODE_ATTEMPTS`, so it cannot reach this
/// alone.
pub const MAX_FAILED_ADDRESS_EMAIL_CODE_ATTEMPTS: i64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountEmailCodeIssuance {
    /// The code was stored; earlier codes of the same account and address
    /// were superseded.
    Created,

    /// Nothing was stored: too many codes requested.
    Throttled,
}

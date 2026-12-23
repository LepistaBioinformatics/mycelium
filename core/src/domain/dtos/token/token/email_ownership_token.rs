// ? ---------------------------------------------------------------------------
// ? EmailOwnershipTokenMeta
//
// One-time code emailed to prove ownership of an address. Without
// `account_id` it is the staff bootstrap code (6 digits); with it, the code
// (8 digits) confirms adding the address to that account and nothing else.
// The `code` + `email` pair is consumed on verify (record deleted), so the
// code is single-use.
//
// A newer account code for the same account and address supersedes the
// earlier one: the earlier record is kept, never accepted, until it expires,
// so it still counts toward the issuance limits.
//
// Each wrong code submitted for an email counts as a failed attempt on every
// active record of that email. A record is discarded once it reaches
// `MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS`, which bounds brute force on the code.
//
// The JSON field names are the stored record shape (no type tag is stored):
// keep them stable so records written before a rename still deserialize.
//
// ? ---------------------------------------------------------------------------

use crate::domain::dtos::email::Email;

use rand::random;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use uuid::Uuid;

/// Wrong codes tolerated before an email ownership record is discarded.
pub const MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS: u8 = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailOwnershipTokenMeta {
    pub email: Email,

    /// Code sent by email: 6 digits for the bootstrap code, 8 for an
    /// account email code. Consumed on verify.
    pub code: String,

    /// Wrong codes submitted for this email while the record was active.
    #[serde(default)]
    pub failed_attempts: u8,

    /// The account the address is being added to. `None` for the staff
    /// bootstrap code, which never confirms an account email addition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<Uuid>,

    /// A newer code for the same account and address replaced this one. It
    /// is never accepted again but kept until it expires.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub superseded: bool,
}

impl EmailOwnershipTokenMeta {
    pub fn new(email: Email) -> Self {
        Self {
            email,
            code: format!("{:06}", random::<u32>() % 1_000_000),
            failed_attempts: 0,
            account_id: None,
            superseded: false,
        }
    }

    /// An 8-digit code confirming the addition of `email` to `account_id`.
    pub fn new_for_account(email: Email, account_id: Uuid) -> Self {
        Self {
            email,
            code: format!("{:08}", random::<u32>() % 100_000_000),
            failed_attempts: 0,
            account_id: Some(account_id),
            superseded: false,
        }
    }

    pub fn code_matches(&self, candidate: &str) -> bool {
        self.code.as_bytes().ct_eq(candidate.as_bytes()).into()
    }

    /// Count one failed attempt. Returns `true` when the record has run out
    /// of attempts and must be discarded.
    pub fn register_failed_attempt(&mut self) -> bool {
        self.failed_attempts = self.failed_attempts.saturating_add(1);
        self.is_exhausted()
    }

    /// The record ran out of attempts: its code is never accepted again.
    pub fn is_exhausted(&self) -> bool {
        self.failed_attempts >= MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS
    }

    /// The record may still be consumed and is penalized by wrong codes:
    /// neither exhausted nor superseded.
    pub fn is_consumable(&self) -> bool {
        !self.is_exhausted() && !self.superseded
    }

    /// Whether an exhausted record is deleted. An account email code is
    /// kept until it expires instead, so it still counts toward the request
    /// throttle: deleting it would let a caller request a new code right
    /// after spending the attempts of the previous one.
    pub fn is_deleted_when_exhausted(&self) -> bool {
        self.account_id.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::email::Email;

    fn test_email() -> Email {
        Email {
            username: "test".to_string(),
            domain: "example.com".to_string(),
        }
    }

    #[test]
    fn test_email_ownership_token_meta_fields() {
        let meta = EmailOwnershipTokenMeta::new(test_email());

        assert_eq!(meta.email.username, "test");
        assert_eq!(meta.email.domain, "example.com");
        assert_eq!(meta.code.len(), 6);
        assert!(
            meta.code.chars().all(|c| c.is_ascii_digit()),
            "code must be all digits"
        );
    }

    #[test]
    fn test_email_ownership_token_meta_code_always_six_digits() {
        let email = test_email();
        for _ in 0..50 {
            let meta = EmailOwnershipTokenMeta::new(email.clone());
            assert_eq!(
                meta.code.len(),
                6,
                "code must always be exactly 6 digits"
            );
            assert!(
                meta.code.parse::<u32>().is_ok(),
                "code must be parseable as u32"
            );
        }
    }

    #[test]
    fn test_email_ownership_token_meta_serialization_round_trip() {
        let meta = EmailOwnershipTokenMeta::new(test_email());
        let json = serde_json::to_string(&meta).unwrap();
        let restored: EmailOwnershipTokenMeta =
            serde_json::from_str(&json).unwrap();

        assert_eq!(restored.email.username, meta.email.username);
        assert_eq!(restored.email.domain, meta.email.domain);
        assert_eq!(restored.code, meta.code);
        assert_eq!(restored.failed_attempts, 0);
    }

    #[test]
    fn test_email_ownership_token_meta_deserializes_records_without_attempts() {
        let restored: EmailOwnershipTokenMeta =
            serde_json::from_value(serde_json::json!({
                "email": { "username": "test", "domain": "example.com" },
                "code": "123456",
            }))
            .unwrap();

        assert_eq!(restored.failed_attempts, 0);
    }

    #[test]
    fn test_email_ownership_token_meta_code_matches_only_exact_code() {
        let meta = EmailOwnershipTokenMeta::new(test_email());
        let wrong = format!(
            "{:06}",
            (meta.code.parse::<u32>().unwrap() + 1) % 1_000_000
        );

        assert!(meta.code_matches(&meta.code));
        assert!(!meta.code_matches(&wrong));
        assert!(!meta.code_matches(""));
        assert!(!meta.code_matches(&format!("{}0", meta.code)));
    }

    #[test]
    fn test_email_ownership_token_meta_exhausts_after_max_attempts() {
        let mut meta = EmailOwnershipTokenMeta::new(test_email());

        for _ in 1..MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS {
            assert!(!meta.register_failed_attempt());
        }

        assert!(meta.register_failed_attempt());
    }

    #[test]
    fn test_bootstrap_meta_serializes_without_account_id() {
        let meta = EmailOwnershipTokenMeta::new(test_email());
        let json = serde_json::to_value(&meta).unwrap();

        assert!(json.get("accountId").is_none(), "json: {json}");

        let restored: EmailOwnershipTokenMeta =
            serde_json::from_value(json).unwrap();

        assert_eq!(restored.account_id, None);
    }

    #[test]
    fn test_account_meta_round_trips_account_id() {
        let account_id = Uuid::new_v4();
        let meta =
            EmailOwnershipTokenMeta::new_for_account(test_email(), account_id);
        let json = serde_json::to_value(&meta).unwrap();

        assert_eq!(json["accountId"], account_id.to_string());

        let restored: EmailOwnershipTokenMeta =
            serde_json::from_value(json).unwrap();

        assert_eq!(restored.account_id, Some(account_id));
        assert_eq!(restored.code, meta.code);
    }

    #[test]
    fn test_account_meta_code_always_eight_digits() {
        for _ in 0..50 {
            let meta = EmailOwnershipTokenMeta::new_for_account(
                test_email(),
                Uuid::new_v4(),
            );

            assert_eq!(meta.code.len(), 8, "code: {}", meta.code);
            assert!(meta.code.chars().all(|c| c.is_ascii_digit()));
        }
    }

    #[test]
    fn test_meta_omits_superseded_until_set() {
        let mut meta =
            EmailOwnershipTokenMeta::new_for_account(test_email(), Uuid::nil());
        let json = serde_json::to_value(&meta).unwrap();

        assert!(json.get("superseded").is_none(), "json: {json}");
        assert!(meta.is_consumable());

        meta.superseded = true;
        let json = serde_json::to_value(&meta).unwrap();

        assert_eq!(json["superseded"], true);

        let restored: EmailOwnershipTokenMeta =
            serde_json::from_value(json).unwrap();

        assert!(restored.superseded);
        assert!(!restored.is_consumable());
    }

    #[test]
    fn test_meta_without_superseded_reads_as_live() {
        let restored: EmailOwnershipTokenMeta =
            serde_json::from_value(serde_json::json!({
                "email": { "username": "test", "domain": "example.com" },
                "code": "12345678",
                "failedAttempts": 1,
                "accountId": Uuid::nil(),
            }))
            .unwrap();

        assert!(!restored.superseded);
        assert!(restored.is_consumable());
    }

    #[test]
    fn test_email_ownership_token_meta_ignores_legacy_display_token() {
        let restored: EmailOwnershipTokenMeta =
            serde_json::from_value(serde_json::json!({
                "email": { "username": "test", "domain": "example.com" },
                "token": null,
                "code": "123456",
                "failedAttempts": 2,
            }))
            .unwrap();

        assert_eq!(restored.code, "123456");
        assert_eq!(restored.failed_attempts, 2);
    }
}

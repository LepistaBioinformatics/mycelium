use super::MAX_FAILED_HOSTED_LOGIN_ATTEMPTS;
use crate::domain::dtos::{email::Email, totp_secret_digest::TotpSecretDigest};

use serde::{Deserialize, Serialize};

/// What the user must do with an authenticator app before the login is
/// authorized.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum HostedLoginSecondFactorStage {
    /// Type a code from the authenticator already enrolled.
    Challenge,

    /// Enroll an authenticator, then type its first code.
    Enrollment,
}

/// Pending second factor of a hosted login whose email code was verified.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostedLoginSecondFactor {
    pub email: Email,
    pub stage: HostedLoginSecondFactorStage,

    /// Attempts reserved so far. Charged before the TOTP code is checked,
    /// so a right code also counts.
    pub failed_attempts: u8,

    /// SHA-256 of the secret this session generated (Enrollment only).
    pub enrollment_secret_digest: Option<TotpSecretDigest>,
}

impl HostedLoginSecondFactor {
    pub fn new(email: Email, stage: HostedLoginSecondFactorStage) -> Self {
        Self {
            email,
            stage,
            failed_attempts: 0,
            enrollment_secret_digest: None,
        }
    }

    pub fn is_exhausted(&self) -> bool {
        self.failed_attempts >= MAX_FAILED_HOSTED_LOGIN_ATTEMPTS
    }

    /// Charge one attempt before a TOTP code is checked. Returns `false`
    /// when no attempt is left; at most `MAX_FAILED_HOSTED_LOGIN_ATTEMPTS`
    /// reservations ever succeed.
    pub fn reserve_attempt(&mut self) -> bool {
        if self.is_exhausted() {
            return false;
        }

        self.failed_attempts += 1;
        true
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn second_factor() -> HostedLoginSecondFactor {
        HostedLoginSecondFactor::new(
            Email {
                username: "user".to_string(),
                domain: "example.com".to_string(),
            },
            HostedLoginSecondFactorStage::Challenge,
        )
    }

    #[test]
    fn reserve_attempt_exhausts_at_max_attempts() {
        let mut second_factor = second_factor();

        for _ in 0..MAX_FAILED_HOSTED_LOGIN_ATTEMPTS {
            assert!(!second_factor.is_exhausted());
            assert!(second_factor.reserve_attempt());
        }

        assert!(second_factor.is_exhausted());
        assert!(!second_factor.reserve_attempt());
        assert_eq!(
            second_factor.failed_attempts,
            MAX_FAILED_HOSTED_LOGIN_ATTEMPTS
        );
    }

    #[test]
    fn stage_serializes_camel_case() -> Result<(), serde_json::Error> {
        let json = serde_json::to_value(second_factor())?;

        assert_eq!(json["stage"], "challenge");
        assert_eq!(json["failedAttempts"], 0);
        assert!(json["enrollmentSecretDigest"].is_null());

        Ok(())
    }
}

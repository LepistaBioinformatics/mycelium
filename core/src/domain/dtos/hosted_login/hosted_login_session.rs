use super::{
    generate_hosted_login_secret, HostedLoginAuthorization,
    HostedLoginCodeOutcome, HostedLoginEmailCode, HostedLoginRequest,
    HostedLoginSecondFactor, HostedLoginSecondFactorStage,
};
use crate::domain::dtos::{
    login_tracking::LoginClientContext, totp_secret_digest::TotpSecretDigest,
};

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

/// Server-side state of one hosted login, bound to the browser by a cookie
/// holding `session_id`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostedLoginSession {
    pub session_id: String,
    pub csrf_token: String,
    pub request: HostedLoginRequest,

    /// Set once, when the user submits the email.
    pub email_code: Option<HostedLoginEmailCode>,

    /// Set when the code is verified; exchanged once at the token endpoint.
    pub authorization: Option<HostedLoginAuthorization>,

    /// Set when the code is verified but the account must still pass a TOTP
    /// second factor. Absent in sessions created before this stage existed.
    #[serde(default)]
    pub second_factor: Option<HostedLoginSecondFactor>,

    /// Device, IP and user agent of the browser that submitted the email,
    /// recorded when the login completes. Absent in sessions created before
    /// login tracking existed.
    #[serde(default)]
    pub client_context: Option<LoginClientContext>,
}

impl HostedLoginSession {
    pub fn new(request: HostedLoginRequest) -> Self {
        Self {
            session_id: generate_hosted_login_secret(),
            csrf_token: generate_hosted_login_secret(),
            request,
            email_code: None,
            authorization: None,
            second_factor: None,
            client_context: None,
        }
    }

    /// Bind the emailed code and the browser that asked for it.
    pub fn attach_email_code(
        &mut self,
        email_code: HostedLoginEmailCode,
        client_context: LoginClientContext,
    ) {
        self.email_code = Some(email_code);
        self.client_context = Some(client_context);
    }

    /// Whether the session already received its single code.
    pub fn code_already_sent(&self) -> bool {
        self.email_code.is_some()
            || self.authorization.is_some()
            || self.second_factor.is_some()
    }

    pub fn csrf_matches(&self, candidate: &str) -> bool {
        self.csrf_token
            .as_bytes()
            .ct_eq(candidate.as_bytes())
            .into()
    }

    /// Apply a typed code. On success the emailed code is replaced, so it
    /// cannot be used again: by the pending `second_factor` stage when one is
    /// given, otherwise by an authorization holding `authorization_code`. On
    /// failure an attempt is counted.
    pub fn check_code(
        &mut self,
        code: &str,
        authorization_code: String,
        second_factor: Option<HostedLoginSecondFactorStage>,
    ) -> HostedLoginCodeOutcome {
        let Some(email_code) = self.email_code.as_mut() else {
            return HostedLoginCodeOutcome::NoCodeSent;
        };

        if email_code.is_exhausted() {
            return HostedLoginCodeOutcome::Exhausted;
        }

        if email_code.code_matches(code) {
            return self.accept_email_code(authorization_code, second_factor);
        }

        if email_code.register_failed_attempt() {
            return HostedLoginCodeOutcome::Exhausted;
        }

        HostedLoginCodeOutcome::Rejected
    }

    /// Issue the authorization once the pending second factor is passed.
    /// Returns `false` when no second factor is pending.
    pub fn complete_second_factor(
        &mut self,
        authorization_code: String,
    ) -> bool {
        let Some(second_factor) = self.second_factor.take() else {
            return false;
        };

        self.authorization = Some(HostedLoginAuthorization {
            code: authorization_code,
            email: second_factor.email,
        });
        true
    }

    /// The second factor still to be passed, if attempts are left.
    pub fn pending_second_factor(&self) -> Option<&HostedLoginSecondFactor> {
        self.second_factor
            .as_ref()
            .filter(|second_factor| !second_factor.is_exhausted())
    }

    /// Charge one second-factor attempt before the TOTP code is checked.
    /// Returns `false` when no second factor is pending or no attempt is
    /// left.
    pub fn reserve_second_factor_attempt(&mut self) -> bool {
        let Some(second_factor) = self.second_factor.as_mut() else {
            return false;
        };

        second_factor.reserve_attempt()
    }

    /// Remember the secret this session generated for enrollment. Returns
    /// `false` unless an enrollment with attempts left is pending.
    pub fn set_enrollment_secret_digest(
        &mut self,
        digest: TotpSecretDigest,
    ) -> bool {
        let Some(second_factor) = self.pending_enrollment() else {
            return false;
        };

        second_factor.enrollment_secret_digest = Some(digest);
        true
    }

    fn pending_enrollment(&mut self) -> Option<&mut HostedLoginSecondFactor> {
        self.second_factor.as_mut().filter(|second_factor| {
            second_factor.stage == HostedLoginSecondFactorStage::Enrollment
                && !second_factor.is_exhausted()
        })
    }

    fn accept_email_code(
        &mut self,
        authorization_code: String,
        second_factor: Option<HostedLoginSecondFactorStage>,
    ) -> HostedLoginCodeOutcome {
        let Some(email_code) = self.email_code.take() else {
            return HostedLoginCodeOutcome::NoCodeSent;
        };

        if let Some(stage) = second_factor {
            self.second_factor =
                Some(HostedLoginSecondFactor::new(email_code.email, stage));
            return HostedLoginCodeOutcome::SecondFactorRequired;
        }

        self.authorization = Some(HostedLoginAuthorization {
            code: authorization_code,
            email: email_code.email,
        });
        HostedLoginCodeOutcome::Verified
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{
        email::Email, hosted_login::MAX_FAILED_HOSTED_LOGIN_ATTEMPTS,
    };

    fn session_with_code() -> HostedLoginSession {
        let mut session = HostedLoginSession::new(HostedLoginRequest {
            client_id: "webapp".to_string(),
            redirect_uri: "https://app.example.com/callback".to_string(),
            state: "xyz".to_string(),
            code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
                .to_string(),
        });

        session.email_code = Some(HostedLoginEmailCode::new(Email {
            username: "user".to_string(),
            domain: "example.com".to_string(),
        }));

        session
    }

    fn wrong_code(session: &HostedLoginSession) -> String {
        let code = &session.email_code.as_ref().unwrap().code;

        format!("{:06}", (code.parse::<u32>().unwrap() + 1) % 1_000_000)
    }

    #[test]
    fn new_session_has_distinct_secrets() {
        let session = session_with_code();

        assert_ne!(session.session_id, session.csrf_token);
        assert!(session.csrf_matches(&session.csrf_token.clone()));
        assert!(!session.csrf_matches(""));
    }

    #[test]
    fn right_code_issues_authorization_code() {
        let mut session = session_with_code();
        let code = session.email_code.as_ref().unwrap().code.clone();

        let outcome = session.check_code(&code, "auth-code".to_string(), None);

        assert_eq!(outcome, HostedLoginCodeOutcome::Verified);
        let authorization = session.authorization.clone().unwrap();
        assert_eq!(authorization.code, "auth-code");
        assert_eq!(authorization.email.email(), "user@example.com");
        assert!(session.email_code.is_none());
        assert!(session.code_already_sent());
    }

    #[test]
    fn wrong_codes_exhaust_the_session() {
        let mut session = session_with_code();
        let wrong = wrong_code(&session);

        for _ in 1..MAX_FAILED_HOSTED_LOGIN_ATTEMPTS {
            assert_eq!(
                session.check_code(&wrong, "auth-code".to_string(), None),
                HostedLoginCodeOutcome::Rejected
            );
        }

        assert_eq!(
            session.check_code(&wrong, "auth-code".to_string(), None),
            HostedLoginCodeOutcome::Exhausted
        );
        assert!(session.authorization.is_none());

        // Once exhausted, even the right code is refused
        let right = session.email_code.as_ref().unwrap().code.clone();
        assert_eq!(
            session.check_code(&right, "auth-code".to_string(), None),
            HostedLoginCodeOutcome::Exhausted
        );
        assert!(session.authorization.is_none());
    }

    #[test]
    fn session_without_code_cannot_be_verified() {
        let mut session = session_with_code();
        session.email_code = None;

        assert_eq!(
            session.check_code("123456", "auth-code".to_string(), None),
            HostedLoginCodeOutcome::NoCodeSent
        );
    }
    #[test]
    fn right_code_with_stage_defers_authorization() {
        let mut session = session_with_code();
        let code = session.email_code.as_ref().unwrap().code.clone();

        let outcome = session.check_code(
            &code,
            "auth-code".to_string(),
            Some(HostedLoginSecondFactorStage::Enrollment),
        );

        assert_eq!(outcome, HostedLoginCodeOutcome::SecondFactorRequired);
        assert!(session.authorization.is_none());
        assert!(session.email_code.is_none());
        let second_factor = session.second_factor.clone().unwrap();
        assert_eq!(
            second_factor.stage,
            HostedLoginSecondFactorStage::Enrollment
        );
        assert_eq!(second_factor.email.email(), "user@example.com");
        assert_eq!(second_factor.failed_attempts, 0);
        assert!(second_factor.enrollment_secret_digest.is_none());
        assert!(session.code_already_sent());

        // The emailed code cannot be replayed
        assert_eq!(
            session.check_code(&code, "auth-code".to_string(), None),
            HostedLoginCodeOutcome::NoCodeSent
        );
    }

    #[test]
    fn wrong_code_with_stage_sets_no_stage() {
        let mut session = session_with_code();
        let wrong = wrong_code(&session);

        let outcome = session.check_code(
            &wrong,
            "auth-code".to_string(),
            Some(HostedLoginSecondFactorStage::Challenge),
        );

        assert_eq!(outcome, HostedLoginCodeOutcome::Rejected);
        assert!(session.second_factor.is_none());
        assert!(session.email_code.is_some());
    }

    #[test]
    fn completing_second_factor_issues_authorization() {
        let mut session = session_with_code();
        let code = session.email_code.as_ref().unwrap().code.clone();
        session.check_code(
            &code,
            "unused".to_string(),
            Some(HostedLoginSecondFactorStage::Challenge),
        );

        assert!(session.complete_second_factor("auth-code".to_string()));

        let authorization = session.authorization.clone().unwrap();
        assert_eq!(authorization.code, "auth-code");
        assert_eq!(authorization.email.email(), "user@example.com");
        assert!(session.second_factor.is_none());
        assert!(!session.complete_second_factor("again".to_string()));
    }

    #[test]
    fn session_without_second_factor_cannot_complete_it() {
        let mut session = session_with_code();

        assert!(!session.complete_second_factor("auth-code".to_string()));
        assert!(session.authorization.is_none());
    }

    #[test]
    fn session_json_without_second_factor_deserializes(
    ) -> Result<(), serde_json::Error> {
        let mut json = serde_json::to_value(session_with_code())?;
        json.as_object_mut().unwrap().remove("secondFactor");

        let session: HostedLoginSession = serde_json::from_value(json)?;

        assert!(session.second_factor.is_none());
        assert!(session.email_code.is_some());

        Ok(())
    }
    #[test]
    fn attaching_the_code_records_the_client_context() {
        let mut session = session_with_code();
        session.email_code = None;
        let context = LoginClientContext {
            ip: Some("203.0.113.7".parse().unwrap()),
            ..LoginClientContext::default()
        };

        session.attach_email_code(
            HostedLoginEmailCode::new(Email {
                username: "user".to_string(),
                domain: "example.com".to_string(),
            }),
            context.clone(),
        );

        assert!(session.email_code.is_some());
        assert_eq!(session.client_context, Some(context));
    }

    #[test]
    fn session_json_round_trips_the_client_context(
    ) -> Result<(), serde_json::Error> {
        let mut session = session_with_code();
        session.client_context = Some(LoginClientContext {
            ip: Some("2001:db8::1".parse().unwrap()),
            ..LoginClientContext::default()
        });

        let json = serde_json::to_value(&session)?;
        let restored: HostedLoginSession = serde_json::from_value(json)?;

        assert_eq!(restored, session);

        Ok(())
    }

    #[test]
    fn session_json_without_client_context_deserializes(
    ) -> Result<(), serde_json::Error> {
        let mut json = serde_json::to_value(session_with_code())?;
        json.as_object_mut().unwrap().remove("clientContext");

        let session: HostedLoginSession = serde_json::from_value(json)?;

        assert!(session.client_context.is_none());

        Ok(())
    }

    fn session_in_stage(
        stage: HostedLoginSecondFactorStage,
    ) -> HostedLoginSession {
        let mut session = session_with_code();
        let code = session.email_code.as_ref().unwrap().code.clone();
        session.check_code(&code, "unused".to_string(), Some(stage));
        session
    }

    #[test]
    fn second_factor_attempts_need_a_pending_stage() {
        let mut session = session_with_code();
        assert!(!session.reserve_second_factor_attempt());

        let mut session =
            session_in_stage(HostedLoginSecondFactorStage::Challenge);
        for _ in 0..MAX_FAILED_HOSTED_LOGIN_ATTEMPTS {
            assert!(session.reserve_second_factor_attempt());
        }
        assert!(!session.reserve_second_factor_attempt());

        // The last reserved attempt may still complete the login
        assert!(session.complete_second_factor("auth-code".to_string()));
    }

    #[test]
    fn exhausted_second_factor_is_no_longer_pending() {
        assert!(session_with_code().pending_second_factor().is_none());

        let mut session =
            session_in_stage(HostedLoginSecondFactorStage::Enrollment);
        assert!(session.pending_second_factor().is_some());

        while session.reserve_second_factor_attempt() {}

        assert!(session.pending_second_factor().is_none());
    }

    #[test]
    fn enrollment_digest_is_set_only_during_enrollment() {
        let digest = TotpSecretDigest::of_secret("JBSWY3DPEHPK3PXP");

        let mut challenge =
            session_in_stage(HostedLoginSecondFactorStage::Challenge);
        assert!(!challenge.set_enrollment_secret_digest(digest.clone()));

        let mut enrollment =
            session_in_stage(HostedLoginSecondFactorStage::Enrollment);
        assert!(enrollment.set_enrollment_secret_digest(digest.clone()));
        assert_eq!(
            enrollment
                .second_factor
                .as_ref()
                .unwrap()
                .enrollment_secret_digest,
            Some(digest)
        );
    }
}

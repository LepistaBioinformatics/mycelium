use super::{
    check_hosted_login_totp_code::check_hosted_login_totp_code,
    HOSTED_LOGIN_AUTHORIZATION_CODE_TTL_SECONDS,
};
use crate::{
    domain::{
        dtos::{
            email::Email,
            hosted_login::{
                generate_hosted_login_secret, HostedLoginSecondFactorCheck,
                HostedLoginSession,
            },
            native_error_codes::NativeErrorCodes,
            user::User,
        },
        entities::{
            EncryptionKeyFetching, HostedLoginSessionFetching,
            HostedLoginSessionInvalidation, UserFetching, UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::role_scoped::beginner::user::resolve_second_factor_holder,
};

use chrono::{Duration, Local};
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// Check the TOTP code typed on the hosted login second-factor page.
///
/// An attempt is charged before the code is checked, so parallel guesses
/// stay bounded. A Challenge checks the user's verified secret. An
/// Enrollment checks the user's unverified secret only when it is the one
/// this session showed (same digest), and marks it verified before the
/// session is authorized. A secret that cannot be decrypted is an error and
/// never authorizes.
#[tracing::instrument(name = "verify_hosted_login_totp", skip_all)]
pub async fn verify_hosted_login_totp(
    session_id: String,
    csrf_token: String,
    code: String,
    life_cycle_settings: &AccountLifeCycle,
    session_fetching_repo: Box<&dyn HostedLoginSessionFetching>,
    session_invalidation_repo: Box<&dyn HostedLoginSessionInvalidation>,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<HostedLoginSecondFactorCheck, MappedErrors> {
    let Some(session) = reserve_attempt(
        &session_id,
        &csrf_token,
        session_fetching_repo,
        Box::new(*session_invalidation_repo),
    )
    .await?
    else {
        return Ok(HostedLoginSecondFactorCheck::NotFound);
    };

    let Some(second_factor) = session.second_factor.clone() else {
        return Ok(HostedLoginSecondFactorCheck::NotFound);
    };

    let user =
        not_redacted_user(second_factor.email.clone(), user_fetching_repo)
            .await?;

    if !check_hosted_login_totp_code(
        &user,
        &code,
        second_factor,
        life_cycle_settings,
        user_updating_repo,
        encryption_key_fetching_repo,
    )
    .await?
    {
        return Ok(HostedLoginSecondFactorCheck::Rejected(session));
    }

    complete(&session_id, session_invalidation_repo).await
}

/// CSRF first, so a forged POST cannot burn attempts. The stage is read
/// from the session as reserved, not as fetched before.
async fn reserve_attempt(
    session_id: &str,
    csrf_token: &str,
    session_fetching_repo: Box<&dyn HostedLoginSessionFetching>,
    session_invalidation_repo: Box<&dyn HostedLoginSessionInvalidation>,
) -> Result<Option<HostedLoginSession>, MappedErrors> {
    let FetchResponseKind::Found(session) =
        session_fetching_repo.get_by_session_id(session_id).await?
    else {
        return Ok(None);
    };

    if !session.csrf_matches(csrf_token) {
        return use_case_err("Invalid CSRF token")
            .with_code(NativeErrorCodes::MYC00008)
            .with_exp_true()
            .as_error();
    }

    match session_invalidation_repo
        .reserve_second_factor_attempt(session_id)
        .await?
    {
        FetchResponseKind::Found(reserved) => Ok(Some(reserved)),
        FetchResponseKind::NotFound(_) => Ok(None),
    }
}

/// The second factor holder of the address that signs in: the account's
/// principal when the address is a secondary one.
async fn not_redacted_user(
    email: Email,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<User, MappedErrors> {
    match user_fetching_repo
        .get_not_redacted_user_by_email(email.clone())
        .await?
    {
        FetchResponseKind::Found(user) => {
            resolve_second_factor_holder(user, user_fetching_repo).await
        }
        FetchResponseKind::NotFound(_) => use_case_err(format!(
            "User of the hosted login second factor not found: {}",
            email.email()
        ))
        .as_error(),
    }
}

/// `NotFound` when the session expired while the code was checked.
async fn complete(
    session_id: &str,
    session_invalidation_repo: Box<&dyn HostedLoginSessionInvalidation>,
) -> Result<HostedLoginSecondFactorCheck, MappedErrors> {
    match session_invalidation_repo
        .complete_second_factor(
            session_id,
            generate_hosted_login_secret(),
            Local::now()
                + Duration::seconds(
                    HOSTED_LOGIN_AUTHORIZATION_CODE_TTL_SECONDS,
                ),
        )
        .await?
    {
        FetchResponseKind::Found(session) => {
            Ok(HostedLoginSecondFactorCheck::Verified(session))
        }
        FetchResponseKind::NotFound(_) => {
            Ok(HostedLoginSecondFactorCheck::NotFound)
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::{
                hosted_login::{
                    HostedLoginEmailCode, HostedLoginRequest,
                    HostedLoginSecondFactorStage,
                },
                totp_secret_digest::TotpSecretDigest,
                user::{MultiFactorAuthentication, Totp},
            },
            entities::{
                MockEncryptionKeyFetching, MockHostedLoginSessionFetching,
                MockHostedLoginSessionInvalidation, MockUserFetching,
                MockUserUpdating,
            },
        },
        models::{HmacSecretEntry, HmacSecretSet},
        use_cases::shared::totp::{
            build_totp_generator, provision_pending_totp,
        },
    };

    use mockall::Sequence;
    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::UpdatingResponseKind;
    use std::sync::{Arc, Mutex};
    use uuid::Uuid;

    const DEK: [u8; 32] = [7; 32];
    const OTHER_DEK: [u8; 32] = [9; 32];

    // ? -----------------------------------------------------------------------
    // ? Fixtures
    // ? -----------------------------------------------------------------------

    fn life_cycle() -> AccountLifeCycle {
        AccountLifeCycle {
            domain_name: SecretResolver::Value("example.com".to_string()),
            domain_url: None,
            locale: None,
            token_expiration: SecretResolver::Value(3600),
            noreply_name: None,
            noreply_email: SecretResolver::Value(
                "noreply@example.com".to_string(),
            ),
            support_name: None,
            support_email: SecretResolver::Value(
                "support@example.com".to_string(),
            ),
            token_secret: SecretResolver::Value(Uuid::new_v4().to_string()),
            hmac_primary_version: 1,
            hmac_secrets: HmacSecretSet::new(vec![HmacSecretEntry {
                version: 1,
                secret: SecretResolver::Value("test-hmac".to_string()),
            }]),
            staff_bootstrap_secret: None,
            post_quantum_signatures: Default::default(),
        }
    }

    fn email() -> Email {
        Email::from_string("user-01@example.com".to_string()).unwrap()
    }

    fn session_in(
        stage: HostedLoginSecondFactorStage,
        digest: Option<TotpSecretDigest>,
    ) -> HostedLoginSession {
        let mut session = HostedLoginSession::new(HostedLoginRequest {
            client_id: "webapp".to_string(),
            redirect_uri: "https://app.example.com/callback".to_string(),
            state: "xyz".to_string(),
            code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
                .to_string(),
        });
        let email_code = HostedLoginEmailCode::new(email());
        let code = email_code.code.clone();
        session.email_code = Some(email_code);
        session.check_code(&code, "unused".to_string(), Some(stage));
        if let Some(digest) = digest {
            session.set_enrollment_secret_digest(digest);
        }
        session
    }

    fn dek_repo(dek: [u8; 32]) -> MockEncryptionKeyFetching {
        let mut repo = MockEncryptionKeyFetching::new();
        repo.expect_get_or_provision_dek()
            .withf(|tenant_id, _| tenant_id.is_none())
            .returning(move |_, _| Ok(dek));
        repo
    }

    /// A user holding an unverified (or verified) secret, the plaintext
    /// secret and its digest.
    async fn user_with_secret(
        verified: bool,
    ) -> (User, String, TotpSecretDigest) {
        let stored = Arc::new(Mutex::new(None));
        let captured = stored.clone();
        let mut updating = MockUserUpdating::new();
        updating.expect_update_mfa().returning(move |_, mfa| {
            *captured.lock().unwrap() = Some(mfa);
            Ok(UpdatingResponseKind::Updated(true))
        });
        let mut user = User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            email(),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            None,
        );
        let pending = provision_pending_totp(
            &user,
            false,
            &life_cycle(),
            Box::new(&updating),
            Box::new(&dek_repo(DEK)),
        )
        .await
        .unwrap();
        let MultiFactorAuthentication { totp } =
            stored.lock().unwrap().clone().unwrap();
        let Totp::Enabled { issuer, secret, .. } = totp else {
            panic!("expected an enabled TOTP");
        };
        user.with_mfa(MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified,
                issuer,
                secret,
                last_verified_step: None,
            },
        });
        let plaintext = pending
            .otpauth_url
            .split("secret=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap()
            .to_string();

        (user, plaintext, pending.secret_digest)
    }

    fn current_code(secret: &str) -> String {
        build_totp_generator(secret, &email())
            .unwrap()
            .generate_current()
            .unwrap()
    }

    fn wrong_code(secret: &str) -> String {
        let generator = build_totp_generator(secret, &email()).unwrap();
        let step = chrono::Utc::now().timestamp() as u64;
        let window = [step - 30, step, step + 30, step + 60]
            .map(|time| generator.generate(time));

        ["000000", "111111", "222222", "333333", "444444"]
            .into_iter()
            .find(|candidate| !window.contains(&candidate.to_string()))
            .unwrap()
            .to_string()
    }

    fn fetching(session: HostedLoginSession) -> MockHostedLoginSessionFetching {
        let mut repo = MockHostedLoginSessionFetching::new();
        repo.expect_get_by_session_id()
            .returning(move |_| Ok(FetchResponseKind::Found(session.clone())));
        repo
    }

    fn reserving(
        session: HostedLoginSession,
        completions: usize,
    ) -> MockHostedLoginSessionInvalidation {
        let mut repo = MockHostedLoginSessionInvalidation::new();
        let reserved = session.clone();
        repo.expect_reserve_second_factor_attempt()
            .times(1)
            .returning(move |_| Ok(FetchResponseKind::Found(reserved.clone())));
        expect_completion(&mut repo, session, completions);
        repo
    }

    fn expect_completion(
        repo: &mut MockHostedLoginSessionInvalidation,
        session: HostedLoginSession,
        times: usize,
    ) {
        repo.expect_complete_second_factor()
            .times(times)
            .withf(|_, authorization_code, expires| {
                let ttl = *expires - Local::now();
                authorization_code.len() == 43
                    && ttl <= Duration::seconds(60)
                    && ttl > Duration::seconds(50)
            })
            .returning(move |_, code, _| {
                let mut completed = session.clone();
                completed.complete_second_factor(code);
                Ok(FetchResponseKind::Found(completed))
            });
    }

    fn users(user: User) -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email()
            .returning(move |_| Ok(FetchResponseKind::Found(user.clone())));
        repo
    }

    fn current_step() -> u64 {
        chrono::Utc::now().timestamp() as u64 / 30
    }

    fn encrypted_secret(user: &User) -> Option<String> {
        let Totp::Enabled { secret, .. } = user.mfa().totp else {
            panic!("expected an enabled TOTP");
        };
        secret
    }

    fn with_last_verified_step(user: &mut User, step: u64) {
        let Totp::Enabled {
            verified,
            issuer,
            secret,
            ..
        } = user.mfa().totp
        else {
            panic!("expected an enabled TOTP");
        };
        user.with_mfa(MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified,
                issuer,
                secret,
                last_verified_step: Some(step),
            },
        });
    }

    /// The persisted TOTP is verified, keeps the stored (encrypted) secret
    /// and records the step of the accepted code.
    fn persists_step_of(
        user: &User,
    ) -> impl Fn(&MultiFactorAuthentication) -> bool {
        let expected_secret = encrypted_secret(user);
        let earliest = current_step() - 1;

        move |mfa| match &mfa.totp {
            Totp::Enabled {
                verified: true,
                secret,
                last_verified_step: Some(step),
                ..
            } => {
                *secret == expected_secret
                    && secret.as_deref().is_some_and(|s| s.starts_with("v2:"))
                    && *step >= earliest
                    && *step <= current_step() + 1
            }
            _ => false,
        }
    }

    /// Expects one conditional write of the accepted step, conditioned on
    /// the MFA `user` holds; `written` is what the store answers.
    fn persisting_step_of(user: &User, written: bool) -> MockUserUpdating {
        let persists_step = persists_step_of(user);
        let read_mfa = user.mfa();
        let mut repo = MockUserUpdating::new();
        repo.expect_update_mfa().times(0);
        repo.expect_compare_and_update_mfa()
            .times(1)
            .withf(move |_, expected, mfa| {
                *expected == read_mfa && persists_step(mfa)
            })
            .returning(move |_, _, _| Ok(written));
        repo
    }

    fn untouched_mfa() -> MockUserUpdating {
        let mut repo = MockUserUpdating::new();
        repo.expect_update_mfa().times(0);
        repo.expect_compare_and_update_mfa().times(0);
        repo
    }

    async fn verify(
        session: HostedLoginSession,
        code: String,
        invalidation: &MockHostedLoginSessionInvalidation,
        user: User,
        mfa: &MockUserUpdating,
        dek: [u8; 32],
    ) -> Result<HostedLoginSecondFactorCheck, MappedErrors> {
        verify_hosted_login_totp(
            "session".to_string(),
            session.csrf_token.clone(),
            code,
            &life_cycle(),
            Box::new(&fetching(session)),
            Box::new(invalidation),
            Box::new(&users(user)),
            Box::new(mfa),
            Box::new(&dek_repo(dek)),
        )
        .await
    }

    // ? -----------------------------------------------------------------------
    // ? Tests
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn right_challenge_code_issues_authorization_code(
    ) -> Result<(), MappedErrors> {
        let (user, secret, _) = user_with_secret(true).await;
        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);
        let mfa = persisting_step_of(&user, true);

        let check = verify(
            session.clone(),
            current_code(&secret),
            &reserving(session, 1),
            user,
            &mfa,
            DEK,
        )
        .await?;

        let HostedLoginSecondFactorCheck::Verified(verified) = check else {
            panic!("expected Verified, got {check:?}");
        };
        assert!(verified.authorization.is_some());
        assert!(verified.second_factor.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn right_enrollment_code_marks_totp_verified_before_completing(
    ) -> Result<(), MappedErrors> {
        let (user, secret, digest) = user_with_secret(false).await;
        let session =
            session_in(HostedLoginSecondFactorStage::Enrollment, Some(digest));
        let mut sequence = Sequence::new();
        let persists_step = persists_step_of(&user);
        let read_mfa = user.mfa();
        let mut mfa = MockUserUpdating::new();
        mfa.expect_compare_and_update_mfa()
            .times(1)
            .in_sequence(&mut sequence)
            .withf(move |_, expected, mfa| {
                *expected == read_mfa && persists_step(mfa)
            })
            .returning(|_, _, _| Ok(true));
        let mut invalidation = MockHostedLoginSessionInvalidation::new();
        let reserved = session.clone();
        invalidation
            .expect_reserve_second_factor_attempt()
            .times(1)
            .returning(move |_| Ok(FetchResponseKind::Found(reserved.clone())));
        let completed = session.clone();
        invalidation
            .expect_complete_second_factor()
            .times(1)
            .in_sequence(&mut sequence)
            .returning(move |_, _, _| {
                Ok(FetchResponseKind::Found(completed.clone()))
            });

        let check = verify(
            session,
            current_code(&secret),
            &invalidation,
            user,
            &mfa,
            DEK,
        )
        .await?;

        assert!(matches!(check, HostedLoginSecondFactorCheck::Verified(_)));
        Ok(())
    }

    #[tokio::test]
    async fn wrong_code_is_rejected_without_completing(
    ) -> Result<(), MappedErrors> {
        let (user, secret, _) = user_with_secret(true).await;
        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);

        let check = verify(
            session.clone(),
            wrong_code(&secret),
            &reserving(session, 0),
            user,
            &untouched_mfa(),
            DEK,
        )
        .await?;

        assert!(matches!(check, HostedLoginSecondFactorCheck::Rejected(_)));
        Ok(())
    }

    #[tokio::test]
    async fn challenge_with_mfa_changed_meanwhile_is_rejected_without_completing(
    ) -> Result<(), MappedErrors> {
        let (user, secret, _) = user_with_secret(true).await;
        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);
        let mfa = persisting_step_of(&user, false);

        let check = verify(
            session.clone(),
            current_code(&secret),
            &reserving(session, 0),
            user,
            &mfa,
            DEK,
        )
        .await?;

        assert!(matches!(check, HostedLoginSecondFactorCheck::Rejected(_)));
        Ok(())
    }

    #[tokio::test]
    async fn enrollment_with_mfa_changed_meanwhile_is_rejected_without_completing(
    ) -> Result<(), MappedErrors> {
        let (user, secret, digest) = user_with_secret(false).await;
        let session =
            session_in(HostedLoginSecondFactorStage::Enrollment, Some(digest));
        let mfa = persisting_step_of(&user, false);

        let check = verify(
            session.clone(),
            current_code(&secret),
            &reserving(session, 0),
            user,
            &mfa,
            DEK,
        )
        .await?;

        assert!(matches!(check, HostedLoginSecondFactorCheck::Rejected(_)));
        Ok(())
    }

    #[tokio::test]
    async fn replayed_challenge_code_is_rejected_without_completing(
    ) -> Result<(), MappedErrors> {
        let (mut user, secret, _) = user_with_secret(true).await;
        let code = current_code(&secret);
        with_last_verified_step(&mut user, current_step());
        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);

        let check = verify(
            session.clone(),
            code,
            &reserving(session, 0),
            user,
            &untouched_mfa(),
            DEK,
        )
        .await?;

        assert!(matches!(check, HostedLoginSecondFactorCheck::Rejected(_)));
        Ok(())
    }

    #[tokio::test]
    async fn enrollment_secret_not_shown_by_session_is_rejected(
    ) -> Result<(), MappedErrors> {
        let (user, secret, _) = user_with_secret(false).await;
        let session = session_in(
            HostedLoginSecondFactorStage::Enrollment,
            Some(TotpSecretDigest::of_secret("JBSWY3DPEHPK3PXP")),
        );

        let check = verify(
            session.clone(),
            current_code(&secret),
            &reserving(session, 0),
            user,
            &untouched_mfa(),
            DEK,
        )
        .await?;

        assert!(matches!(check, HostedLoginSecondFactorCheck::Rejected(_)));
        Ok(())
    }

    #[tokio::test]
    async fn exhausted_attempts_are_not_found() -> Result<(), MappedErrors> {
        let (user, secret, _) = user_with_secret(true).await;
        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);
        let mut invalidation = MockHostedLoginSessionInvalidation::new();
        invalidation
            .expect_reserve_second_factor_attempt()
            .returning(|_| Ok(FetchResponseKind::NotFound(None)));
        invalidation.expect_complete_second_factor().times(0);

        let check = verify(
            session,
            current_code(&secret),
            &invalidation,
            user,
            &untouched_mfa(),
            DEK,
        )
        .await?;

        assert_eq!(check, HostedLoginSecondFactorCheck::NotFound);
        Ok(())
    }

    #[tokio::test]
    async fn undecryptable_secret_is_err_and_never_completes() {
        let (user, secret, _) = user_with_secret(true).await;
        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);

        let result = verify(
            session.clone(),
            current_code(&secret),
            &reserving(session, 0),
            user,
            &untouched_mfa(),
            OTHER_DEK,
        )
        .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn wrong_csrf_spends_no_attempt() {
        let (user, secret, _) = user_with_secret(true).await;
        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);
        let mut invalidation = MockHostedLoginSessionInvalidation::new();
        invalidation.expect_reserve_second_factor_attempt().times(0);

        let result = verify_hosted_login_totp(
            "session".to_string(),
            "forged".to_string(),
            current_code(&secret),
            &life_cycle(),
            Box::new(&fetching(session)),
            Box::new(&invalidation),
            Box::new(&users(user)),
            Box::new(&untouched_mfa()),
            Box::new(&dek_repo(DEK)),
        )
        .await;

        assert!(result.unwrap_err().has_str_code("MYC00008"));
    }

    #[tokio::test]
    async fn secondary_address_passes_with_the_principal_totp(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let (mut principal, secret, _) = user_with_secret(true).await;
        principal.with_principal(true);
        principal.account = Some(mycelium_base::dtos::Parent::Id(account_id));
        let principal_id = principal.id;
        let mut secondary = User::new(
            Some(Uuid::new_v4()),
            "user-02".to_string(),
            Email::from_string("user-02@example.com".to_string())?,
            None,
            None,
            true,
            Local::now(),
            None,
            Some(mycelium_base::dtos::Parent::Id(account_id)),
            None,
        );
        secondary.with_principal(false);

        let mut users = users(secondary);
        let holder = principal.clone();
        users
            .expect_get_not_redacted_principal_of_account()
            .times(1)
            .withf(move |id| *id == account_id)
            .returning(move |_| Ok(FetchResponseKind::Found(holder.clone())));

        let persists_step = persists_step_of(&principal);
        let mut mfa = MockUserUpdating::new();
        mfa.expect_compare_and_update_mfa()
            .times(1)
            .withf(move |id, _, mfa| {
                Some(*id) == principal_id && persists_step(mfa)
            })
            .returning(|_, _, _| Ok(true));

        let session = session_in(HostedLoginSecondFactorStage::Challenge, None);
        let check = verify_hosted_login_totp(
            "session".to_string(),
            session.csrf_token.clone(),
            current_code(&secret),
            &life_cycle(),
            Box::new(&fetching(session.clone())),
            Box::new(&reserving(session, 1)),
            Box::new(&users),
            Box::new(&mfa),
            Box::new(&dek_repo(DEK)),
        )
        .await?;

        assert!(matches!(check, HostedLoginSecondFactorCheck::Verified(_)));
        Ok(())
    }
}

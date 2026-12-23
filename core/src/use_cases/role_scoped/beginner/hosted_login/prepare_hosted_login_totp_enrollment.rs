use super::session_pending_totp::session_pending_totp;
use crate::{
    domain::{
        dtos::{
            email::Email,
            ensured_principal_user::EnsuredPrincipalUser,
            hosted_login::{
                HostedLoginSecondFactor, HostedLoginSecondFactorStage,
                PreparedTotpEnrollment,
            },
        },
        entities::{
            EncryptionKeyFetching, HostedLoginSessionFetching,
            HostedLoginSessionUpdating, UserFetching, UserRegistration,
            UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::role_scoped::beginner::user::{
        ensure_principal_user_by_email, resolve_second_factor_holder,
    },
};

use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// The TOTP secret a hosted login session must enroll, with its QR code.
///
/// The first render of a session always provisions a fresh secret, so an
/// unverified secret stored earlier (by anyone) is never shown; the session
/// keeps only its digest. Later renders reuse the user's unverified secret
/// while its digest still matches, and provision a fresh one otherwise.
///
/// Two concurrent renders may leave the session digest and the user's
/// secret out of step. That is not repaired here: verification requires the
/// stored secret to match the session digest, so a mismatch is rejected and
/// the next render provisions a matching secret.
///
/// No secret when the session has no pending enrollment. The user is made
/// an active principal first; `principal_upgraded` reports it even when no
/// secret comes back.
#[tracing::instrument(name = "prepare_hosted_login_totp_enrollment", skip_all)]
pub async fn prepare_hosted_login_totp_enrollment(
    session_id: String,
    life_cycle_settings: &AccountLifeCycle,
    session_fetching_repo: Box<&dyn HostedLoginSessionFetching>,
    session_updating_repo: Box<&dyn HostedLoginSessionUpdating>,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_registration_repo: Box<&dyn UserRegistration>,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<PreparedTotpEnrollment, MappedErrors> {
    let Some(enrollment) =
        pending_enrollment(&session_id, session_fetching_repo).await?
    else {
        return Ok(PreparedTotpEnrollment {
            pending: None,
            principal_upgraded: false,
        });
    };

    let ensured = enrolling_user(
        enrollment.email,
        user_fetching_repo,
        user_registration_repo,
        Box::new(*user_updating_repo),
    )
    .await?;

    let pending = session_pending_totp(
        &session_id,
        &ensured.user,
        enrollment.enrollment_secret_digest,
        life_cycle_settings,
        session_updating_repo,
        user_updating_repo,
        encryption_key_fetching_repo,
    )
    .await?;

    Ok(PreparedTotpEnrollment {
        pending,
        principal_upgraded: ensured.upgraded,
    })
}

async fn pending_enrollment(
    session_id: &str,
    session_fetching_repo: Box<&dyn HostedLoginSessionFetching>,
) -> Result<Option<HostedLoginSecondFactor>, MappedErrors> {
    let FetchResponseKind::Found(session) =
        session_fetching_repo.get_by_session_id(session_id).await?
    else {
        return Ok(None);
    };

    Ok(session
        .pending_second_factor()
        .filter(|second_factor| {
            second_factor.stage == HostedLoginSecondFactorStage::Enrollment
        })
        .cloned())
}

/// Re-read after `ensure_principal_user_by_email`, whose created or
/// upgraded user may come back with the TOTP secret redacted. The secret
/// is enrolled on the second factor holder: the account's principal when
/// the address is a secondary one.
async fn enrolling_user(
    email: Email,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_registration_repo: Box<&dyn UserRegistration>,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<EnsuredPrincipalUser, MappedErrors> {
    let ensured = ensure_principal_user_by_email(
        email.clone(),
        Box::new(*user_fetching_repo),
        user_registration_repo,
        user_updating_repo,
    )
    .await?;

    match user_fetching_repo
        .get_not_redacted_user_by_email(email.clone())
        .await?
    {
        FetchResponseKind::Found(user) => Ok(EnsuredPrincipalUser {
            user: resolve_second_factor_holder(user, user_fetching_repo)
                .await?,
            upgraded: ensured.upgraded,
        }),
        FetchResponseKind::NotFound(_) => use_case_err(format!(
            "User vanished during TOTP enrollment: {}",
            email.email()
        ))
        .as_error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::{
                hosted_login::{
                    HostedLoginEmailCode, HostedLoginRequest,
                    HostedLoginSession,
                },
                pending_totp::PendingTotp,
                totp_secret_digest::TotpSecretDigest,
                user::{MultiFactorAuthentication, User},
            },
            entities::{
                MockEncryptionKeyFetching, MockHostedLoginSessionFetching,
                MockHostedLoginSessionUpdating, MockUserFetching,
                MockUserUpdating,
            },
        },
        models::{HmacSecretEntry, HmacSecretSet},
        use_cases::shared::totp::provision_pending_totp,
    };

    use async_trait::async_trait;
    use chrono::Local;
    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::{
        GetOrCreateResponseKind, UpdatingResponseKind,
    };
    use std::sync::{Arc, Mutex};
    use uuid::Uuid;

    const DEK: [u8; 32] = [7; 32];

    // ? -----------------------------------------------------------------------
    // ? Fixtures
    // ? -----------------------------------------------------------------------

    struct UnusedUserRegistration;

    #[async_trait]
    impl UserRegistration for UnusedUserRegistration {
        async fn get_or_create(
            &self,
            _: User,
        ) -> Result<GetOrCreateResponseKind<User>, MappedErrors> {
            unimplemented!()
        }

        async fn attach_secondary_user(
            &self,
            _: uuid::Uuid,
            _: crate::domain::dtos::email::Email,
        ) -> Result<
            crate::domain::dtos::secondary_user_attachment::SecondaryUserAttachment,
            mycelium_base::utils::errors::MappedErrors,
        >{
            unimplemented!()
        }
    }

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

    fn principal_user() -> User {
        User::new(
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
        )
        .with_principal(true)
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

    fn session_repo(
        session: HostedLoginSession,
    ) -> MockHostedLoginSessionFetching {
        let mut repo = MockHostedLoginSessionFetching::new();
        repo.expect_get_by_session_id()
            .returning(move |_| Ok(FetchResponseKind::Found(session.clone())));
        repo
    }

    fn system_dek_repo() -> MockEncryptionKeyFetching {
        let mut repo = MockEncryptionKeyFetching::new();
        repo.expect_get_or_provision_dek()
            .withf(|tenant_id, _| tenant_id.is_none())
            .returning(|_, _| Ok(DEK));
        repo
    }

    fn user_repo(user: User) -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email()
            .returning(move |_| Ok(FetchResponseKind::Found(user.clone())));
        repo
    }

    fn untouched_user_repo() -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email().times(0);
        repo
    }

    fn capturing_mfa_repo(
        times: usize,
        stored: Arc<Mutex<Option<MultiFactorAuthentication>>>,
    ) -> MockUserUpdating {
        let mut repo = MockUserUpdating::new();
        repo.expect_update_mfa()
            .times(times)
            .returning(move |_, mfa| {
                *stored.lock().unwrap() = Some(mfa);
                Ok(UpdatingResponseKind::Updated(true))
            });
        repo
    }

    fn digest_repo(
        times: usize,
        stored: Arc<Mutex<Option<TotpSecretDigest>>>,
    ) -> MockHostedLoginSessionUpdating {
        let mut repo = MockHostedLoginSessionUpdating::new();
        repo.expect_set_enrollment_secret_digest()
            .times(times)
            .returning(move |_, digest| {
                *stored.lock().unwrap() = Some(digest);
                Ok(FetchResponseKind::Found(session_in(
                    HostedLoginSecondFactorStage::Enrollment,
                    None,
                )))
            });
        repo
    }

    /// A user already holding an unverified secret, and that secret's
    /// digest.
    async fn user_with_pending_secret() -> (User, TotpSecretDigest) {
        let stored = Arc::new(Mutex::new(None));
        let mut user = principal_user();
        let pending = provision_pending_totp(
            &user,
            false,
            &life_cycle(),
            Box::new(&capturing_mfa_repo(1, stored.clone())),
            Box::new(&system_dek_repo()),
        )
        .await
        .unwrap();
        user.with_mfa(stored.lock().unwrap().clone().unwrap());

        (user, pending.secret_digest)
    }

    async fn prepare(
        session: HostedLoginSession,
        users: &MockUserFetching,
        mfa_repo: &MockUserUpdating,
        digests: &MockHostedLoginSessionUpdating,
    ) -> Result<PreparedTotpEnrollment, MappedErrors> {
        prepare_hosted_login_totp_enrollment(
            "session".to_string(),
            &life_cycle(),
            Box::new(&session_repo(session)),
            Box::new(digests),
            Box::new(users),
            Box::new(&UnusedUserRegistration),
            Box::new(mfa_repo),
            Box::new(&system_dek_repo()),
        )
        .await
    }

    fn found(prepared: PreparedTotpEnrollment) -> PendingTotp {
        assert!(!prepared.principal_upgraded);
        prepared.pending.expect("expected a secret")
    }

    // ? -----------------------------------------------------------------------
    // ? Tests
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn first_render_never_reuses_a_planted_secret(
    ) -> Result<(), MappedErrors> {
        let (user, planted) = user_with_pending_secret().await;
        let stored_mfa = Arc::new(Mutex::new(None));
        let stored_digest = Arc::new(Mutex::new(None));

        let pending = found(
            prepare(
                session_in(HostedLoginSecondFactorStage::Enrollment, None),
                &user_repo(user),
                &capturing_mfa_repo(1, stored_mfa.clone()),
                &digest_repo(1, stored_digest.clone()),
            )
            .await?,
        );

        assert_ne!(pending.secret_digest, planted);
        assert!(pending.qr_code.is_some());
        assert!(stored_mfa.lock().unwrap().is_some());
        assert_eq!(*stored_digest.lock().unwrap(), Some(pending.secret_digest));
        Ok(())
    }

    #[tokio::test]
    async fn later_render_in_the_same_session_reuses_the_secret(
    ) -> Result<(), MappedErrors> {
        let (user, digest) = user_with_pending_secret().await;

        let pending = found(
            prepare(
                session_in(
                    HostedLoginSecondFactorStage::Enrollment,
                    Some(digest.clone()),
                ),
                &user_repo(user),
                &capturing_mfa_repo(0, Arc::new(Mutex::new(None))),
                &digest_repo(0, Arc::new(Mutex::new(None))),
            )
            .await?,
        );

        assert_eq!(pending.secret_digest, digest);
        assert!(pending.qr_code.is_some());
        Ok(())
    }

    #[tokio::test]
    async fn digest_mismatch_provisions_a_fresh_secret(
    ) -> Result<(), MappedErrors> {
        let (user, planted) = user_with_pending_secret().await;
        let stored_digest = Arc::new(Mutex::new(None));

        let pending = found(
            prepare(
                session_in(
                    HostedLoginSecondFactorStage::Enrollment,
                    Some(TotpSecretDigest::of_secret("JBSWY3DPEHPK3PXP")),
                ),
                &user_repo(user),
                &capturing_mfa_repo(1, Arc::new(Mutex::new(None))),
                &digest_repo(1, stored_digest.clone()),
            )
            .await?,
        );

        assert_ne!(pending.secret_digest, planted);
        assert_eq!(*stored_digest.lock().unwrap(), Some(pending.secret_digest));
        Ok(())
    }

    #[tokio::test]
    async fn session_without_enrollment_is_not_found(
    ) -> Result<(), MappedErrors> {
        let result = prepare(
            session_in(HostedLoginSecondFactorStage::Challenge, None),
            &untouched_user_repo(),
            &capturing_mfa_repo(0, Arc::new(Mutex::new(None))),
            &digest_repo(0, Arc::new(Mutex::new(None))),
        )
        .await?;

        assert!(result.pending.is_none());
        assert!(!result.principal_upgraded);
        Ok(())
    }

    #[tokio::test]
    async fn exhausted_enrollment_is_not_found() -> Result<(), MappedErrors> {
        let mut session =
            session_in(HostedLoginSecondFactorStage::Enrollment, None);
        while session.reserve_second_factor_attempt() {}

        let result = prepare(
            session,
            &untouched_user_repo(),
            &capturing_mfa_repo(0, Arc::new(Mutex::new(None))),
            &digest_repo(0, Arc::new(Mutex::new(None))),
        )
        .await?;

        assert!(result.pending.is_none());
        assert!(!result.principal_upgraded);
        Ok(())
    }

    #[tokio::test]
    async fn enrolling_an_inactive_user_reports_the_upgrade(
    ) -> Result<(), MappedErrors> {
        let mut inactive = principal_user();
        inactive.is_active = false;
        let mut users = capturing_mfa_repo(1, Arc::new(Mutex::new(None)));
        users
            .expect_update()
            .times(1)
            .returning(|user| Ok(UpdatingResponseKind::Updated(user)));

        let prepared = prepare(
            session_in(HostedLoginSecondFactorStage::Enrollment, None),
            &user_repo(inactive),
            &users,
            &digest_repo(1, Arc::new(Mutex::new(None))),
        )
        .await?;

        assert!(prepared.principal_upgraded);
        assert!(prepared.pending.is_some());
        Ok(())
    }

    #[tokio::test]
    async fn enrollment_from_a_secondary_address_stores_on_the_principal(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let mut principal = principal_user();
        principal.account = Some(mycelium_base::dtos::Parent::Id(account_id));
        let principal_id = principal.id;
        let mut secondary = User::new(
            Some(Uuid::new_v4()),
            "user-02".to_string(),
            Email::from_string("user-02@example.com".to_string()).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            Some(mycelium_base::dtos::Parent::Id(account_id)),
            None,
        );
        secondary.with_principal(false);

        let mut users = user_repo(secondary);
        users
            .expect_get_not_redacted_principal_of_account()
            .withf(move |id| *id == account_id)
            .returning(move |_| {
                Ok(FetchResponseKind::Found(principal.clone()))
            });

        let mut mfa_repo = MockUserUpdating::new();
        mfa_repo
            .expect_update_mfa()
            .times(1)
            .withf(move |id, _| Some(*id) == principal_id)
            .returning(|_, _| Ok(UpdatingResponseKind::Updated(true)));

        let pending = found(
            prepare(
                session_in(HostedLoginSecondFactorStage::Enrollment, None),
                &users,
                &mfa_repo,
                &digest_repo(1, Arc::new(Mutex::new(None))),
            )
            .await?,
        );

        assert!(pending.otpauth_url.contains("user-01"));
        Ok(())
    }
}

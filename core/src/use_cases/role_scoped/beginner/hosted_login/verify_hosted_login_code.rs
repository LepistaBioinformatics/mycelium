use crate::{
    domain::{
        dtos::{
            hosted_login::{
                generate_hosted_login_secret, HostedLoginCodeCheck,
                HostedLoginSecondFactorStage, HostedLoginSession,
            },
            native_error_codes::NativeErrorCodes,
            totp_requirement::TotpRequirement,
        },
        entities::{
            AccountFetching, HostedLoginSessionFetching,
            HostedLoginSessionInvalidation, UserFetching,
        },
    },
    models::TotpPolicyConfig,
    use_cases::{
        role_scoped::beginner::user::resolve_second_factor_holder,
        shared::totp::evaluate_totp_requirement,
    },
};

use chrono::{Duration, Local};
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// How long the client has to exchange the authorization code.
pub const HOSTED_LOGIN_AUTHORIZATION_CODE_TTL_SECONDS: i64 = 60;

/// How long the user has to pass the TOTP second factor (enrollment
/// included) once the emailed code is verified.
pub const HOSTED_LOGIN_SECOND_FACTOR_TTL_SECONDS: i64 = 600;

/// Check the code typed on the hosted login page. On success the session
/// holds a short-lived authorization code for the client to exchange, or
/// enters the TOTP second-factor stage when the user must pass it first.
///
/// The second-factor stage is decided before the code is checked, whatever
/// the code, so the lookup never changes the answer to a wrong code. A
/// failed lookup is an error: the login fails closed.
#[tracing::instrument(name = "verify_hosted_login_code", skip_all)]
pub async fn verify_hosted_login_code(
    session_id: String,
    csrf_token: String,
    code: String,
    totp_policy: &TotpPolicyConfig,
    session_fetching_repo: Box<&dyn HostedLoginSessionFetching>,
    session_invalidation_repo: Box<&dyn HostedLoginSessionInvalidation>,
    user_fetching_repo: Box<&dyn UserFetching>,
    account_fetching_repo: Box<&dyn AccountFetching>,
) -> Result<HostedLoginCodeCheck, MappedErrors> {
    let session =
        match session_fetching_repo.get_by_session_id(&session_id).await? {
            FetchResponseKind::Found(session) => session,
            FetchResponseKind::NotFound(_) => {
                return Ok(HostedLoginCodeCheck::NotFound)
            }
        };

    if !session.csrf_matches(&csrf_token) {
        return use_case_err("Invalid CSRF token")
            .with_code(NativeErrorCodes::MYC00008)
            .with_exp_true()
            .as_error();
    }

    let second_factor = second_factor_stage(
        &session,
        totp_policy,
        user_fetching_repo,
        account_fetching_repo,
    )
    .await?;

    session_invalidation_repo
        .check_code_and_issue_authorization_code(
            &session_id,
            &code,
            generate_hosted_login_secret(),
            Local::now()
                + Duration::seconds(
                    HOSTED_LOGIN_AUTHORIZATION_CODE_TTL_SECONDS,
                ),
            second_factor,
            Local::now()
                + Duration::seconds(HOSTED_LOGIN_SECOND_FACTOR_TTL_SECONDS),
        )
        .await
}

/// The stage the session enters once the emailed code matches. Unknown
/// users (first login) and sessions without a pending code need none. A
/// secondary address is decided by the account's TOTP, held by its
/// principal.
async fn second_factor_stage(
    session: &HostedLoginSession,
    totp_policy: &TotpPolicyConfig,
    user_fetching_repo: Box<&dyn UserFetching>,
    account_fetching_repo: Box<&dyn AccountFetching>,
) -> Result<Option<HostedLoginSecondFactorStage>, MappedErrors> {
    let Some(email_code) = &session.email_code else {
        return Ok(None);
    };

    let user = match user_fetching_repo
        .get_not_redacted_user_by_email(email_code.email.clone())
        .await?
    {
        FetchResponseKind::Found(user) => user,
        FetchResponseKind::NotFound(_) => return Ok(None),
    };

    let holder = resolve_second_factor_holder(user, user_fetching_repo).await?;

    let requirement =
        evaluate_totp_requirement(&holder, totp_policy, account_fetching_repo)
            .await?;

    Ok(match requirement {
        TotpRequirement::NotRequired => None,
        TotpRequirement::Challenge => {
            Some(HostedLoginSecondFactorStage::Challenge)
        }
        TotpRequirement::Enrollment => {
            Some(HostedLoginSecondFactorStage::Enrollment)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::{
                account::Account,
                account_type::AccountType,
                email::Email,
                hosted_login::{HostedLoginEmailCode, HostedLoginRequest},
                user::{MultiFactorAuthentication, Totp, User},
            },
            entities::{
                MockAccountFetching, MockHostedLoginSessionFetching,
                MockHostedLoginSessionInvalidation, MockUserFetching,
            },
        },
        models::{TotpRequiredAccountType, TotpRequiredAccountTypes},
    };

    use mycelium_base::{dtos::Parent, utils::errors::fetching_err};
    use uuid::Uuid;

    // ? -----------------------------------------------------------------------
    // ? Fixtures
    // ? -----------------------------------------------------------------------

    fn email() -> Email {
        Email::from_string("user-01@example.com".to_string()).unwrap()
    }

    fn session() -> HostedLoginSession {
        let mut session = HostedLoginSession::new(HostedLoginRequest {
            client_id: "webapp".to_string(),
            redirect_uri: "https://app.example.com/callback".to_string(),
            state: "xyz".to_string(),
            code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
                .to_string(),
        });
        session.email_code = Some(HostedLoginEmailCode::new(email()));
        session
    }

    fn user() -> User {
        User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            email(),
            None,
            None,
            true,
            Local::now(),
            None,
            Some(Parent::Id(Uuid::new_v4())),
            None,
        )
        .with_principal(true)
    }

    fn staff_policy() -> TotpPolicyConfig {
        TotpPolicyConfig {
            required_for: TotpRequiredAccountTypes(vec![
                TotpRequiredAccountType::Staff,
            ]),
        }
    }

    fn fetching_returning(
        session: HostedLoginSession,
    ) -> MockHostedLoginSessionFetching {
        let mut fetching = MockHostedLoginSessionFetching::new();
        fetching
            .expect_get_by_session_id()
            .returning(move |_| Ok(FetchResponseKind::Found(session.clone())));
        fetching
    }

    fn user_repo_returning(user: Option<User>) -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email()
            .times(1)
            .withf(|email| email.email() == "user-01@example.com")
            .returning(move |_| {
                Ok(match user.clone() {
                    Some(user) => FetchResponseKind::Found(user),
                    None => FetchResponseKind::NotFound(None),
                })
            });
        repo
    }

    fn account_repo_returning(
        account_type: AccountType,
    ) -> MockAccountFetching {
        let mut repo = MockAccountFetching::new();
        let account =
            Account::new("account-01".to_string(), user(), account_type, None);
        repo.expect_get().times(1).returning(move |_, _| {
            Ok(FetchResponseKind::Found(account.clone()))
        });
        repo
    }

    fn untouched_account_repo() -> MockAccountFetching {
        let mut repo = MockAccountFetching::new();
        repo.expect_get().times(0);
        repo
    }

    fn invalidation_expecting(
        expected: Option<HostedLoginSecondFactorStage>,
    ) -> MockHostedLoginSessionInvalidation {
        let mut invalidation = MockHostedLoginSessionInvalidation::new();
        invalidation
            .expect_check_code_and_issue_authorization_code()
            .times(1)
            .withf(move |_, _, _, _, second_factor, _| {
                *second_factor == expected
            })
            .returning(|_, _, _, _, _, _| {
                Ok(HostedLoginCodeCheck::Rejected(session()))
            });
        invalidation
    }

    async fn verify(
        session: HostedLoginSession,
        csrf: String,
        users: &MockUserFetching,
        accounts: &MockAccountFetching,
        invalidation: &MockHostedLoginSessionInvalidation,
    ) -> Result<HostedLoginCodeCheck, MappedErrors> {
        verify_hosted_login_code(
            "session".to_string(),
            csrf,
            "123456".to_string(),
            &staff_policy(),
            Box::new(&fetching_returning(session)),
            Box::new(invalidation),
            Box::new(users),
            Box::new(accounts),
        )
        .await
    }

    // ? -----------------------------------------------------------------------
    // ? Tests
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn delegates_code_check_with_short_lived_authorization_code(
    ) -> Result<(), MappedErrors> {
        let session = session();
        let csrf = session.csrf_token.clone();
        let verified = session.clone();

        let mut invalidation = MockHostedLoginSessionInvalidation::new();
        invalidation
            .expect_check_code_and_issue_authorization_code()
            .times(1)
            .withf(
                |_,
                 code,
                 authorization_code,
                 expires,
                 second_factor,
                 second_factor_expires| {
                    let ttl = *expires - Local::now();
                    let second_factor_ttl =
                        *second_factor_expires - Local::now();

                    code == "123456"
                        && authorization_code.len() == 43
                        && ttl <= Duration::seconds(60)
                        && ttl > Duration::seconds(50)
                        && second_factor.is_none()
                        && second_factor_ttl <= Duration::seconds(600)
                        && second_factor_ttl > Duration::seconds(590)
                },
            )
            .returning(move |_, _, _, _, _, _| {
                Ok(HostedLoginCodeCheck::Verified(verified.clone()))
            });

        let check = verify(
            session,
            csrf,
            &user_repo_returning(Some(user())),
            &account_repo_returning(AccountType::User),
            &invalidation,
        )
        .await?;

        assert!(matches!(check, HostedLoginCodeCheck::Verified(_)));

        Ok(())
    }

    #[tokio::test]
    async fn covered_user_without_totp_enters_enrollment(
    ) -> Result<(), MappedErrors> {
        let session = session();
        let csrf = session.csrf_token.clone();

        verify(
            session,
            csrf,
            &user_repo_returning(Some(user())),
            &account_repo_returning(AccountType::Staff),
            &invalidation_expecting(Some(
                HostedLoginSecondFactorStage::Enrollment,
            )),
        )
        .await?;

        Ok(())
    }

    #[tokio::test]
    async fn verified_totp_user_is_challenged_without_account_lookup(
    ) -> Result<(), MappedErrors> {
        let session = session();
        let csrf = session.csrf_token.clone();
        let mut user = user();
        user.with_mfa(MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified: true,
                issuer: "issuer".to_string(),
                secret: Some("encrypted".to_string()),
                last_verified_step: None,
            },
        });

        verify(
            session,
            csrf,
            &user_repo_returning(Some(user)),
            &untouched_account_repo(),
            &invalidation_expecting(Some(
                HostedLoginSecondFactorStage::Challenge,
            )),
        )
        .await?;

        Ok(())
    }

    #[tokio::test]
    async fn unknown_user_needs_no_second_factor() -> Result<(), MappedErrors> {
        let session = session();
        let csrf = session.csrf_token.clone();

        verify(
            session,
            csrf,
            &user_repo_returning(None),
            &untouched_account_repo(),
            &invalidation_expecting(None),
        )
        .await?;

        Ok(())
    }

    #[tokio::test]
    async fn lookup_error_fails_closed() {
        let session = session();
        let csrf = session.csrf_token.clone();
        let mut users = MockUserFetching::new();
        users
            .expect_get_not_redacted_user_by_email()
            .returning(|_| fetching_err("database down").as_error());
        let mut invalidation = MockHostedLoginSessionInvalidation::new();
        invalidation
            .expect_check_code_and_issue_authorization_code()
            .times(0);

        let result = verify(
            session,
            csrf,
            &users,
            &untouched_account_repo(),
            &invalidation,
        )
        .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn rejects_wrong_csrf_before_any_lookup() {
        let mut users = MockUserFetching::new();
        users.expect_get_not_redacted_user_by_email().times(0);
        let mut invalidation = MockHostedLoginSessionInvalidation::new();
        invalidation
            .expect_check_code_and_issue_authorization_code()
            .times(0);

        let result = verify(
            session(),
            "forged".to_string(),
            &users,
            &untouched_account_repo(),
            &invalidation,
        )
        .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn missing_session_is_not_found() -> Result<(), MappedErrors> {
        let mut fetching = MockHostedLoginSessionFetching::new();
        fetching
            .expect_get_by_session_id()
            .returning(|_| Ok(FetchResponseKind::NotFound(None)));

        let check = verify_hosted_login_code(
            "session".to_string(),
            "csrf".to_string(),
            "123456".to_string(),
            &staff_policy(),
            Box::new(&fetching),
            Box::new(&MockHostedLoginSessionInvalidation::new()),
            Box::new(&MockUserFetching::new()),
            Box::new(&MockAccountFetching::new()),
        )
        .await?;

        assert_eq!(check, HostedLoginCodeCheck::NotFound);

        Ok(())
    }

    #[tokio::test]
    async fn secondary_address_is_challenged_with_the_principal_totp(
    ) -> Result<(), MappedErrors> {
        let session = session();
        let csrf = session.csrf_token.clone();
        let account_id = Uuid::new_v4();
        let mut secondary = user();
        secondary.with_principal(false);
        secondary.account = Some(Parent::Id(account_id));
        let mut principal = user();
        principal.account = Some(Parent::Id(account_id));
        principal.with_mfa(MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified: true,
                issuer: "issuer".to_string(),
                secret: Some("encrypted".to_string()),
                last_verified_step: None,
            },
        });

        let mut users = user_repo_returning(Some(secondary));
        users
            .expect_get_not_redacted_principal_of_account()
            .times(1)
            .withf(move |id| *id == account_id)
            .returning(move |_| {
                Ok(FetchResponseKind::Found(principal.clone()))
            });

        verify(
            session,
            csrf,
            &users,
            &untouched_account_repo(),
            &invalidation_expecting(Some(
                HostedLoginSecondFactorStage::Challenge,
            )),
        )
        .await?;

        Ok(())
    }
}

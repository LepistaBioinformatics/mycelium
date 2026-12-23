use crate::{
    domain::{
        dtos::{
            email::Email, ensured_principal_user::EnsuredPrincipalUser,
            native_error_codes::NativeErrorCodes,
        },
        entities::{
            TokenInvalidation, UserFetching, UserRegistration, UserUpdating,
        },
    },
    use_cases::role_scoped::beginner::user::ensure_principal_user_by_email,
};

use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// Consume a bootstrap email code and return the principal User owning the
/// email (created or upgraded when needed, see `upgraded`), ready to claim
/// the bootstrap.
///
/// No session is issued: the caller only uses the User to claim the staff
/// bootstrap.
#[tracing::instrument(name = "verify_bootstrap_email_code", skip_all)]
pub async fn verify_bootstrap_email_code(
    email: Email,
    code: String,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_registration_repo: Box<&dyn UserRegistration>,
    user_updating_repo: Box<&dyn UserUpdating>,
    token_invalidation_repo: Box<&dyn TokenInvalidation>,
) -> Result<EnsuredPrincipalUser, MappedErrors> {
    if let FetchResponseKind::NotFound(_) = token_invalidation_repo
        .get_and_invalidate_email_ownership_code(&email, &code)
        .await?
    {
        return use_case_err("Invalid or expired code")
            .with_code(NativeErrorCodes::MYC00008)
            .with_exp_true()
            .as_error();
    }

    ensure_principal_user_by_email(
        email,
        user_fetching_repo,
        user_registration_repo,
        user_updating_repo,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::user::{MultiFactorAuthentication, Provider, User},
        entities::MockTokenInvalidation,
    };

    use async_trait::async_trait;
    use mycelium_base::entities::{
        GetOrCreateResponseKind, UpdatingResponseKind,
    };
    use uuid::Uuid;

    const OPERATOR_EMAIL: &str = "operator@example.com";
    const CODE: &str = "123456";

    // ? -----------------------------------------------------------------------
    // ? Mock repositories
    // ? -----------------------------------------------------------------------

    struct NotFoundUserFetching;

    #[async_trait]
    impl UserFetching for NotFoundUserFetching {
        async fn get_user_by_email(
            &self,
            _: Email,
        ) -> Result<FetchResponseKind<User, String>, MappedErrors> {
            unimplemented!()
        }

        async fn get_user_by_id(
            &self,
            _: Uuid,
        ) -> Result<FetchResponseKind<User, String>, MappedErrors> {
            unimplemented!()
        }

        async fn get_not_redacted_user_by_email(
            &self,
            _: Email,
        ) -> Result<FetchResponseKind<User, String>, MappedErrors> {
            Ok(FetchResponseKind::NotFound(None))
        }

        async fn list_account_users(
            &self,
            _: uuid::Uuid,
        ) -> Result<
            Vec<crate::domain::dtos::user::User>,
            mycelium_base::utils::errors::MappedErrors,
        > {
            unimplemented!()
        }

        async fn get_not_redacted_principal_of_account(
            &self,
            _: uuid::Uuid,
        ) -> Result<
            mycelium_base::entities::FetchResponseKind<
                crate::domain::dtos::user::User,
                String,
            >,
            mycelium_base::utils::errors::MappedErrors,
        > {
            unimplemented!()
        }
    }

    struct EchoUserRegistration;

    #[async_trait]
    impl UserRegistration for EchoUserRegistration {
        async fn get_or_create(
            &self,
            user: User,
        ) -> Result<GetOrCreateResponseKind<User>, MappedErrors> {
            let mut created = user;
            created.id = Some(Uuid::new_v4());

            Ok(GetOrCreateResponseKind::Created(created))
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

    struct UnimplementedUserUpdating;

    #[async_trait]
    impl UserUpdating for UnimplementedUserUpdating {
        async fn update(
            &self,
            _: User,
        ) -> Result<UpdatingResponseKind<User>, MappedErrors> {
            unimplemented!()
        }

        async fn update_mfa(
            &self,
            _: Uuid,
            _: MultiFactorAuthentication,
        ) -> Result<UpdatingResponseKind<bool>, MappedErrors> {
            unimplemented!()
        }

        async fn compare_and_update_mfa(
            &self,
            _: Uuid,
            _: MultiFactorAuthentication,
            _: MultiFactorAuthentication,
        ) -> Result<bool, MappedErrors> {
            unimplemented!()
        }

        async fn transfer_principal(
            &self,
            _: uuid::Uuid,
            _: uuid::Uuid,
        ) -> Result<bool, mycelium_base::utils::errors::MappedErrors> {
            unimplemented!()
        }
    }

    fn token_repo(found: bool) -> MockTokenInvalidation {
        let mut token_repo = MockTokenInvalidation::new();
        token_repo
            .expect_get_and_invalidate_email_ownership_code()
            .withf(|email, code| {
                email.email() == OPERATOR_EMAIL && code == CODE
            })
            .times(1)
            .returning(move |_, _| match found {
                true => Ok(FetchResponseKind::Found(())),
                false => Ok(FetchResponseKind::NotFound(None)),
            });

        token_repo
    }

    async fn verify(
        token_repo: MockTokenInvalidation,
    ) -> Result<EnsuredPrincipalUser, MappedErrors> {
        verify_bootstrap_email_code(
            Email::from_string(OPERATOR_EMAIL.to_string())?,
            CODE.to_string(),
            Box::new(&NotFoundUserFetching),
            Box::new(&EchoUserRegistration),
            Box::new(&UnimplementedUserUpdating),
            Box::new(&token_repo),
        )
        .await
    }

    // ? -----------------------------------------------------------------------
    // ? Test cases
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn accepted_code_returns_principal_user() -> Result<(), MappedErrors>
    {
        let ensured = verify(token_repo(true)).await?;

        assert_eq!(ensured.user.email.email(), OPERATOR_EMAIL);
        assert_eq!(ensured.user.provider(), Some(Provider::Internal));
        assert!(ensured.user.is_principal());
        assert!(!ensured.upgraded);

        Ok(())
    }

    /// Wrong, expired and already-consumed codes all reach the use-case as
    /// `NotFound` from the repository.
    #[tokio::test]
    async fn rejected_code_is_an_expected_myc00008_error(
    ) -> Result<(), MappedErrors> {
        let Err(err) = verify(token_repo(false)).await else {
            panic!("expected the code to be rejected");
        };

        assert!(err.has_str_code(NativeErrorCodes::MYC00008.as_str()));
        assert!(err.expected());

        Ok(())
    }
}

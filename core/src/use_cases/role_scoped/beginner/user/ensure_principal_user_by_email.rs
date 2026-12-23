use super::find_principal_of_secondary_user;
use crate::domain::{
    dtos::{
        email::Email,
        ensured_principal_user::EnsuredPrincipalUser,
        user::{Provider, User},
    },
    entities::{UserFetching, UserRegistration, UserUpdating},
};

use chrono::Local;
use mycelium_base::{
    entities::{
        FetchResponseKind, GetOrCreateResponseKind, UpdatingResponseKind,
    },
    utils::errors::{use_case_err, MappedErrors},
};

/// Return the principal User for an email whose ownership was just proven
/// (hosted login code or staff bootstrap email code).
///
/// An existing user is upgraded to an active principal so it can create its
/// own account: proving the email ownership is the activation (users left
/// inactive by the removed email-confirmation flow are activated here). A
/// missing user is created as a minimal active principal user.
///
/// A secondary user (non-principal on an account that has a principal) is
/// one address of that account: it is returned unchanged, never promoted.
/// A non-principal user on an account without principal is a legacy,
/// not-yet-activated principal and is upgraded.
///
/// Only the upgrade reports `upgraded`: a created user has no account yet,
/// so no profile of it can be cached.
#[tracing::instrument(name = "ensure_principal_user_by_email", skip_all)]
pub async fn ensure_principal_user_by_email(
    email: Email,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_registration_repo: Box<&dyn UserRegistration>,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<EnsuredPrincipalUser, MappedErrors> {
    match user_fetching_repo
        .get_not_redacted_user_by_email(email.clone())
        .await?
    {
        FetchResponseKind::Found(user)
            if user.is_principal() && user.is_active =>
        {
            Ok(unchanged(user))
        }
        FetchResponseKind::Found(user) => {
            ensure_found_user(user, user_fetching_repo, user_updating_repo)
                .await
        }
        FetchResponseKind::NotFound(_) => Ok(unchanged(
            create_principal_user(email, user_registration_repo).await?,
        )),
    }
}

async fn ensure_found_user(
    user: User,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<EnsuredPrincipalUser, MappedErrors> {
    if find_principal_of_secondary_user(&user, user_fetching_repo)
        .await?
        .is_some()
    {
        return Ok(unchanged(user));
    }

    Ok(EnsuredPrincipalUser {
        user: upgrade_to_active_principal(user, user_updating_repo).await?,
        upgraded: true,
    })
}

fn unchanged(user: User) -> EnsuredPrincipalUser {
    EnsuredPrincipalUser {
        user,
        upgraded: false,
    }
}

async fn upgrade_to_active_principal(
    user: User,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<User, MappedErrors> {
    let mut updated = user.clone();
    updated.is_active = true;
    let updated = updated.with_principal(true);

    match user_updating_repo.update(updated).await? {
        UpdatingResponseKind::Updated(user) => Ok(user),
        UpdatingResponseKind::NotUpdated(_, msg) => {
            use_case_err(format!("Failed to upgrade user to principal: {msg}"))
                .as_error()
        }
    }
}

/// Users created this way are local (`Provider::Internal`): the email
/// ownership proof is their native authentication factor.
async fn create_principal_user(
    email: Email,
    user_registration_repo: Box<&dyn UserRegistration>,
) -> Result<User, MappedErrors> {
    let mut new_user = User::new(
        None,
        email.email(),
        email.clone(),
        None,
        None,
        true,
        Local::now(),
        None,
        None,
        Some(Provider::Internal),
    );
    let new_user = new_user.with_principal(true);

    match user_registration_repo.get_or_create(new_user).await? {
        GetOrCreateResponseKind::Created(user) => Ok(user),
        GetOrCreateResponseKind::NotCreated(user, _) => Ok(user),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::user::MultiFactorAuthentication;

    use async_trait::async_trait;
    use uuid::Uuid;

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

    struct FoundUserFetching(User);

    #[async_trait]
    impl UserFetching for FoundUserFetching {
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
            Ok(FetchResponseKind::Found(self.0.clone()))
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

    struct EchoUserUpdating;

    #[async_trait]
    impl UserUpdating for EchoUserUpdating {
        async fn update(
            &self,
            user: User,
        ) -> Result<UpdatingResponseKind<User>, MappedErrors> {
            Ok(UpdatingResponseKind::Updated(user))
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

    // ? -----------------------------------------------------------------------
    // ? Test cases
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn missing_user_is_created_as_internal_principal(
    ) -> Result<(), MappedErrors> {
        let fetching = NotFoundUserFetching;
        let registration = EchoUserRegistration;
        let updating = UnimplementedUserUpdating;

        let ensured = ensure_principal_user_by_email(
            Email::from_string("new@example.com".to_string())?,
            Box::new(&fetching),
            Box::new(&registration),
            Box::new(&updating),
        )
        .await?;

        assert_eq!(ensured.user.provider(), Some(Provider::Internal));
        assert!(ensured.user.is_principal());
        assert!(!ensured.upgraded);

        Ok(())
    }

    #[tokio::test]
    async fn inactive_principal_is_activated_by_email_proof(
    ) -> Result<(), MappedErrors> {
        let email = Email::from_string("pending@example.com".to_string())?;
        let mut inactive = User::new(
            Some(Uuid::new_v4()),
            email.email(),
            email.clone(),
            None,
            None,
            false,
            Local::now(),
            None,
            None,
            Some(Provider::Internal),
        );
        let inactive = inactive.with_principal(true);

        let ensured = ensure_principal_user_by_email(
            email,
            Box::new(&FoundUserFetching(inactive)),
            Box::new(&EchoUserRegistration),
            Box::new(&EchoUserUpdating),
        )
        .await?;

        assert!(ensured.user.is_active);
        assert!(ensured.user.is_principal());
        assert!(ensured.upgraded);

        Ok(())
    }

    #[tokio::test]
    async fn active_principal_is_returned_without_upgrade(
    ) -> Result<(), MappedErrors> {
        let email = Email::from_string("active@example.com".to_string())?;
        let mut active = User::new(
            Some(Uuid::new_v4()),
            email.email(),
            email.clone(),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            Some(Provider::Internal),
        );
        let active = active.with_principal(true);

        let ensured = ensure_principal_user_by_email(
            email,
            Box::new(&FoundUserFetching(active)),
            Box::new(&EchoUserRegistration),
            Box::new(&UnimplementedUserUpdating),
        )
        .await?;

        assert!(ensured.user.is_active);
        assert!(ensured.user.is_principal());
        assert!(!ensured.upgraded);

        Ok(())
    }

    fn account_user(account_id: Uuid) -> User {
        let email =
            Email::from_string("user-02@example.com".to_string()).unwrap();
        User::new(
            Some(Uuid::new_v4()),
            email.email(),
            email,
            None,
            None,
            true,
            Local::now(),
            None,
            Some(mycelium_base::dtos::Parent::Id(account_id)),
            Some(Provider::Internal),
        )
    }

    fn account_fetching(
        user: User,
        principal: Option<User>,
    ) -> crate::domain::entities::MockUserFetching {
        let mut repo = crate::domain::entities::MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email()
            .returning(move |_| Ok(FetchResponseKind::Found(user.clone())));
        repo.expect_get_not_redacted_principal_of_account()
            .times(1)
            .returning(move |_| {
                Ok(match principal.clone() {
                    Some(user) => FetchResponseKind::Found(user),
                    None => FetchResponseKind::NotFound(None),
                })
            });
        repo
    }

    #[tokio::test]
    async fn secondary_user_is_returned_unchanged() -> Result<(), MappedErrors>
    {
        let account_id = Uuid::new_v4();
        let secondary = account_user(account_id);
        let principal = account_user(account_id).with_principal(true);

        let ensured = ensure_principal_user_by_email(
            secondary.email.clone(),
            Box::new(&account_fetching(secondary.clone(), Some(principal))),
            Box::new(&EchoUserRegistration),
            Box::new(&UnimplementedUserUpdating),
        )
        .await?;

        assert_eq!(ensured.user.id, secondary.id);
        assert!(!ensured.user.is_principal());
        assert!(!ensured.upgraded);

        Ok(())
    }

    #[tokio::test]
    async fn legacy_non_principal_without_account_principal_is_upgraded(
    ) -> Result<(), MappedErrors> {
        let legacy = account_user(Uuid::new_v4());

        let ensured = ensure_principal_user_by_email(
            legacy.email.clone(),
            Box::new(&account_fetching(legacy.clone(), None)),
            Box::new(&EchoUserRegistration),
            Box::new(&EchoUserUpdating),
        )
        .await?;

        assert_eq!(ensured.user.id, legacy.id);
        assert!(ensured.user.is_principal());
        assert!(ensured.upgraded);

        Ok(())
    }
}

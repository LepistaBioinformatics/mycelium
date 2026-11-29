use crate::domain::{
    dtos::{
        email::Email,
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
/// An existing user is upgraded to principal so it can create its own
/// account. A missing user is created as a minimal active principal user.
#[tracing::instrument(name = "ensure_principal_user_by_email", skip_all)]
pub async fn ensure_principal_user_by_email(
    email: Email,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_registration_repo: Box<&dyn UserRegistration>,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<User, MappedErrors> {
    match user_fetching_repo
        .get_not_redacted_user_by_email(email.clone())
        .await?
    {
        FetchResponseKind::Found(user) if user.is_principal() => Ok(user),
        FetchResponseKind::Found(user) => {
            upgrade_to_principal(user, user_updating_repo).await
        }
        FetchResponseKind::NotFound(_) => {
            create_principal_user(email, user_registration_repo).await
        }
    }
}

async fn upgrade_to_principal(
    user: User,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<User, MappedErrors> {
    let mut updated = user.clone();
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

        let user = ensure_principal_user_by_email(
            Email::from_string("new@example.com".to_string())?,
            Box::new(&fetching),
            Box::new(&registration),
            Box::new(&updating),
        )
        .await?;

        assert_eq!(user.provider(), Some(Provider::Internal));
        assert!(user.is_principal());

        Ok(())
    }
}

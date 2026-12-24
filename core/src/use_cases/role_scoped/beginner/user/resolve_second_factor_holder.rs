use super::find_principal_of_secondary_user;
use crate::domain::{dtos::user::User, entities::UserFetching};

use mycelium_base::utils::errors::MappedErrors;

/// The user whose TOTP and known devices apply to a login with `user`.
///
/// A secondary user (non-principal, on an account that has a principal) is
/// covered by the account's second factor, held by the principal user,
/// returned not redacted. Any other user holds its own: a principal, a user
/// without account, or a legacy non-principal user whose account has no
/// principal yet.
#[tracing::instrument(name = "resolve_second_factor_holder", skip_all)]
pub(crate) async fn resolve_second_factor_holder(
    user: User,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<User, MappedErrors> {
    Ok(find_principal_of_secondary_user(&user, user_fetching_repo)
        .await?
        .unwrap_or(user))
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{email::Email, user::Provider},
        entities::MockUserFetching,
    };

    use mycelium_base::{dtos::Parent, entities::FetchResponseKind};
    use uuid::Uuid;

    fn user_on(address: &str, account: Option<Uuid>, principal: bool) -> User {
        let mut user = User::new_secondary_with_provider(
            None,
            Email::from_string(address.to_string()).unwrap(),
            Provider::Internal,
            None,
            None,
        )
        .unwrap()
        .with_principal(principal);

        user.id = Some(Uuid::new_v4());
        user.account = account.map(Parent::Id);

        user
    }

    fn repo_returning(principal: Option<User>) -> MockUserFetching {
        let mut repo = MockUserFetching::new();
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

    fn untouched_repo() -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_principal_of_account().times(0);
        repo
    }

    #[tokio::test]
    async fn secondary_user_resolves_to_the_account_principal(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let principal = user_on("user-01@example.com", Some(account_id), true);
        let secondary = user_on("user-02@example.com", Some(account_id), false);

        let mut repo = MockUserFetching::new();
        let expected = principal.clone();
        repo.expect_get_not_redacted_principal_of_account()
            .withf(move |id| *id == account_id)
            .times(1)
            .returning(move |_| Ok(FetchResponseKind::Found(expected.clone())));

        let holder =
            resolve_second_factor_holder(secondary, Box::new(&repo)).await?;

        assert_eq!(holder.id, principal.id);

        Ok(())
    }

    #[tokio::test]
    async fn principal_user_holds_its_own_second_factor(
    ) -> Result<(), MappedErrors> {
        let principal =
            user_on("user-01@example.com", Some(Uuid::new_v4()), true);

        let holder = resolve_second_factor_holder(
            principal.clone(),
            Box::new(&untouched_repo()),
        )
        .await?;

        assert_eq!(holder.id, principal.id);

        Ok(())
    }

    #[tokio::test]
    async fn user_without_account_holds_its_own_second_factor(
    ) -> Result<(), MappedErrors> {
        let orphan = user_on("user-01@example.com", None, false);

        let holder = resolve_second_factor_holder(
            orphan.clone(),
            Box::new(&untouched_repo()),
        )
        .await?;

        assert_eq!(holder.id, orphan.id);

        Ok(())
    }

    #[tokio::test]
    async fn legacy_non_principal_without_account_principal_holds_its_own(
    ) -> Result<(), MappedErrors> {
        let legacy =
            user_on("user-01@example.com", Some(Uuid::new_v4()), false);

        let holder = resolve_second_factor_holder(
            legacy.clone(),
            Box::new(&repo_returning(None)),
        )
        .await?;

        assert_eq!(holder.id, legacy.id);

        Ok(())
    }
}

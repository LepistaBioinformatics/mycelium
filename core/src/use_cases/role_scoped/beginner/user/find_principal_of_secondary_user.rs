use crate::domain::{dtos::user::User, entities::UserFetching};

use mycelium_base::{
    dtos::Parent, entities::FetchResponseKind, utils::errors::MappedErrors,
};
use uuid::Uuid;

/// The principal of the account of `user`, not redacted, when `user` is a
/// secondary user: non-principal on an account that has a principal.
/// `None` for a principal, a user without account, or a legacy
/// non-principal user whose account has no principal yet.
#[tracing::instrument(name = "find_principal_of_secondary_user", skip_all)]
pub(crate) async fn find_principal_of_secondary_user(
    user: &User,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<Option<User>, MappedErrors> {
    if user.is_principal() {
        return Ok(None);
    }

    let Some(account_id) = account_id_of(user) else {
        return Ok(None);
    };

    match user_fetching_repo
        .get_not_redacted_principal_of_account(account_id)
        .await?
    {
        FetchResponseKind::Found(principal) => Ok(Some(principal)),
        FetchResponseKind::NotFound(_) => Ok(None),
    }
}

fn account_id_of(user: &User) -> Option<Uuid> {
    match user.account.as_ref()? {
        Parent::Id(id) => Some(*id),
        Parent::Record(account) => account.id,
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{account::Account, email::Email, user::Provider},
        entities::MockUserFetching,
    };

    fn user_on(
        account: Option<Parent<Account, Uuid>>,
        principal: bool,
    ) -> User {
        let mut user = User::new_secondary_with_provider(
            None,
            Email::from_string("user-02@example.com".to_string()).unwrap(),
            Provider::Internal,
            None,
            None,
        )
        .unwrap()
        .with_principal(principal);

        user.id = Some(Uuid::new_v4());
        user.account = account;

        user
    }

    fn repo_expecting(account_id: Uuid, found: bool) -> MockUserFetching {
        let principal = user_on(Some(Parent::Id(account_id)), true);
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_principal_of_account()
            .withf(move |id| *id == account_id)
            .times(1)
            .returning(move |_| {
                Ok(match found {
                    true => FetchResponseKind::Found(principal.clone()),
                    false => FetchResponseKind::NotFound(None),
                })
            });
        repo
    }

    #[tokio::test]
    async fn secondary_user_by_account_id_finds_the_principal(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let secondary = user_on(Some(Parent::Id(account_id)), false);

        let principal = find_principal_of_secondary_user(
            &secondary,
            Box::new(&repo_expecting(account_id, true)),
        )
        .await?;

        assert!(principal.is_some_and(|user| user.is_principal()));

        Ok(())
    }

    #[tokio::test]
    async fn secondary_user_by_account_record_finds_the_principal(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let mut account = Account::default();
        account.id = Some(account_id);
        let secondary = user_on(Some(Parent::Record(account)), false);

        let principal = find_principal_of_secondary_user(
            &secondary,
            Box::new(&repo_expecting(account_id, true)),
        )
        .await?;

        assert!(principal.is_some());

        Ok(())
    }

    #[tokio::test]
    async fn legacy_non_principal_on_account_without_principal_is_not_secondary(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let legacy = user_on(Some(Parent::Id(account_id)), false);

        let principal = find_principal_of_secondary_user(
            &legacy,
            Box::new(&repo_expecting(account_id, false)),
        )
        .await?;

        assert!(principal.is_none());

        Ok(())
    }

    #[tokio::test]
    async fn principal_and_orphan_users_are_not_looked_up(
    ) -> Result<(), MappedErrors> {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_principal_of_account().times(0);

        let principal = user_on(Some(Parent::Id(Uuid::new_v4())), true);
        let orphan = user_on(None, false);

        assert!(
            find_principal_of_secondary_user(&principal, Box::new(&repo))
                .await?
                .is_none()
        );
        assert!(find_principal_of_secondary_user(&orphan, Box::new(&repo))
            .await?
            .is_none());

        Ok(())
    }
}

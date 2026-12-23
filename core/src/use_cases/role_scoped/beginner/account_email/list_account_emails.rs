use super::fetch_account_users::fetch_account_users;
use crate::domain::{
    dtos::{profile::Profile, user::User},
    entities::UserFetching,
};

use mycelium_base::utils::errors::MappedErrors;

/// The addresses of the caller's account: every user, the principal first,
/// with `isPrincipal` and the creation date.
#[tracing::instrument(name = "list_account_emails", skip_all)]
pub async fn list_account_emails(
    profile: Profile,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<Vec<User>, MappedErrors> {
    fetch_account_users(profile.acc_id, *user_fetching_repo).await
}

#[cfg(test)]
mod tests {
    use super::super::account_email_test_doubles::*;
    use super::*;
    use crate::domain::entities::MockUserFetching;

    #[tokio::test]
    async fn lists_the_users_of_the_callers_account() -> Result<(), MappedErrors>
    {
        let (profile, users) = account_with_two_users();
        let account_id = profile.acc_id;
        let listed = users.clone();

        let mut user_fetching = MockUserFetching::new();
        user_fetching
            .expect_list_account_users()
            .withf(move |id| *id == account_id)
            .times(1)
            .returning(move |_| Ok(listed.clone()));

        let emails =
            list_account_emails(profile, Box::new(&user_fetching)).await?;

        assert_eq!(emails, users);
        assert!(emails[0].is_principal());

        Ok(())
    }
}

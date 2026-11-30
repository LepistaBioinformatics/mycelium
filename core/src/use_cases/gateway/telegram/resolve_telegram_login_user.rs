use crate::domain::{
    dtos::{related_accounts::RelatedAccounts, user::User},
    entities::AccountFetching,
};

use mycelium_base::{
    dtos::Children, entities::FetchResponseKind, utils::errors::MappedErrors,
};
use uuid::Uuid;

/// The user a Telegram login is recorded for: the principal owner of the
/// linked personal account
///
/// `None` when the account is gone or has no principal owner; the login is
/// then not recorded.
#[tracing::instrument(name = "resolve_telegram_login_user", skip_all)]
pub async fn resolve_telegram_login_user(
    account_id: Uuid,
    account_fetching: Box<&dyn AccountFetching>,
) -> Result<Option<User>, MappedErrors> {
    let account = match account_fetching
        .get(
            account_id,
            RelatedAccounts::AllowedAccounts(vec![account_id]),
        )
        .await?
    {
        FetchResponseKind::Found(account) => account,
        FetchResponseKind::NotFound(_) => return Ok(None),
    };

    let Children::Records(owners) = account.owners else {
        return Ok(None);
    };

    Ok(owners.into_iter().find(User::is_principal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{account::Account, account_type::AccountType, email::Email},
        entities::MockAccountFetching,
    };

    use chrono::Local;

    fn owner(name: &str, is_principal: bool) -> User {
        User::new(
            Some(Uuid::new_v4()),
            name.to_string(),
            Email::from_string(format!("{name}@example.com")).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            None,
        )
        .with_principal(is_principal)
    }

    fn fetching(owners: Option<Children<User, Uuid>>) -> MockAccountFetching {
        let mut repo = MockAccountFetching::new();
        repo.expect_get()
            .withf(|id, related| {
                matches!(
                    related,
                    RelatedAccounts::AllowedAccounts(ids) if ids == &vec![*id]
                )
            })
            .times(1)
            .returning(move |id, _| {
                let Some(owners) = owners.clone() else {
                    return Ok(FetchResponseKind::NotFound(Some(id)));
                };
                let mut account = Account::new(
                    "account-01".to_string(),
                    owner("placeholder", false),
                    AccountType::User,
                    None,
                );
                account.owners = owners;
                Ok(FetchResponseKind::Found(account))
            });
        repo
    }

    async fn resolve(
        owners: Option<Children<User, Uuid>>,
    ) -> Result<Option<User>, MappedErrors> {
        resolve_telegram_login_user(Uuid::new_v4(), Box::new(&fetching(owners)))
            .await
    }

    #[tokio::test]
    async fn principal_owner_is_the_login_user() -> Result<(), MappedErrors> {
        let user = resolve(Some(Children::Records(vec![
            owner("secondary-01", false),
            owner("principal-01", true),
        ])))
        .await?;

        assert_eq!(user.map(|user| user.username), Some("principal-01".into()));

        Ok(())
    }

    #[tokio::test]
    async fn account_without_principal_owner_resolves_to_none(
    ) -> Result<(), MappedErrors> {
        let secondary_only = resolve(Some(Children::Records(vec![owner(
            "secondary-01",
            false,
        )])))
        .await?;
        let ids_only =
            resolve(Some(Children::Ids(vec![Uuid::new_v4()]))).await?;

        assert!(secondary_only.is_none());
        assert!(ids_only.is_none());

        Ok(())
    }

    #[tokio::test]
    async fn missing_account_resolves_to_none() -> Result<(), MappedErrors> {
        assert!(resolve(None).await?.is_none());

        Ok(())
    }
}

use super::is_account_covered_by_totp_policy;
use crate::{
    domain::{
        dtos::{
            totp_requirement::TotpRequirement,
            user::{Totp, User},
        },
        entities::AccountFetching,
    },
    models::TotpPolicyConfig,
};

use mycelium_base::utils::errors::MappedErrors;

/// Decide whether a login must challenge, enroll or skip TOTP.
///
/// A verified TOTP is always challenged (opt-in users included) and skips
/// the account lookup. Otherwise a user covered by the policy must enroll.
#[tracing::instrument(name = "evaluate_totp_requirement", skip_all)]
pub async fn evaluate_totp_requirement(
    user: &User,
    policy: &TotpPolicyConfig,
    account_fetching_repo: Box<&dyn AccountFetching>,
) -> Result<TotpRequirement, MappedErrors> {
    if has_verified_totp(user) {
        return Ok(TotpRequirement::Challenge);
    }

    if is_account_covered_by_totp_policy(user, policy, account_fetching_repo)
        .await?
    {
        return Ok(TotpRequirement::Enrollment);
    }

    Ok(TotpRequirement::NotRequired)
}

fn has_verified_totp(user: &User) -> bool {
    matches!(user.mfa().totp, Totp::Enabled { verified: true, .. })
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
                account::Account, account_type::AccountType, email::Email,
                user::MultiFactorAuthentication,
            },
            entities::MockAccountFetching,
        },
        models::{TotpRequiredAccountType, TotpRequiredAccountTypes},
    };

    use chrono::Local;
    use mycelium_base::{
        dtos::Parent, entities::FetchResponseKind, utils::errors::fetching_err,
    };
    use uuid::Uuid;

    fn user_with_account(account: Option<Parent<Account, Uuid>>) -> User {
        User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            Email::from_string("user-01@example.com".to_string()).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            account,
            None,
        )
    }

    fn with_verified_totp(mut user: User) -> User {
        user.with_mfa(MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified: true,
                issuer: "issuer".to_string(),
                secret: Some("secret".to_string()),
                last_verified_step: None,
            },
        })
    }

    fn account(account_type: AccountType) -> Account {
        Account::new(
            "account-01".to_string(),
            user_with_account(None),
            account_type,
            None,
        )
    }

    fn staff_and_manager_policy() -> TotpPolicyConfig {
        TotpPolicyConfig {
            required_for: TotpRequiredAccountTypes(vec![
                TotpRequiredAccountType::Staff,
                TotpRequiredAccountType::Manager,
            ]),
        }
    }

    fn repo_returning(account_type: AccountType) -> MockAccountFetching {
        let mut repo = MockAccountFetching::new();
        let found = account(account_type);
        repo.expect_get()
            .times(1)
            .returning(move |_, _| Ok(FetchResponseKind::Found(found.clone())));
        repo
    }

    #[tokio::test]
    async fn evaluate_totp_requirement_verified_totp_is_challenged_without_fetching(
    ) -> Result<(), MappedErrors> {
        let mut repo = MockAccountFetching::new();
        repo.expect_get().times(0);
        let user = with_verified_totp(user_with_account(Some(Parent::Id(
            Uuid::new_v4(),
        ))));

        let requirement = evaluate_totp_requirement(
            &user,
            &staff_and_manager_policy(),
            Box::new(&repo),
        )
        .await?;

        assert_eq!(requirement, TotpRequirement::Challenge);
        Ok(())
    }

    #[tokio::test]
    async fn evaluate_totp_requirement_covered_without_totp_must_enroll(
    ) -> Result<(), MappedErrors> {
        let repo = repo_returning(AccountType::Manager);
        let user = user_with_account(Some(Parent::Id(Uuid::new_v4())));

        let requirement = evaluate_totp_requirement(
            &user,
            &staff_and_manager_policy(),
            Box::new(&repo),
        )
        .await?;

        assert_eq!(requirement, TotpRequirement::Enrollment);
        Ok(())
    }

    #[tokio::test]
    async fn evaluate_totp_requirement_uncovered_without_totp_is_not_required(
    ) -> Result<(), MappedErrors> {
        let repo = repo_returning(AccountType::User);
        let user = user_with_account(Some(Parent::Id(Uuid::new_v4())));

        let requirement = evaluate_totp_requirement(
            &user,
            &staff_and_manager_policy(),
            Box::new(&repo),
        )
        .await?;

        assert_eq!(requirement, TotpRequirement::NotRequired);
        Ok(())
    }

    #[tokio::test]
    async fn evaluate_totp_requirement_without_account_is_not_required(
    ) -> Result<(), MappedErrors> {
        let mut repo = MockAccountFetching::new();
        repo.expect_get().times(0);
        let user = user_with_account(None);

        let requirement = evaluate_totp_requirement(
            &user,
            &staff_and_manager_policy(),
            Box::new(&repo),
        )
        .await?;

        assert_eq!(requirement, TotpRequirement::NotRequired);
        Ok(())
    }

    #[tokio::test]
    async fn evaluate_totp_requirement_empty_policy_skips_fetching(
    ) -> Result<(), MappedErrors> {
        let mut repo = MockAccountFetching::new();
        repo.expect_get().times(0);
        let user = user_with_account(Some(Parent::Id(Uuid::new_v4())));

        let requirement = evaluate_totp_requirement(
            &user,
            &TotpPolicyConfig::default(),
            Box::new(&repo),
        )
        .await?;

        assert_eq!(requirement, TotpRequirement::NotRequired);
        Ok(())
    }

    #[tokio::test]
    async fn evaluate_totp_requirement_fetch_error_is_err() {
        let mut repo = MockAccountFetching::new();
        repo.expect_get()
            .times(1)
            .returning(|_, _| fetching_err("database down").as_error());
        let user = user_with_account(Some(Parent::Id(Uuid::new_v4())));

        let result = evaluate_totp_requirement(
            &user,
            &staff_and_manager_policy(),
            Box::new(&repo),
        )
        .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn evaluate_totp_requirement_missing_account_is_err() {
        let mut repo = MockAccountFetching::new();
        repo.expect_get()
            .times(1)
            .returning(|id, _| Ok(FetchResponseKind::NotFound(Some(id))));
        let user = user_with_account(Some(Parent::Id(Uuid::new_v4())));

        let result = evaluate_totp_requirement(
            &user,
            &staff_and_manager_policy(),
            Box::new(&repo),
        )
        .await;

        assert!(result.is_err());
    }
}

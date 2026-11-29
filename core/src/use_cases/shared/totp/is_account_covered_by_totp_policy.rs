use crate::{
    domain::{
        dtos::{
            account_type::AccountType, related_accounts::RelatedAccounts,
            user::User,
        },
        entities::AccountFetching,
    },
    models::TotpPolicyConfig,
};

use mycelium_base::{
    dtos::Parent,
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// True when the user's account type is listed in `[auth.totp] requiredFor`.
///
/// Users without an account are never covered. A user pointing to an account
/// that does not exist is an error (fail closed), not "not covered".
#[tracing::instrument(name = "is_account_covered_by_totp_policy", skip_all)]
pub async fn is_account_covered_by_totp_policy(
    user: &User,
    policy: &TotpPolicyConfig,
    account_fetching_repo: Box<&dyn AccountFetching>,
) -> Result<bool, MappedErrors> {
    if policy.is_empty() {
        return Ok(false);
    }

    let account_type = match &user.account {
        None => return Ok(false),
        Some(Parent::Record(account)) => account.account_type.to_owned(),
        Some(Parent::Id(account_id)) => {
            fetch_account_type(*account_id, account_fetching_repo).await?
        }
    };

    Ok(policy.covers(&account_type))
}

async fn fetch_account_type(
    account_id: Uuid,
    account_fetching_repo: Box<&dyn AccountFetching>,
) -> Result<AccountType, MappedErrors> {
    //
    // The user's own account: the lookup is scoped to that single id.
    //
    let related_accounts = RelatedAccounts::AllowedAccounts(vec![account_id]);

    match account_fetching_repo
        .get(account_id, related_accounts)
        .await?
    {
        FetchResponseKind::Found(account) => Ok(account.account_type),
        FetchResponseKind::NotFound(_) => {
            use_case_err(format!("Account of the user not found: {account_id}"))
                .as_error()
        }
    }
}

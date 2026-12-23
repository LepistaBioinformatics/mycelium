use crate::domain::{
    dtos::{native_error_codes::NativeErrorCodes, user::User},
    entities::UserFetching,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use uuid::Uuid;

/// The users of the caller's account, the principal first
///
/// An account with no user means the caller has no account of their own to
/// manage addresses on: refused as a user not found (MYC00009).
pub(super) async fn fetch_account_users(
    account_id: Uuid,
    user_fetching_repo: &dyn UserFetching,
) -> Result<Vec<User>, MappedErrors> {
    let users = user_fetching_repo.list_account_users(account_id).await?;

    if users.is_empty() {
        return use_case_err("The account has no user")
            .with_code(NativeErrorCodes::MYC00009)
            .with_exp_true()
            .as_error();
    }

    Ok(users)
}

use super::resolve_second_factor_holder;
use crate::domain::{
    dtos::{email::Email, native_error_codes::NativeErrorCodes, user::User},
    entities::UserFetching,
};

use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// The second factor holder of the user owning `email`, not redacted: the
/// account's principal when `email` is a secondary address, the user itself
/// otherwise. `MYC00009` when unknown.
pub(crate) async fn fetch_second_factor_holder(
    email: &Email,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<User, MappedErrors> {
    match user_fetching_repo
        .get_not_redacted_user_by_email(email.to_owned())
        .await?
    {
        FetchResponseKind::Found(user) => {
            resolve_second_factor_holder(user, user_fetching_repo).await
        }
        FetchResponseKind::NotFound(_) => use_case_err(format!(
            "User not already registered: {}",
            email.email()
        ))
        .with_code(NativeErrorCodes::MYC00009)
        .with_exp_true()
        .as_error(),
    }
}

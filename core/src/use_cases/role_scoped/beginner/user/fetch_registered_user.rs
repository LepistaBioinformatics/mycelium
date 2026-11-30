use crate::domain::{
    dtos::{email::Email, native_error_codes::NativeErrorCodes, user::User},
    entities::UserFetching,
};

use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// The user owning `email`, not redacted; `MYC00009` when unknown.
pub(crate) async fn fetch_registered_user(
    email: &Email,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<User, MappedErrors> {
    match user_fetching_repo
        .get_not_redacted_user_by_email(email.to_owned())
        .await?
    {
        FetchResponseKind::Found(user) => Ok(user),
        FetchResponseKind::NotFound(_) => use_case_err(format!(
            "User not already registered: {}",
            email.email()
        ))
        .with_code(NativeErrorCodes::MYC00009)
        .with_exp_true()
        .as_error(),
    }
}

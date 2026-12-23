use crate::domain::dtos::{native_error_codes::NativeErrorCodes, user::User};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use uuid::Uuid;

/// The user `user_id` among the users of the caller's account
///
/// A user of another account is answered as not found (MYC00009), like a
/// user that does not exist.
pub(super) fn find_account_user(
    users: &[User],
    user_id: Uuid,
) -> Result<User, MappedErrors> {
    let Some(user) = users.iter().find(|user| user.id == Some(user_id)) else {
        return use_case_err("User not found on this account")
            .with_code(NativeErrorCodes::MYC00009)
            .with_exp_true()
            .as_error();
    };

    Ok(user.to_owned())
}

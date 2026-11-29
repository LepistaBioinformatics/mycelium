use crate::domain::dtos::{
    native_error_codes::NativeErrorCodes,
    user::{Totp, User},
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Refuse with `MYC00021` when the user already has a verified TOTP.
pub(crate) fn refuse_verified_totp(user: &User) -> Result<(), MappedErrors> {
    if !matches!(user.mfa().totp, Totp::Enabled { verified: true, .. }) {
        return Ok(());
    }

    use_case_err(format!(
        "User already has TOTP enabled: {}",
        user.email.email()
    ))
    .with_code(NativeErrorCodes::MYC00021)
    .with_exp_true()
    .as_error()
}

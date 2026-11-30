use crate::{
    domain::{
        dtos::{native_error_codes::NativeErrorCodes, user::User},
        entities::EncryptionKeyFetching,
    },
    models::AccountLifeCycle,
    use_cases::shared::totp::verify_totp_code,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Refuse with `MYC00023` when `code` does not match the user's TOTP or
/// was already used; otherwise return the code's time step.
pub(crate) async fn refuse_invalid_totp_code(
    user: &User,
    code: &str,
    life_cycle_settings: &AccountLifeCycle,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<u64, MappedErrors> {
    if let Some(step) = verify_totp_code(
        user,
        code,
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?
    {
        return Ok(step);
    }

    use_case_err(format!("Invalid TOTP token: {}", user.email.email()))
        .with_code(NativeErrorCodes::MYC00023)
        .with_exp_true()
        .as_error()
}

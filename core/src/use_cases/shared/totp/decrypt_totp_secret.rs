use super::SystemTotpEncryption;
use crate::{
    domain::dtos::{
        native_error_codes::NativeErrorCodes,
        user::{Totp, User},
    },
    models::AccountLifeCycle,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Plaintext base32 TOTP secret of a user loaded without redaction.
///
/// A user without an enabled TOTP secret is refused with `MYC00022`.
pub(crate) async fn decrypt_totp_secret(
    user: &User,
    encryption: &SystemTotpEncryption,
    life_cycle_settings: &AccountLifeCycle,
) -> Result<String, MappedErrors> {
    let totp = user.mfa().totp;

    if !matches!(
        totp,
        Totp::Enabled {
            secret: Some(_),
            ..
        }
    ) {
        return totp_not_enabled(user);
    }

    match totp
        .decrypt_me(&encryption.dek, life_cycle_settings, &encryption.aad)
        .await?
    {
        Totp::Enabled {
            secret: Some(secret),
            ..
        } => Ok(secret),
        _ => totp_not_enabled(user),
    }
}

fn totp_not_enabled<T>(user: &User) -> Result<T, MappedErrors> {
    use_case_err(format!(
        "User does not have TOTP enabled: {}",
        user.email.email()
    ))
    .with_code(NativeErrorCodes::MYC00022)
    .with_exp_true()
    .as_error()
}

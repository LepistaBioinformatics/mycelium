use crate::domain::{
    dtos::{
        native_error_codes::NativeErrorCodes,
        user::{MultiFactorAuthentication, Totp, User},
    },
    entities::UserUpdating,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Mark the user's pending TOTP secret as verified, keeping it encrypted.
#[tracing::instrument(name = "mark_totp_verified", skip_all)]
pub async fn mark_totp_verified(
    user: &User,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<(), MappedErrors> {
    let Totp::Enabled { issuer, secret, .. } = user.mfa().totp else {
        return use_case_err(format!(
            "User does not have TOTP enabled: {}",
            user.email.email()
        ))
        .with_code(NativeErrorCodes::MYC00022)
        .with_exp_true()
        .as_error();
    };

    let user_id = user.id.ok_or_else(|| {
        use_case_err(format!("User has no id: {}", user.email.email()))
    })?;

    let totp = Totp::Enabled {
        verified: true,
        issuer,
        secret,
    };

    user_updating_repo
        .update_mfa(user_id, MultiFactorAuthentication { totp })
        .await?;

    Ok(())
}

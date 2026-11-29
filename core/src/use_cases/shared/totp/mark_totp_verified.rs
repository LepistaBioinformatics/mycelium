use crate::domain::{
    dtos::{
        native_error_codes::NativeErrorCodes,
        user::{MultiFactorAuthentication, Totp, User},
    },
    entities::UserUpdating,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Mark the user's TOTP secret as verified at `step`, keeping it encrypted.
///
/// `step` is the time step of the code just accepted; codes of that step or
/// older are refused afterwards (replay protection). The secret written back
/// is the one held by `user`, which must be loaded without redaction.
///
/// The write is conditional on the stored MFA still being the one `user`
/// holds: `false` (nothing written) when it changed meanwhile — a staff
/// reset, a disable, or another request accepting the same code. Callers
/// must then fail closed.
#[tracing::instrument(name = "mark_totp_verified", skip_all)]
pub async fn mark_totp_verified(
    user: &User,
    step: u64,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<bool, MappedErrors> {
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
        last_verified_step: Some(step),
    };

    user_updating_repo
        .compare_and_update_mfa(
            user_id,
            user.mfa(),
            MultiFactorAuthentication { totp },
        )
        .await
}

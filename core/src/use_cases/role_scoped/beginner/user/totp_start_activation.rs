use super::{fetch_second_factor_holder, notify_totp_change};
use crate::{
    domain::{
        dtos::email::Email,
        entities::{
            EncryptionKeyFetching, LocalMessageWrite, TenantFetching,
            UserFetching, UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::shared::totp::provision_pending_totp,
};

use mycelium_base::utils::errors::MappedErrors;

/// Start TOTP enrollment: returns the otpauth URL and, when asked, the QR
/// code. TOTP secrets always use the system DEK.
#[tracing::instrument(name = "totp_start_activation", skip_all)]
pub async fn totp_start_activation(
    email: Email,
    with_qr_code: Option<bool>,
    life_cycle_settings: AccountLifeCycle,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<(Option<String>, Option<String>), MappedErrors> {
    let user = fetch_second_factor_holder(&email, user_fetching_repo).await?;

    let pending = provision_pending_totp(
        &user,
        with_qr_code.unwrap_or(false),
        &life_cycle_settings,
        user_updating_repo,
        encryption_key_fetching_repo,
    )
    .await?;

    notify_totp_change(
        "email/mfa-activation-start",
        user.email.clone(),
        life_cycle_settings,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await?;

    Ok((Some(pending.otpauth_url), pending.qr_code))
}

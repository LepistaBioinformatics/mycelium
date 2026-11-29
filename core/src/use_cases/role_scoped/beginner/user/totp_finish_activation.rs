use super::{
    fetch_registered_user, notify_totp_change, refuse_invalid_totp_code,
};
use crate::{
    domain::{
        dtos::email::Email,
        entities::{
            EncryptionKeyFetching, LocalMessageWrite, TenantFetching,
            UserFetching, UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::shared::totp::{mark_totp_verified, refuse_verified_totp},
};

use mycelium_base::utils::errors::MappedErrors;

/// Finish TOTP enrollment with a code from the authenticator app.
#[tracing::instrument(name = "totp_finish_activation", skip_all)]
pub async fn totp_finish_activation(
    email: Email,
    token: String,
    life_cycle_settings: AccountLifeCycle,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<(), MappedErrors> {
    let user = fetch_registered_user(&email, user_fetching_repo).await?;

    refuse_verified_totp(&user)?;
    let step = refuse_invalid_totp_code(
        &user,
        &token,
        &life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;
    mark_totp_verified(&user, step, user_updating_repo).await?;

    notify_totp_change(
        "email/mfa-activation-validated",
        email,
        life_cycle_settings,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
}

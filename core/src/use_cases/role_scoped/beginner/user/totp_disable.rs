use super::{
    fetch_registered_user, notify_totp_change, refuse_invalid_totp_code,
};
use crate::{
    domain::{
        dtos::{
            email::Email,
            user::{MultiFactorAuthentication, Totp, User},
        },
        entities::{
            EncryptionKeyFetching, LocalMessageWrite, TenantFetching,
            UserFetching, UserUpdating,
        },
    },
    models::AccountLifeCycle,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Disable the user's TOTP after checking a current code.
#[tracing::instrument(name = "totp_disable", skip_all)]
pub async fn totp_disable(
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

    refuse_invalid_totp_code(
        &user,
        &token,
        &life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;
    clear_totp(&user, user_updating_repo).await?;

    notify_totp_change(
        "email/mfa-disable",
        email,
        life_cycle_settings,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
}

async fn clear_totp(
    user: &User,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<(), MappedErrors> {
    let user_id = user.id.ok_or_else(|| {
        use_case_err(format!("User has no id: {}", user.email.email()))
    })?;

    user_updating_repo
        .update_mfa(
            user_id,
            MultiFactorAuthentication {
                totp: Totp::Disabled,
            },
        )
        .await?;

    Ok(())
}

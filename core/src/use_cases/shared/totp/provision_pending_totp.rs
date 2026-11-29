use super::{
    build_pending_totp, fetch_system_totp_encryption, refuse_verified_totp,
};
use crate::{
    domain::{
        dtos::{
            pending_totp::PendingTotp,
            user::{MultiFactorAuthentication, Totp, User},
        },
        entities::{EncryptionKeyFetching, UserUpdating},
    },
    models::AccountLifeCycle,
    settings::DEFAULT_TOTP_DOMAIN,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use rand::Rng;

/// Store a fresh unverified TOTP secret for the user.
///
/// Always generates a new secret, overwriting any previous unverified one.
/// Refuses (`MYC00021`) when the user already has a verified TOTP.
#[tracing::instrument(name = "provision_pending_totp", skip_all)]
pub async fn provision_pending_totp(
    user: &User,
    with_qr_code: bool,
    life_cycle_settings: &AccountLifeCycle,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<PendingTotp, MappedErrors> {
    refuse_verified_totp(user)?;

    let user_id = user.id.ok_or_else(|| {
        use_case_err(format!("User has no id: {}", user.email.email()))
    })?;

    let secret = generate_totp_secret();
    let encryption = fetch_system_totp_encryption(
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;

    let totp = Totp::Enabled {
        verified: false,
        issuer: DEFAULT_TOTP_DOMAIN.to_string(),
        secret: Some(secret.to_owned()),
        last_verified_step: None,
    }
    .encrypt_me(&encryption.dek, &encryption.aad)?;

    user_updating_repo
        .update_mfa(user_id, MultiFactorAuthentication { totp })
        .await?;

    build_pending_totp(&secret, &user.email, with_qr_code)
}

fn generate_totp_secret() -> String {
    let secret_bytes: [u8; 21] = rand::thread_rng().gen();

    base32::encode(base32::Alphabet::RFC4648 { padding: false }, &secret_bytes)
}

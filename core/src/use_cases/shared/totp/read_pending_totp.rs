use super::{
    build_pending_totp, decrypt_totp_secret, fetch_system_totp_encryption,
};
use crate::{
    domain::{
        dtos::{
            pending_totp::PendingTotp,
            user::{Totp, User},
        },
        entities::EncryptionKeyFetching,
    },
    models::AccountLifeCycle,
};

use mycelium_base::utils::errors::MappedErrors;

/// The unverified TOTP secret the user already holds, if any.
///
/// The user must be loaded without redaction. Lets a caller compare the
/// secret digest with one it provisioned earlier and show it again.
#[tracing::instrument(name = "read_pending_totp", skip_all)]
pub async fn read_pending_totp(
    user: &User,
    with_qr_code: bool,
    life_cycle_settings: &AccountLifeCycle,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<Option<PendingTotp>, MappedErrors> {
    if !matches!(
        user.mfa().totp,
        Totp::Enabled {
            verified: false,
            ..
        }
    ) {
        return Ok(None);
    }

    let encryption = fetch_system_totp_encryption(
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;
    let secret =
        decrypt_totp_secret(user, &encryption, life_cycle_settings).await?;

    build_pending_totp(&secret, &user.email, with_qr_code).map(Some)
}

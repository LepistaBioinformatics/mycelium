use crate::{
    domain::{
        entities::EncryptionKeyFetching,
        utils::{build_aad, AAD_FIELD_TOTP_SECRET},
    },
    models::AccountLifeCycle,
};

use mycelium_base::utils::errors::MappedErrors;

/// Key material of TOTP secrets.
///
/// TOTP secrets always use the system DEK and the system AAD, whatever the
/// tenant of the user, so every caller decrypts them the same way.
pub(crate) struct SystemTotpEncryption {
    pub dek: [u8; 32],
    pub aad: Vec<u8>,
}

pub(crate) async fn fetch_system_totp_encryption(
    life_cycle_settings: &AccountLifeCycle,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<SystemTotpEncryption, MappedErrors> {
    let kek = life_cycle_settings.derive_kek_bytes().await?;
    let dek = encryption_key_fetching_repo
        .get_or_provision_dek(None, &kek)
        .await?;

    Ok(SystemTotpEncryption {
        dek,
        aad: build_aad(None, AAD_FIELD_TOTP_SECRET),
    })
}

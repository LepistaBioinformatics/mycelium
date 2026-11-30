use super::build_totp_generator;
use crate::{
    domain::dtos::{
        email::Email, pending_totp::PendingTotp,
        totp_secret_digest::TotpSecretDigest,
    },
    settings::DEFAULT_TOTP_DOMAIN,
};

use mycelium_base::utils::errors::MappedErrors;
use totp_rs::TOTP;
use tracing::error;

pub(crate) fn build_pending_totp(
    secret_base32: &str,
    email: &Email,
    with_qr_code: bool,
) -> Result<PendingTotp, MappedErrors> {
    let generator = build_totp_generator(secret_base32, email)?;

    Ok(PendingTotp {
        otpauth_url: format!(
            "otpauth://totp/{issuer}:{email}?secret={secret}&issuer={issuer}",
            issuer = DEFAULT_TOTP_DOMAIN,
            email = email.email(),
            secret = secret_base32,
        ),
        qr_code: with_qr_code.then(|| qr_code_of(&generator)).flatten(),
        secret_digest: TotpSecretDigest::of_secret(secret_base32),
    })
}

fn qr_code_of(generator: &TOTP) -> Option<String> {
    generator
        .get_qr_base64()
        .map_err(|err| error!("Unable to render the TOTP QR code: {err}"))
        .ok()
}

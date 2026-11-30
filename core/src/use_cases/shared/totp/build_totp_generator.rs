use crate::{domain::dtos::email::Email, settings::DEFAULT_TOTP_DOMAIN};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use totp_rs::{Algorithm, Secret, TOTP};

/// TOTP generator of a plaintext base32 secret.
///
/// SHA1, 6 digits, one step of skew, 30 s steps: what authenticator apps
/// expect from an `otpauth://` URL without extra parameters.
pub(crate) fn build_totp_generator(
    secret_base32: &str,
    email: &Email,
) -> Result<TOTP, MappedErrors> {
    let secret = Secret::Encoded(secret_base32.to_string())
        .to_bytes()
        .map_err(|err| use_case_err(format!("Invalid TOTP secret: {err:?}")))?;

    TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret,
        Some(DEFAULT_TOTP_DOMAIN.to_string()),
        email.email(),
    )
    .map_err(|err| use_case_err(format!("Invalid TOTP configuration: {err}")))
}

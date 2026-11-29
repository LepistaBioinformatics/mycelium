use super::totp_secret_digest::TotpSecretDigest;

/// An unverified TOTP secret, as shown to the user who must enroll it.
#[derive(Debug, Clone)]
pub struct PendingTotp {
    /// `otpauth://` URL with the plaintext secret.
    pub otpauth_url: String,

    /// QR code of the URL as base64 PNG, when requested.
    pub qr_code: Option<String>,

    /// Digest of the secret, to recognise it later without storing it.
    pub secret_digest: TotpSecretDigest,
}

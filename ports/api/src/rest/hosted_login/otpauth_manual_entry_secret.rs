use url::Url;

/// The base32 secret of an `otpauth://` URL, for users who type it into
/// their authenticator app instead of scanning the QR code.
pub(super) fn otpauth_manual_entry_secret(otpauth_url: &str) -> Option<String> {
    Url::parse(otpauth_url)
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == "secret")
        .map(|(_, secret)| secret.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_secret_query_parameter() {
        let secret = otpauth_manual_entry_secret(
            "otpauth://totp/Mycelium:user@example.com\
             ?secret=JBSWY3DPEHPK3PXP&issuer=Mycelium",
        );

        assert_eq!(secret.as_deref(), Some("JBSWY3DPEHPK3PXP"));
    }

    #[test]
    fn missing_secret_is_none() {
        assert!(otpauth_manual_entry_secret("otpauth://totp/x").is_none());
        assert!(otpauth_manual_entry_secret("not a url").is_none());
    }
}

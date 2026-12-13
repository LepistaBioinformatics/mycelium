use super::{
    rate_limit_subject::RateLimitSubject,
    subject_hashing_key::SubjectHashingKey,
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use mycelium_base::utils::errors::{execution_err, MappedErrors};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

const TAG_BYTES: usize = 16;

/// Opaque 128-bit tag of a subject (HMAC-SHA256, base64url, 22 chars).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectTag(String);

impl SubjectTag {
    pub fn compute(
        key: &SubjectHashingKey,
        subject: &RateLimitSubject,
    ) -> Result<Self, MappedErrors> {
        let mut mac = HmacSha256::new_from_slice(key.bytes())
            .map_err(|_| execution_err("rate limit subject key is unusable"))?;

        mac.update(&key.version().to_be_bytes());
        mac.update(subject.kind_label().as_bytes());
        mac.update(&[0x00]);
        mac.update(subject.canonical_value().as_bytes());

        let digest = mac.finalize().into_bytes();

        Ok(Self(URL_SAFE_NO_PAD.encode(&digest[..TAG_BYTES])))
    }

    pub fn value(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn key(version: u32, byte: u8) -> SubjectHashingKey {
        SubjectHashingKey::new(version, [byte; 32])
    }

    #[test]
    fn same_input_gives_same_tag_and_version_changes_it() {
        let subject = RateLimitSubject::email(" Ana@Example.com ");
        let first = SubjectTag::compute(&key(1, 7), &subject).unwrap();
        let again = SubjectTag::compute(&key(1, 7), &subject).unwrap();
        let rotated = SubjectTag::compute(&key(2, 7), &subject).unwrap();

        assert_eq!(first, again);
        assert_ne!(first, rotated);
        assert_eq!(first.value().len(), 22);
    }

    #[test]
    fn kind_separates_equal_text() {
        let text = "10.0.0.1";
        let as_email = RateLimitSubject::Email(text.into());
        let as_ip = RateLimitSubject::ClientIp(text.parse().unwrap());

        let email_tag = SubjectTag::compute(&key(1, 7), &as_email).unwrap();
        let ip_tag = SubjectTag::compute(&key(1, 7), &as_ip).unwrap();

        assert_ne!(email_tag, ip_tag);
    }

    #[test]
    fn debug_of_the_key_does_not_print_bytes() {
        let printed = format!("{:?}", key(3, 9));

        assert!(printed.contains("version: 3"));
        assert!(!printed.contains("bytes"));
    }

    #[test]
    fn account_tag_does_not_contain_the_account_id() {
        let id = Uuid::new_v4();
        let tag =
            SubjectTag::compute(&key(1, 7), &RateLimitSubject::Account(id))
                .unwrap();

        assert!(!tag.value().contains(&id.to_string()));
    }
}

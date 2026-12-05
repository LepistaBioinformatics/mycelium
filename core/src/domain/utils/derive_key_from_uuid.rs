use aws_lc_rs::digest;
use uuid::Uuid;

#[tracing::instrument(name = "derive_key_from_uuid", skip_all)]
pub(crate) fn derive_key_from_uuid(uuid: &Uuid) -> [u8; 32] {
    let uuid_bytes = uuid.as_bytes();
    let digest = digest::digest(&digest::SHA256, uuid_bytes);
    let mut key = [0u8; 32];
    key.copy_from_slice(digest.as_ref());
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    /// Computed while this module ran on `ring`: the KEK of every stored
    /// DEK depends on this derivation never moving
    #[test]
    fn the_derived_key_is_the_sha256_of_the_uuid_bytes() {
        let uuid = Uuid::from_u128(0x1111_1111_1111_4111_8111_1111_1111_1111);

        assert_eq!(
            STANDARD.encode(derive_key_from_uuid(&uuid)),
            "4+auLNOjJUceyXuVCeBDj2OL7buhXgD3HQfM31DKRDc="
        );
    }
}

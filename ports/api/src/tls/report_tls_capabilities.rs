/// First OpenSSL release whose default TLS groups include the hybrid
/// post-quantum `X25519MLKEM768` (3.5.0), as an `OPENSSL_VERSION_NUMBER`
const FIRST_HYBRID_OPENSSL_VERSION: i64 = 0x3050_0000;

/// Whether an OpenSSL of this version number negotiates a hybrid
/// post-quantum key exchange by default
pub(crate) fn hybrid_key_exchange_available(openssl_version: i64) -> bool {
    openssl_version >= FIRST_HYBRID_OPENSSL_VERSION
}

/// Announce, once at boot, which TLS library the gateway runs with
///
/// Every OpenSSL-backed connection (the listener and outbound HTTP) takes
/// its key-exchange groups from this library, so its version decides
/// whether traffic is protected against store-now-decrypt-later.
///
pub(crate) fn report_tls_capabilities() {
    let hybrid = hybrid_key_exchange_available(openssl::version::number());

    tracing::info!(
        event = "tls.startup",
        tls_library = openssl::version::version(),
        hybrid_key_exchange_available = hybrid,
    );

    if !hybrid {
        tracing::warn!(
            event = "tls.startup",
            "The linked OpenSSL predates 3.5: no post-quantum key exchange \
             is negotiated on connections the gateway terminates or opens"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_key_exchange_starts_with_openssl_3_5() {
        let unavailable = [0x1010_117f, 0x3000_0140, 0x3040_0050];
        let available = [0x3050_0000, 0x3050_0050, 0x3060_0020, 0x4000_0000];

        for version in unavailable {
            assert!(!hybrid_key_exchange_available(version), "{version:#x}");
        }
        for version in available {
            assert!(hybrid_key_exchange_available(version), "{version:#x}");
        }
    }
}

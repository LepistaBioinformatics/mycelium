use crate::models::api_config::TlsConfig;

use mycelium_base::utils::errors::{execution_err, MappedErrors};
use openssl::{
    pkey::PKey,
    ssl::{SslAcceptor, SslAcceptorBuilder, SslMethod},
    x509::X509,
};

/// Resolve the configured certificate and key and build the listener's TLS
/// acceptor
#[tracing::instrument(name = "load_tls_acceptor", skip_all)]
pub(crate) async fn load_tls_acceptor(
    tls_config: &TlsConfig,
) -> Result<SslAcceptorBuilder, MappedErrors> {
    let certificate_pem = tls_config.tls_cert.async_get_or_error().await?;
    let private_key_pem = tls_config.tls_key.async_get_or_error().await?;

    build_tls_acceptor(&certificate_pem, &private_key_pem)
}

/// The TLS configuration of the gateway listener
///
/// Mozilla's "intermediate" profile, version 5: TLS 1.2 and TLS 1.3. The
/// earlier `mozilla_intermediate` turns TLS 1.3 off, which rules out every
/// post-quantum key exchange. The key-exchange groups are deliberately left
/// to the linked OpenSSL: from 3.5 it offers and prefers the hybrid
/// `X25519MLKEM768`, falling back to a classical group for older clients.
///
/// To create a self-signed certificate for testing:
///
/// ```text
/// openssl req -x509 -newkey rsa:4096 -nodes -keyout key.pem \
///     -out cert.pem -days 365 -subj '/CN=localhost'
/// ```
///
pub(crate) fn build_tls_acceptor(
    certificate_pem: &str,
    private_key_pem: &str,
) -> Result<SslAcceptorBuilder, MappedErrors> {
    let certificate = X509::from_pem(certificate_pem.as_bytes())
        .map_err(|_| invalid_tls_material("certificate"))?;
    let private_key = PKey::private_key_from_pem(private_key_pem.as_bytes())
        .map_err(|_| invalid_tls_material("private_key"))?;

    let mut builder = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls())
        .map_err(|_| invalid_tls_material("profile"))?;
    builder
        .set_certificate(&certificate)
        .map_err(|_| invalid_tls_material("certificate"))?;
    builder
        .set_private_key(&private_key)
        .map_err(|_| invalid_tls_material("private_key"))?;

    Ok(builder)
}

/// Sanitized error: names the failing part, never the material
fn invalid_tls_material(part: &str) -> MappedErrors {
    execution_err(format!("tls_material_invalid: {part}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tls::hybrid_key_exchange_available;

    use openssl::{
        asn1::Asn1Time,
        hash::MessageDigest,
        rsa::Rsa,
        ssl::{SslConnector, SslConnectorBuilder, SslVerifyMode, SslVersion},
        x509::X509NameBuilder,
    };
    use std::{
        net::{TcpListener, TcpStream},
        thread,
    };

    /// TEST ONLY: a throwaway self-signed certificate and its key, as PEM
    fn self_signed() -> (String, String) {
        let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
        let mut name = X509NameBuilder::new().unwrap();
        name.append_entry_by_text("CN", "localhost").unwrap();
        let name = name.build();

        let mut certificate = X509::builder().unwrap();
        certificate.set_version(2).unwrap();
        certificate.set_subject_name(&name).unwrap();
        certificate.set_issuer_name(&name).unwrap();
        certificate.set_pubkey(&key).unwrap();
        certificate
            .set_not_before(&Asn1Time::days_from_now(0).unwrap())
            .unwrap();
        certificate
            .set_not_after(&Asn1Time::days_from_now(1).unwrap())
            .unwrap();
        certificate.sign(&key, MessageDigest::sha256()).unwrap();

        (
            String::from_utf8(certificate.build().to_pem().unwrap()).unwrap(),
            String::from_utf8(key.private_key_to_pem_pkcs8().unwrap()).unwrap(),
        )
    }

    /// One handshake against the acceptor; the negotiated protocol version
    fn handshake(
        configure: impl FnOnce(&mut SslConnectorBuilder),
    ) -> Result<String, String> {
        let (certificate, key) = self_signed();
        let acceptor = build_tls_acceptor(&certificate, &key).unwrap().build();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let _ = acceptor.accept(stream);
        });

        let mut connector = SslConnector::builder(SslMethod::tls()).unwrap();
        connector.set_verify(SslVerifyMode::NONE);
        configure(&mut connector);
        let negotiated = connector
            .build()
            .connect("localhost", TcpStream::connect(address).unwrap())
            .map(|stream| stream.ssl().version_str().to_string())
            .map_err(|error| error.to_string());

        server.join().unwrap();
        negotiated
    }

    #[test]
    fn accepts_a_tls_1_3_only_client() {
        let negotiated = handshake(|connector| {
            connector
                .set_min_proto_version(Some(SslVersion::TLS1_3))
                .unwrap();
        });

        assert_eq!(negotiated.unwrap(), "TLSv1.3");
    }

    #[test]
    fn still_accepts_a_tls_1_2_only_client() {
        let negotiated = handshake(|connector| {
            connector
                .set_max_proto_version(Some(SslVersion::TLS1_2))
                .unwrap();
        });

        assert_eq!(negotiated.unwrap(), "TLSv1.2");
    }

    #[test]
    fn refuses_a_tls_1_1_client() {
        let negotiated = handshake(|connector| {
            connector.set_min_proto_version(None).unwrap();
            connector
                .set_max_proto_version(Some(SslVersion::TLS1_1))
                .unwrap();
        });

        assert!(negotiated.is_err());
    }

    /// A client offering only the hybrid group can connect only if the
    /// acceptor negotiates it. Needs OpenSSL >= 3.5 on the test host.
    #[test]
    fn negotiates_the_hybrid_group_when_the_library_has_it() {
        if !hybrid_key_exchange_available(openssl::version::number()) {
            eprintln!("skipped: linked OpenSSL has no X25519MLKEM768");
            return;
        }

        let negotiated = handshake(|connector| {
            connector.set_groups_list("X25519MLKEM768").unwrap();
        });

        assert_eq!(negotiated.unwrap(), "TLSv1.3");
    }

    #[test]
    fn refuses_unusable_material_without_echoing_it() {
        let (certificate, key) = self_signed();
        let (_, other_key) = self_signed();

        let cases = [
            ("not a pem", key.as_str(), "certificate"),
            (certificate.as_str(), "secret-material", "private_key"),
            // OpenSSL refuses a key that does not match the certificate
            (certificate.as_str(), other_key.as_str(), "private_key"),
        ];

        for (certificate, key, part) in cases {
            let error = build_tls_acceptor(certificate, key)
                .err()
                .unwrap()
                .to_string();

            assert!(error.contains(part), "{error}");
            assert!(!error.contains("secret-material"));
        }
    }
}

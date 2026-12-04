use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode};
use std::{
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

/// The hybrid post-quantum key-exchange group (X25519 + ML-KEM-768)
pub(crate) const HYBRID_KEY_EXCHANGE_GROUP: &str = "X25519MLKEM768";

/// Upper bound for each network step of a probe
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// How one TLS handshake attempt against an endpoint ended
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TlsProbeOutcome {
    /// Handshake completed; the negotiated protocol version
    Completed(String),
    /// The endpoint answered TCP but the handshake failed
    Refused,
    /// No TCP connection could be opened
    Unreachable,
    /// The OpenSSL linked into this binary does not know the group
    GroupUnknownLocally,
}

/// One TLS handshake against `host:port`, offering only `groups` when given
///
/// The certificate is deliberately not validated: the probe answers which
/// key exchange the endpoint negotiates, and must work against endpoints
/// behind a private CA. Never reuse this connector to exchange data.
///
pub(crate) fn probe_tls_handshake(
    host: &str,
    port: u16,
    groups: Option<&str>,
) -> TlsProbeOutcome {
    let Ok(mut builder) = SslConnector::builder(SslMethod::tls()) else {
        return TlsProbeOutcome::Refused;
    };
    builder.set_verify(SslVerifyMode::NONE);

    if let Some(groups) = groups {
        if builder.set_groups_list(groups).is_err() {
            return TlsProbeOutcome::GroupUnknownLocally;
        }
    }

    let Some(stream) = open_stream(host, port) else {
        return TlsProbeOutcome::Unreachable;
    };

    match builder.build().connect(host, stream) {
        Ok(stream) => {
            TlsProbeOutcome::Completed(stream.ssl().version_str().to_string())
        }
        Err(_) => TlsProbeOutcome::Refused,
    }
}

fn open_stream(host: &str, port: u16) -> Option<TcpStream> {
    let address = (host, port).to_socket_addrs().ok()?.next()?;
    let stream = TcpStream::connect_timeout(&address, PROBE_TIMEOUT).ok()?;
    stream.set_read_timeout(Some(PROBE_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(PROBE_TIMEOUT)).ok()?;

    Some(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    use openssl::{
        asn1::Asn1Time,
        hash::MessageDigest,
        pkey::PKey,
        rsa::Rsa,
        ssl::SslAcceptor,
        x509::{X509NameBuilder, X509},
    };
    use std::{net::TcpListener, thread};

    /// TEST ONLY: a TLS endpoint on a free local port, restricted to
    /// `groups` when given, serving `handshakes` connections
    fn endpoint(groups: Option<&str>, handshakes: usize) -> u16 {
        let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
        let mut name = X509NameBuilder::new().unwrap();
        name.append_entry_by_text("CN", "localhost").unwrap();
        let name = name.build();

        let mut certificate = X509::builder().unwrap();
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

        let mut acceptor =
            SslAcceptor::mozilla_intermediate_v5(SslMethod::tls()).unwrap();
        acceptor.set_certificate(&certificate.build()).unwrap();
        acceptor.set_private_key(&key).unwrap();
        if let Some(groups) = groups {
            acceptor.set_groups_list(groups).unwrap();
        }
        let acceptor = acceptor.build();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().take(handshakes).flatten() {
                let _ = acceptor.accept(stream);
            }
        });

        port
    }

    fn hybrid_known_locally() -> bool {
        SslConnector::builder(SslMethod::tls())
            .unwrap()
            .set_groups_list(HYBRID_KEY_EXCHANGE_GROUP)
            .is_ok()
    }

    #[test]
    fn completes_against_a_default_endpoint() {
        let port = endpoint(None, 1);

        assert_eq!(
            probe_tls_handshake("127.0.0.1", port, None),
            TlsProbeOutcome::Completed("TLSv1.3".to_string())
        );
    }

    #[test]
    fn hybrid_only_probe_is_refused_by_a_classical_endpoint() {
        if !hybrid_known_locally() {
            eprintln!("skipped: linked OpenSSL has no X25519MLKEM768");
            return;
        }
        let port = endpoint(Some("X25519:prime256v1"), 2);

        assert_eq!(
            probe_tls_handshake(
                "127.0.0.1",
                port,
                Some(HYBRID_KEY_EXCHANGE_GROUP)
            ),
            TlsProbeOutcome::Refused
        );
        assert_eq!(
            probe_tls_handshake("127.0.0.1", port, None),
            TlsProbeOutcome::Completed("TLSv1.3".to_string())
        );
    }

    #[test]
    fn hybrid_only_probe_completes_against_a_hybrid_endpoint() {
        if !hybrid_known_locally() {
            eprintln!("skipped: linked OpenSSL has no X25519MLKEM768");
            return;
        }
        let port = endpoint(None, 1);

        assert_eq!(
            probe_tls_handshake(
                "127.0.0.1",
                port,
                Some(HYBRID_KEY_EXCHANGE_GROUP)
            ),
            TlsProbeOutcome::Completed("TLSv1.3".to_string())
        );
    }

    #[test]
    fn a_closed_port_is_unreachable() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        assert_eq!(
            probe_tls_handshake("127.0.0.1", port, None),
            TlsProbeOutcome::Unreachable
        );
    }

    #[test]
    fn an_unknown_group_is_reported_as_a_local_limit() {
        assert_eq!(
            probe_tls_handshake("127.0.0.1", 1, Some("NOT-A-GROUP")),
            TlsProbeOutcome::GroupUnknownLocally
        );
    }
}

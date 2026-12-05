//! TEST ONLY: throwaway provider keys of every family, able to sign tokens

use aws_lc_rs::signature::{KeyPair, PqdsaKeyPair, ML_DSA_65_SIGNING};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use openssl::{
    bn::BigNumContext,
    ec::{EcGroup, EcKey},
    ecdsa::EcdsaSig,
    hash::MessageDigest,
    nid::Nid,
    pkey::{PKey, Private},
    rsa::Rsa,
    sign::Signer,
};
use serde_json::{json, Value};

enum TestSigner {
    Rsa(PKey<Private>),
    EllipticCurve(PKey<Private>),
    Ed25519(PKey<Private>),
    MlDsa(PqdsaKeyPair),
}

/// A provider key pair: the public JWK and the means to sign with it
pub(crate) struct TestProviderKey {
    pub(crate) jwk: Value,
    signer: TestSigner,
}

fn encode(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

impl TestProviderKey {
    pub(crate) fn rsa(kid: &str) -> Self {
        Self::rsa_of_bits(kid, 2048)
    }

    pub(crate) fn rsa_of_bits(kid: &str, bits: u32) -> Self {
        let rsa = Rsa::generate(bits).unwrap();
        let jwk = json!({
            "kty": "RSA",
            "kid": kid,
            "use": "sig",
            "n": encode(rsa.n().to_vec()),
            "e": encode(rsa.e().to_vec()),
        });

        Self {
            jwk,
            signer: TestSigner::Rsa(PKey::from_rsa(rsa).unwrap()),
        }
    }

    pub(crate) fn ec_p256(kid: &str) -> Self {
        let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap();
        let key = EcKey::generate(&group).unwrap();
        let mut context = BigNumContext::new().unwrap();
        let mut x = openssl::bn::BigNum::new().unwrap();
        let mut y = openssl::bn::BigNum::new().unwrap();
        key.public_key()
            .affine_coordinates(&group, &mut x, &mut y, &mut context)
            .unwrap();
        let jwk = json!({
            "kty": "EC",
            "crv": "P-256",
            "kid": kid,
            "x": encode(x.to_vec_padded(32).unwrap()),
            "y": encode(y.to_vec_padded(32).unwrap()),
        });

        Self {
            jwk,
            signer: TestSigner::EllipticCurve(PKey::from_ec_key(key).unwrap()),
        }
    }

    pub(crate) fn ed25519(kid: &str) -> Self {
        let key = PKey::generate_ed25519().unwrap();
        let jwk = json!({
            "kty": "OKP",
            "crv": "Ed25519",
            "kid": kid,
            "x": encode(key.raw_public_key().unwrap()),
        });

        Self {
            jwk,
            signer: TestSigner::Ed25519(key),
        }
    }

    pub(crate) fn ml_dsa_65(kid: &str) -> Self {
        let pair = PqdsaKeyPair::generate(&ML_DSA_65_SIGNING).unwrap();
        let jwk = json!({
            "kty": "AKP",
            "alg": "ML-DSA-65",
            "kid": kid,
            "use": "sig",
            "pub": encode(pair.public_key().as_ref()),
        });

        Self {
            jwk,
            signer: TestSigner::MlDsa(pair),
        }
    }

    /// The JOSE name of the algorithm this key naturally signs with
    pub(crate) fn algorithm(&self) -> &'static str {
        match self.signer {
            TestSigner::Rsa(_) => "RS256",
            TestSigner::EllipticCurve(_) => "ES256",
            TestSigner::Ed25519(_) => "EdDSA",
            TestSigner::MlDsa(_) => "ML-DSA-65",
        }
    }

    /// A compact JWS over `claims`, signed with this key, whose header
    /// claims `header_alg` (which may be a lie) and this key's `kid`
    pub(crate) fn token_claiming(
        &self,
        header_alg: &str,
        claims: &Value,
    ) -> String {
        let kid = self.jwk["kid"].as_str().unwrap();
        self.token_with_header(&json!({"alg": header_alg, "kid": kid}), claims)
    }

    pub(crate) fn token(&self, claims: &Value) -> String {
        self.token_claiming(self.algorithm(), claims)
    }

    pub(crate) fn token_with_header(
        &self,
        header: &Value,
        claims: &Value,
    ) -> String {
        let input = format!(
            "{}.{}",
            encode(header.to_string()),
            encode(claims.to_string())
        );

        format!("{input}.{}", encode(self.sign(input.as_bytes())))
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        match &self.signer {
            TestSigner::Rsa(key) => {
                let mut signer =
                    Signer::new(MessageDigest::sha256(), key).unwrap();
                signer.sign_oneshot_to_vec(message).unwrap()
            }
            TestSigner::EllipticCurve(key) => {
                let mut signer =
                    Signer::new(MessageDigest::sha256(), key).unwrap();
                let der = signer.sign_oneshot_to_vec(message).unwrap();
                let signature = EcdsaSig::from_der(&der).unwrap();

                [
                    signature.r().to_vec_padded(32).unwrap(),
                    signature.s().to_vec_padded(32).unwrap(),
                ]
                .concat()
            }
            TestSigner::Ed25519(key) => {
                let mut signer = Signer::new_without_digest(key).unwrap();
                signer.sign_oneshot_to_vec(message).unwrap()
            }
            TestSigner::MlDsa(pair) => {
                let mut signature = vec![0u8; pair.algorithm().signature_len()];
                let written = pair.sign(message, &mut signature).unwrap();
                signature.truncate(written);
                signature
            }
        }
    }
}

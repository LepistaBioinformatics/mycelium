use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use myc_http_tools::models::{
    MlDsaParameterSet, SignatureKeyFamily, TokenSignatureAlgorithm,
};
use serde_json::{Map, Value};
use UnusableProviderKey::{
    MalformedMaterial, UnsupportedAlgorithm, UnsupportedKeyType, WeakRsaModulus,
};

/// JWK members that only exist on private or symmetric keys
const PRIVATE_MEMBERS: [&str; 9] =
    ["d", "p", "q", "dp", "dq", "qi", "oth", "k", "priv"];

/// Shortest RSA modulus accepted: 2048 bits
const MINIMUM_RSA_MODULUS_BYTES: usize = 256;

/// Length of a raw Ed25519 public key (RFC 8032)
const ED25519_PUBLIC_KEY_BYTES: usize = 32;

/// The NIST curves accepted for ECDSA tokens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EllipticCurve {
    P256,
    P384,
}

impl EllipticCurve {
    fn from_jwk_name(name: &str) -> Option<Self> {
        match name {
            "P-256" => Some(Self::P256),
            "P-384" => Some(Self::P384),
            _ => None,
        }
    }

    fn coordinate_len(self) -> usize {
        match self {
            Self::P256 => 32,
            Self::P384 => 48,
        }
    }

    /// The only JWS algorithm defined for this curve (RFC 7518 §3.4)
    pub(crate) fn algorithm(self) -> TokenSignatureAlgorithm {
        match self {
            Self::P256 => TokenSignatureAlgorithm::Es256,
            Self::P384 => TokenSignatureAlgorithm::Es384,
        }
    }
}

/// The public material of one provider key, by family
///
/// RSA, EC and Ed25519 members stay Base64URL, as `jsonwebtoken` takes
/// them; they are decoded once here only to be validated.
///
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProviderKeyMaterial {
    Rsa {
        modulus: String,
        exponent: String,
    },
    EllipticCurve {
        curve: EllipticCurve,
        x: String,
        y: String,
    },
    Ed25519 {
        x: String,
    },
    MlDsa {
        parameter_set: MlDsaParameterSet,
        public_key: Vec<u8>,
    },
}

/// Why one entry of a provider's JWKS cannot verify tokens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnusableProviderKey {
    NotAnObject,
    PrivateMaterial,
    NotForSignatures,
    MissingKid,
    UnsupportedAlgorithm,
    UnsupportedKeyType,
    MalformedMaterial,
    WeakRsaModulus,
    AlgorithmDoesNotFitKey,
}

/// One signature verification key published by an identity provider
///
/// The key, not the token, decides which algorithms may verify with it:
/// its family, its curve or parameter set, and its `alg` when declared.
///
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProviderKey {
    kid: String,
    declared_algorithm: Option<TokenSignatureAlgorithm>,
    material: ProviderKeyMaterial,
}

impl ProviderKey {
    /// Read one JWK (RFC 7517). `x5c` and every unknown member are ignored:
    /// a certificate chain inside the key set is not a source of trust.
    pub(crate) fn from_jwk(entry: &Value) -> Result<Self, UnusableProviderKey> {
        let Value::Object(members) = entry else {
            return Err(UnusableProviderKey::NotAnObject);
        };

        if PRIVATE_MEMBERS
            .iter()
            .any(|name| members.contains_key(*name))
        {
            return Err(UnusableProviderKey::PrivateMaterial);
        }
        if members.get("use").is_some_and(|key_use| key_use != "sig") {
            return Err(UnusableProviderKey::NotForSignatures);
        }

        let kid = text(members, "kid")
            .filter(|kid| !kid.is_empty())
            .ok_or(UnusableProviderKey::MissingKid)?;
        let declared_algorithm = read_declared_algorithm(members)?;
        let material = read_material(members, declared_algorithm)?;

        let key = Self {
            kid: kid.to_string(),
            declared_algorithm,
            material,
        };

        match declared_algorithm {
            Some(algorithm) if !key.admits(algorithm) => {
                Err(UnusableProviderKey::AlgorithmDoesNotFitKey)
            }
            _ => Ok(key),
        }
    }

    pub(crate) fn kid(&self) -> &str {
        &self.kid
    }

    pub(crate) fn material(&self) -> &ProviderKeyMaterial {
        &self.material
    }

    pub(crate) fn family(&self) -> SignatureKeyFamily {
        match &self.material {
            ProviderKeyMaterial::Rsa { .. } => SignatureKeyFamily::Rsa,
            ProviderKeyMaterial::EllipticCurve { .. } => {
                SignatureKeyFamily::EllipticCurve
            }
            ProviderKeyMaterial::Ed25519 { .. } => SignatureKeyFamily::Ed25519,
            ProviderKeyMaterial::MlDsa { parameter_set, .. } => {
                SignatureKeyFamily::MlDsa(*parameter_set)
            }
        }
    }

    /// Whether a token signed with `algorithm` may be verified with this key
    pub(crate) fn admits(&self, algorithm: TokenSignatureAlgorithm) -> bool {
        if algorithm.key_family() != self.family() {
            return false;
        }
        if self.declared_algorithm.is_some_and(|own| own != algorithm) {
            return false;
        }

        match &self.material {
            ProviderKeyMaterial::EllipticCurve { curve, .. } => {
                curve.algorithm() == algorithm
            }
            _ => true,
        }
    }
}

fn text<'a>(members: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    members.get(name).and_then(Value::as_str)
}

fn read_declared_algorithm(
    members: &Map<String, Value>,
) -> Result<Option<TokenSignatureAlgorithm>, UnusableProviderKey> {
    let Some(declared) = members.get("alg") else {
        return Ok(None);
    };

    declared
        .as_str()
        .and_then(|name| name.parse().ok())
        .map(Some)
        .ok_or(UnusableProviderKey::UnsupportedAlgorithm)
}

fn read_material(
    members: &Map<String, Value>,
    declared_algorithm: Option<TokenSignatureAlgorithm>,
) -> Result<ProviderKeyMaterial, UnusableProviderKey> {
    match text(members, "kty") {
        Some("RSA") => read_rsa(members),
        Some("EC") => read_elliptic_curve(members),
        Some("OKP") => read_ed25519(members),
        Some("AKP") => read_ml_dsa(members, declared_algorithm),
        _ => Err(UnsupportedKeyType),
    }
}

/// The decoded bytes of a canonical Base64URL member (no padding)
fn decoded(
    members: &Map<String, Value>,
    name: &str,
) -> Result<Vec<u8>, UnusableProviderKey> {
    text(members, name)
        .and_then(|encoded| URL_SAFE_NO_PAD.decode(encoded).ok())
        .filter(|bytes| !bytes.is_empty())
        .ok_or(MalformedMaterial)
}

fn member(
    members: &Map<String, Value>,
    name: &str,
    expected_len: usize,
) -> Result<String, UnusableProviderKey> {
    if decoded(members, name)?.len() != expected_len {
        return Err(MalformedMaterial);
    }

    text(members, name)
        .map(str::to_string)
        .ok_or(MalformedMaterial)
}

fn read_rsa(
    members: &Map<String, Value>,
) -> Result<ProviderKeyMaterial, UnusableProviderKey> {
    let modulus = decoded(members, "n")?;
    let significant = modulus.iter().skip_while(|byte| **byte == 0).count();
    if significant < MINIMUM_RSA_MODULUS_BYTES {
        return Err(WeakRsaModulus);
    }
    decoded(members, "e")?;

    Ok(ProviderKeyMaterial::Rsa {
        modulus: text(members, "n").unwrap_or_default().to_string(),
        exponent: text(members, "e").unwrap_or_default().to_string(),
    })
}

fn read_elliptic_curve(
    members: &Map<String, Value>,
) -> Result<ProviderKeyMaterial, UnusableProviderKey> {
    let curve = text(members, "crv")
        .and_then(EllipticCurve::from_jwk_name)
        .ok_or(UnsupportedKeyType)?;

    Ok(ProviderKeyMaterial::EllipticCurve {
        curve,
        x: member(members, "x", curve.coordinate_len())?,
        y: member(members, "y", curve.coordinate_len())?,
    })
}

fn read_ed25519(
    members: &Map<String, Value>,
) -> Result<ProviderKeyMaterial, UnusableProviderKey> {
    if text(members, "crv") != Some("Ed25519") {
        return Err(UnsupportedKeyType);
    }

    Ok(ProviderKeyMaterial::Ed25519 {
        x: member(members, "x", ED25519_PUBLIC_KEY_BYTES)?,
    })
}

/// An `AKP` key (RFC 9964): `alg` is mandatory and names the parameter set
fn read_ml_dsa(
    members: &Map<String, Value>,
    declared_algorithm: Option<TokenSignatureAlgorithm>,
) -> Result<ProviderKeyMaterial, UnusableProviderKey> {
    let family = declared_algorithm
        .map(TokenSignatureAlgorithm::key_family)
        .ok_or(UnsupportedAlgorithm)?;
    let SignatureKeyFamily::MlDsa(parameter_set) = family else {
        return Err(UnsupportedAlgorithm);
    };

    let public_key = decoded(members, "pub")?;
    if public_key.len() != parameter_set.public_key_len() {
        return Err(MalformedMaterial);
    }

    Ok(ProviderKeyMaterial::MlDsa {
        parameter_set,
        public_key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_provider_keys::provider_token_test_doubles::TestProviderKey;
    use serde_json::json;

    fn with(mut jwk: Value, name: &str, value: Value) -> Value {
        jwk[name] = value;
        jwk
    }

    fn without(mut jwk: Value, name: &str) -> Value {
        jwk.as_object_mut().unwrap().remove(name);
        jwk
    }

    #[test]
    fn reads_one_key_of_each_family() {
        let cases = [
            (TestProviderKey::rsa("r"), SignatureKeyFamily::Rsa),
            (
                TestProviderKey::ec_p256("e"),
                SignatureKeyFamily::EllipticCurve,
            ),
            (TestProviderKey::ed25519("o"), SignatureKeyFamily::Ed25519),
            (
                TestProviderKey::ml_dsa_65("a"),
                SignatureKeyFamily::MlDsa(MlDsaParameterSet::MlDsa65),
            ),
        ];

        for (key, family) in cases {
            let read = ProviderKey::from_jwk(&key.jwk).unwrap();

            assert_eq!(read.family(), family);
            assert_eq!(read.kid(), key.jwk["kid"]);
        }
    }

    #[test]
    fn ignores_x5c_and_unknown_members() {
        let jwk = with(
            with(TestProviderKey::rsa("r").jwk, "x5c", json!(["AAAA"])),
            "x5t",
            json!("thumb"),
        );

        assert!(ProviderKey::from_jwk(&jwk).is_ok());
    }

    #[test]
    fn refuses_every_unusable_entry() {
        use UnusableProviderKey::*;

        let rsa = || TestProviderKey::rsa("r").jwk;
        let ec = || TestProviderKey::ec_p256("e").jwk;
        let okp = || TestProviderKey::ed25519("o").jwk;
        let akp = || TestProviderKey::ml_dsa_65("a").jwk;
        let weak = TestProviderKey::rsa_of_bits("w", 1024).jwk;

        let cases = [
            (json!("not an object"), NotAnObject),
            (with(rsa(), "d", json!("AAAA")), PrivateMaterial),
            (with(akp(), "priv", json!("AAAA")), PrivateMaterial),
            (with(rsa(), "k", json!("AAAA")), PrivateMaterial),
            (with(rsa(), "use", json!("enc")), NotForSignatures),
            (without(rsa(), "kid"), MissingKid),
            (with(rsa(), "kid", json!("")), MissingKid),
            (with(rsa(), "kid", json!(7)), MissingKid),
            (with(rsa(), "alg", json!("RSA-OAEP")), UnsupportedAlgorithm),
            (with(rsa(), "alg", json!("HS256")), UnsupportedAlgorithm),
            (with(rsa(), "alg", json!(1)), UnsupportedAlgorithm),
            (with(rsa(), "kty", json!("oct")), UnsupportedKeyType),
            (without(rsa(), "kty"), UnsupportedKeyType),
            (with(ec(), "crv", json!("secp256k1")), UnsupportedKeyType),
            (with(ec(), "crv", json!("P-521")), UnsupportedKeyType),
            (with(okp(), "crv", json!("X25519")), UnsupportedKeyType),
            (with(okp(), "crv", json!("Ed448")), UnsupportedKeyType),
            (weak, WeakRsaModulus),
            (without(rsa(), "e"), MalformedMaterial),
            (with(rsa(), "n", json!("***")), MalformedMaterial),
            (with(ec(), "x", json!("AAAA")), MalformedMaterial),
            (without(ec(), "y"), MalformedMaterial),
            (with(okp(), "x", json!("AAAA")), MalformedMaterial),
            (with(akp(), "pub", json!("AAAA")), MalformedMaterial),
            (without(akp(), "pub"), MalformedMaterial),
            (without(akp(), "alg"), UnsupportedAlgorithm),
            (with(akp(), "alg", json!("RS256")), UnsupportedAlgorithm),
            (with(akp(), "alg", json!("ML-DSA-44")), MalformedMaterial),
            (with(rsa(), "alg", json!("ES256")), AlgorithmDoesNotFitKey),
            (with(ec(), "alg", json!("ES384")), AlgorithmDoesNotFitKey),
            (with(okp(), "alg", json!("RS256")), AlgorithmDoesNotFitKey),
        ];

        for (jwk, expected) in cases {
            assert_eq!(
                ProviderKey::from_jwk(&jwk).unwrap_err(),
                expected,
                "{jwk}"
            );
        }
    }

    #[test]
    fn a_declared_algorithm_is_the_only_one_admitted() {
        use TokenSignatureAlgorithm::*;

        let open = ProviderKey::from_jwk(&TestProviderKey::rsa("r").jwk);
        let open = open.unwrap();
        let pinned = with(TestProviderKey::rsa("r").jwk, "alg", json!("RS256"));
        let pinned = ProviderKey::from_jwk(&pinned).unwrap();

        for algorithm in [Rs256, Rs384, Rs512, Ps256, Ps384, Ps512] {
            assert!(open.admits(algorithm));
            assert_eq!(pinned.admits(algorithm), algorithm == Rs256);
        }
    }

    #[test]
    fn an_elliptic_curve_admits_only_its_own_algorithm() {
        let key =
            ProviderKey::from_jwk(&TestProviderKey::ec_p256("e").jwk).unwrap();

        assert!(key.admits(TokenSignatureAlgorithm::Es256));
        assert!(!key.admits(TokenSignatureAlgorithm::Es384));
    }
}

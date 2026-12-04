use super::MlDsaParameterSet;

use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// The kind of public key a signature algorithm verifies with
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignatureKeyFamily {
    Rsa,
    EllipticCurve,
    Ed25519,
    MlDsa(MlDsaParameterSet),
}

/// Every JWS algorithm the gateway accepts on a token it did not issue
///
/// A closed list of asymmetric signature algorithms, named as in JOSE
/// (RFC 7518, RFC 8037, RFC 9964). `none` and the symmetric `HS*` family are
/// not members, so no token and no configuration can select them: a name
/// outside this list does not parse.
///
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum TokenSignatureAlgorithm {
    Rs256,
    Rs384,
    Rs512,
    Ps256,
    Ps384,
    Ps512,
    Es256,
    Es384,
    EdDsa,
    MlDsa44,
    MlDsa65,
    MlDsa87,
}

impl TokenSignatureAlgorithm {
    pub const ALL: [Self; 12] = [
        Self::Rs256,
        Self::Rs384,
        Self::Rs512,
        Self::Ps256,
        Self::Ps384,
        Self::Ps512,
        Self::Es256,
        Self::Es384,
        Self::EdDsa,
        Self::MlDsa44,
        Self::MlDsa65,
        Self::MlDsa87,
    ];

    /// The JOSE `alg` name
    pub fn jose_name(self) -> &'static str {
        match self {
            Self::Rs256 => "RS256",
            Self::Rs384 => "RS384",
            Self::Rs512 => "RS512",
            Self::Ps256 => "PS256",
            Self::Ps384 => "PS384",
            Self::Ps512 => "PS512",
            Self::Es256 => "ES256",
            Self::Es384 => "ES384",
            Self::EdDsa => "EdDSA",
            Self::MlDsa44 => "ML-DSA-44",
            Self::MlDsa65 => "ML-DSA-65",
            Self::MlDsa87 => "ML-DSA-87",
        }
    }

    /// The key family this algorithm verifies with
    pub fn key_family(self) -> SignatureKeyFamily {
        match self {
            Self::Rs256
            | Self::Rs384
            | Self::Rs512
            | Self::Ps256
            | Self::Ps384
            | Self::Ps512 => SignatureKeyFamily::Rsa,
            Self::Es256 | Self::Es384 => SignatureKeyFamily::EllipticCurve,
            Self::EdDsa => SignatureKeyFamily::Ed25519,
            Self::MlDsa44 => {
                SignatureKeyFamily::MlDsa(MlDsaParameterSet::MlDsa44)
            }
            Self::MlDsa65 => {
                SignatureKeyFamily::MlDsa(MlDsaParameterSet::MlDsa65)
            }
            Self::MlDsa87 => {
                SignatureKeyFamily::MlDsa(MlDsaParameterSet::MlDsa87)
            }
        }
    }
}

/// A JWS `alg` name outside the accepted list
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnacceptedSignatureAlgorithm(pub String);

impl fmt::Display for UnacceptedSignatureAlgorithm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "signature algorithm {:?} is not accepted",
            self.0
        )
    }
}

impl FromStr for TokenSignatureAlgorithm {
    type Err = UnacceptedSignatureAlgorithm;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|algorithm| algorithm.jose_name() == name)
            .ok_or_else(|| UnacceptedSignatureAlgorithm(name.to_string()))
    }
}

impl TryFrom<String> for TokenSignatureAlgorithm {
    type Error = UnacceptedSignatureAlgorithm;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

impl From<TokenSignatureAlgorithm> for String {
    fn from(algorithm: TokenSignatureAlgorithm) -> Self {
        algorithm.jose_name().to_string()
    }
}

impl fmt::Display for TokenSignatureAlgorithm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.jose_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_member_round_trips_through_its_jose_name() {
        for algorithm in TokenSignatureAlgorithm::ALL {
            let name = algorithm.jose_name();

            assert_eq!(name.parse::<TokenSignatureAlgorithm>(), Ok(algorithm));
            assert_eq!(
                serde_json::to_string(&algorithm).unwrap(),
                format!("\"{name}\"")
            );
            assert_eq!(
                serde_json::from_str::<TokenSignatureAlgorithm>(&format!(
                    "\"{name}\""
                ))
                .unwrap(),
                algorithm
            );
        }
    }

    #[test]
    fn symmetric_absent_and_unknown_algorithms_do_not_parse() {
        let refused = [
            "none",
            "None",
            "NONE",
            "HS256",
            "HS384",
            "HS512",
            "",
            "rs256",
            "eddsa",
            "ES256K",
            "ES512",
            "ML-DSA",
            "ML-DSA-65 ",
            "RS256\0",
        ];

        for name in refused {
            assert_eq!(
                name.parse::<TokenSignatureAlgorithm>(),
                Err(UnacceptedSignatureAlgorithm(name.to_string())),
                "{name:?} must not be accepted"
            );
            assert!(serde_json::from_value::<TokenSignatureAlgorithm>(
                serde_json::Value::String(name.to_string())
            )
            .is_err());
        }
    }

    #[test]
    fn each_algorithm_belongs_to_one_key_family() {
        use SignatureKeyFamily::*;
        use TokenSignatureAlgorithm::*;

        for algorithm in [Rs256, Rs384, Rs512, Ps256, Ps384, Ps512] {
            assert_eq!(algorithm.key_family(), Rsa);
        }
        for algorithm in [Es256, Es384] {
            assert_eq!(algorithm.key_family(), EllipticCurve);
        }
        assert_eq!(EdDsa.key_family(), Ed25519);
        assert_eq!(MlDsa44.key_family(), MlDsa(MlDsaParameterSet::MlDsa44));
        assert_eq!(MlDsa65.key_family(), MlDsa(MlDsaParameterSet::MlDsa65));
        assert_eq!(MlDsa87.key_family(), MlDsa(MlDsaParameterSet::MlDsa87));
    }
}

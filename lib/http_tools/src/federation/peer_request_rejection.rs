use crate::functions::MalformedJws;

use std::fmt;

/// Why a signed peer request was refused
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerRequestRejection {
    Malformed,
    UnsupportedAlgorithm,
    WrongType,
    /// The caller does not (or no longer) publish this `kid`; the callee may
    /// re-fetch the caller's keys once before refusing
    UnknownKid(String),
    BadSignature,
    WrongAudience,
    /// An assertion names another issuer or another subject
    WrongSubject,
    Expired,
    IssuedInFuture,
    /// Method, path or body differ from what was signed
    RequestMismatch,
    /// A valid assertion of another kind than the one asked for; ignored,
    /// never an error (FED-41)
    UnknownKind(String),
    /// The keys stored for the peer include an ML-DSA-65 key, and what it
    /// sent carries no ML-DSA-65 signature
    MissingPostQuantumSignature,
    /// The ML-DSA-65 signature is not a valid one of the peer
    InvalidPostQuantumSignature,
    /// Both signatures are valid, over different claims
    PostQuantumClaimsMismatch,
}

impl From<MalformedJws> for PeerRequestRejection {
    fn from(_: MalformedJws) -> Self {
        Self::Malformed
    }
}

impl fmt::Display for PeerRequestRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed peer request signature"),
            Self::UnsupportedAlgorithm => f.write_str("unsupported algorithm"),
            Self::WrongType => f.write_str("not a peer request token"),
            Self::UnknownKid(kid) => write!(f, "unknown key id {kid}"),
            Self::BadSignature => f.write_str("invalid signature"),
            Self::WrongAudience => f.write_str("wrong audience"),
            Self::WrongSubject => f.write_str("wrong issuer or subject"),
            Self::Expired => f.write_str("expired"),
            Self::IssuedInFuture => f.write_str("issued in the future"),
            Self::UnknownKind(kind) => {
                write!(f, "unknown assertion kind {kind}")
            }
            Self::MissingPostQuantumSignature => {
                f.write_str("missing post-quantum signature")
            }
            Self::InvalidPostQuantumSignature => {
                f.write_str("invalid post-quantum signature")
            }
            Self::PostQuantumClaimsMismatch => {
                f.write_str("the two signatures cover different claims")
            }
            Self::RequestMismatch => {
                f.write_str("method, path or body differ from the signature")
            }
        }
    }
}

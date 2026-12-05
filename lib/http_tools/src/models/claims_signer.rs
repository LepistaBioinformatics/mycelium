use mycelium_base::utils::errors::MappedErrors;
use serde::Serialize;

/// A versioned key that signs claims as a compact JWS
///
/// Implemented by the Ed25519 and the ML-DSA signers, so what the gateway
/// signs is written once and issued under either algorithm.
///
pub trait ClaimsSigner {
    /// Sign claims as a compact JWS, with an optional `typ` in its header
    fn sign_typed_claims<T: Serialize>(
        &self,
        typ: Option<&str>,
        claims: &T,
    ) -> Result<String, MappedErrors>;
}

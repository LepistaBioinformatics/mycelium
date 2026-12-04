/// The signatures one peer request carries (D-9)
///
/// Both are compact JWS over the same claims. The ML-DSA-65 one is present
/// only while this instance signs in `dual` mode.
///
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerRequestSignatures {
    /// The EdDSA signature, always sent
    pub classical: String,

    /// The ML-DSA-65 signature over the same claims
    pub post_quantum: Option<String>,
}

impl PeerRequestSignatures {
    /// A request signed with the Ed25519 key alone
    pub fn classical_only(classical: impl Into<String>) -> Self {
        Self {
            classical: classical.into(),
            post_quantum: None,
        }
    }
}

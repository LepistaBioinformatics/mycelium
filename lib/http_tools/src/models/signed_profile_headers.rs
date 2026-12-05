/// The headers of one request that carry a profile and its signatures
///
/// `post_quantum_signature` is the value of
/// `x-mycelium-profile-signature-pq`, when the request has one. Whether it
/// is required is the verifier's policy, never the request's choice.
///
#[derive(Clone, Copy, Debug)]
pub struct SignedProfileHeaders<'a> {
    pub profile: &'a str,
    pub signature: &'a str,
    pub post_quantum_signature: Option<&'a str>,
}

impl<'a> SignedProfileHeaders<'a> {
    /// A profile with its Ed25519 signature only
    pub fn classical(profile: &'a str, signature: &'a str) -> Self {
        Self {
            profile,
            signature,
            post_quantum_signature: None,
        }
    }

    /// A profile with both signatures
    pub fn dual(
        profile: &'a str,
        signature: &'a str,
        post_quantum_signature: &'a str,
    ) -> Self {
        Self {
            profile,
            signature,
            post_quantum_signature: Some(post_quantum_signature),
        }
    }
}

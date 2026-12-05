use super::{VersionedEd25519Signer, VersionedMlDsaSigner};

/// The keys the gateway signs a downstream profile with
///
/// The Ed25519 signer is always there. The ML-DSA signer exists only when
/// post-quantum signatures are `dual`; both then carry the same version.
///
#[derive(Debug)]
pub struct ProfileSigners {
    classical: VersionedEd25519Signer,
    post_quantum: Option<VersionedMlDsaSigner>,
}

impl ProfileSigners {
    pub fn classical_only(classical: VersionedEd25519Signer) -> Self {
        Self {
            classical,
            post_quantum: None,
        }
    }

    pub fn dual(
        classical: VersionedEd25519Signer,
        post_quantum: VersionedMlDsaSigner,
    ) -> Self {
        Self {
            classical,
            post_quantum: Some(post_quantum),
        }
    }

    pub fn classical(&self) -> &VersionedEd25519Signer {
        &self.classical
    }

    pub fn post_quantum(&self) -> Option<&VersionedMlDsaSigner> {
        self.post_quantum.as_ref()
    }
}

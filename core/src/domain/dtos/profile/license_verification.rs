use super::LicensedResource;

/// Which licenses a profile may act on (GLA-09)
///
/// Set by the gateway from the instance policy after the profile is loaded;
/// never serialized, so neither the profile cache nor the downstream header
/// ever carries it.
///
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LicenseVerification {
    /// Only licenses whose invitation was accepted (`verified == true`)
    AcceptedOnly,

    /// Every license, pending invitations included (behaviour before the
    /// policy existed)
    #[default]
    IncludePending,
}

impl LicenseVerification {
    /// Whether a license grants anything under this policy
    pub fn admits(&self, license: &LicensedResource) -> bool {
        match self {
            Self::AcceptedOnly => license.verified,
            Self::IncludePending => true,
        }
    }
}

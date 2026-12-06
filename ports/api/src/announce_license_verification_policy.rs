use crate::license_verification_policy::LicenseVerificationPolicy;

/// Warn at boot while pending invitations still grant access (D1, GLA-17)
///
/// Also the first read of the policy, so the cache is warm before traffic.
/// Never fatal: an unreadable value is logged by the policy and read as off.
#[tracing::instrument(name = "announce_license_verification_policy", skip_all)]
pub(crate) async fn announce_license_verification_policy(
    policy: &LicenseVerificationPolicy,
) {
    if policy.requires_accepted_licenses().await {
        tracing::info!(
            "license verification enforced: pending invitations grant nothing"
        );
        return;
    }

    tracing::warn!(
        "DEPRECATION: pending invitations still grant access. The next major \
         release will require accepted invitations by default; enable it now \
         with the staff JSON-RPC method \
         `staff.instance.setLicenseVerification`."
    );
}

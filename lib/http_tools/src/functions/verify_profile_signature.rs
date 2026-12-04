use super::{
    decode_and_decompress_profile_from_base64, verify_profile_signature_jws,
};
use crate::models::{
    ProfileSignatureScheme, ProfileSignatureVerifier, SignedProfileHeaders,
};

use myc_core::domain::dtos::{
    profile::Profile,
    profile_signature::{ProfileSignatureRejection, UnixTimestampSeconds},
};

/// Verify that the signature headers authenticate the profile header
///
/// Strict, local check of the contract shared with every SDK. The Ed25519
/// signature is always required. Under the `dual` policy the ML-DSA-65
/// signature is required as well and checked by the same rules against the
/// same profile, audience and time window: a missing, malformed or invalid
/// one refuses the profile even when the Ed25519 signature is valid. Under
/// `classical` a post-quantum header is ignored. The profile is not decoded
/// here; see `verify_and_decode_profile`.
///
#[tracing::instrument(name = "verify_profile_signature", skip_all)]
pub fn verify_profile_signature(
    headers: &SignedProfileHeaders<'_>,
    verifier: &ProfileSignatureVerifier,
    now: UnixTimestampSeconds,
) -> Result<(), ProfileSignatureRejection> {
    if headers.profile.is_empty() {
        return Err(ProfileSignatureRejection::MissingProfile);
    }

    verify_profile_signature_jws(
        headers.profile,
        headers.signature,
        ProfileSignatureScheme::Classical,
        verifier,
        now,
    )?;

    if !verifier.policy().requires_post_quantum() {
        return Ok(());
    }

    verify_profile_signature_jws(
        headers.profile,
        headers.post_quantum_signature.unwrap_or_default(),
        ProfileSignatureScheme::PostQuantum,
        verifier,
        now,
    )
}

/// Verify the signatures, then decode the profile (`invalid_profile`)
#[tracing::instrument(name = "verify_and_decode_profile", skip_all)]
pub fn verify_and_decode_profile(
    headers: &SignedProfileHeaders<'_>,
    verifier: &ProfileSignatureVerifier,
    now: UnixTimestampSeconds,
) -> Result<Profile, ProfileSignatureRejection> {
    verify_profile_signature(headers, verifier, now)?;

    decode_and_decompress_profile_from_base64(headers.profile.to_string())
        .map_err(|_| ProfileSignatureRejection::InvalidProfile)
}

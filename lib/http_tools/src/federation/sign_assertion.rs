use super::{AssertionClaims, ASSERTION_TYP};
use crate::models::ClaimsSigner;

use mycelium_base::utils::errors::MappedErrors;
use serde::Serialize;

/// Sign an assertion as a compact JWS with one of the issuer's federation
/// keys; the same claims signed with each key are one dual-signed assertion
pub fn sign_assertion<S: ClaimsSigner, P: Serialize>(
    signer: &S,
    claims: &AssertionClaims<P>,
) -> Result<String, MappedErrors> {
    signer.sign_typed_claims(Some(ASSERTION_TYP), claims)
}

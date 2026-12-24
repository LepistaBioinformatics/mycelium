use crate::domain::dtos::profile::{LicensedResource, TenantOwnership};

use std::collections::HashSet;
use uuid::Uuid;

/// Drop the grants identical to an earlier one (PROF-03)
///
/// Grants of the same role that differ in anything else, such as the
/// verification or the per-guest flags, are all kept: dropping one could
/// drop access the account holds.
pub(super) fn deduplicate_licenses(
    licenses: Vec<LicensedResource>,
) -> Vec<LicensedResource> {
    let mut kept = Vec::with_capacity(licenses.len());

    for license in licenses {
        if !kept.contains(&license) {
            kept.push(license);
        }
    }

    kept
}

/// One ownership per tenant; the first one wins (PROF-04)
pub(super) fn deduplicate_ownership(
    ownership: Vec<TenantOwnership>,
) -> Vec<TenantOwnership> {
    let mut seen = HashSet::<Uuid>::new();

    ownership
        .into_iter()
        .filter(|tenant| seen.insert(tenant.id))
        .collect()
}

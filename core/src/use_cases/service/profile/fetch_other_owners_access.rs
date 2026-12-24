use super::unpaginated_records::unpaginated_records;
use crate::domain::{
    dtos::{
        email::Email,
        profile::{LicensedResource, Owner, TenantOwnership},
        security_group::PermissionedRole,
    },
    entities::LicensedResourcesFetching,
};

use futures::future;
use mycelium_base::utils::errors::MappedErrors;
use uuid::Uuid;

/// The grants and tenant ownership of the account's other addresses
/// (PROF-03, PROF-04), read in parallel
#[tracing::instrument(name = "fetch_other_owners_access", skip_all)]
pub(super) async fn fetch_other_owners_access(
    other_owners: &[Owner],
    tenant: Option<Uuid>,
    roles: Option<Vec<PermissionedRole>>,
    was_verified: Option<bool>,
    repo: &dyn LicensedResourcesFetching,
) -> Result<(Vec<LicensedResource>, Vec<TenantOwnership>), MappedErrors> {
    let emails = other_owners
        .iter()
        .map(|owner| Email::from_string(owner.email.to_owned()))
        .collect::<Result<Vec<_>, _>>()?;

    let (licenses, ownership) = future::join(
        future::join_all(emails.iter().map(|email| {
            repo.list_licensed_resources(
                email.to_owned(),
                tenant,
                roles.to_owned(),
                None,
                was_verified,
            )
        })),
        future::join_all(emails.iter().map(|email| {
            repo.list_tenants_ownership(email.to_owned(), tenant)
        })),
    )
    .await;

    let mut licensed_resources = Vec::new();
    for response in licenses {
        licensed_resources.extend(unpaginated_records(response?, "licenses")?);
    }

    let mut tenants_ownership = Vec::new();
    for response in ownership {
        tenants_ownership.extend(unpaginated_records(response?, "ownership")?);
    }

    Ok((licensed_resources, tenants_ownership))
}

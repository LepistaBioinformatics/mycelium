use super::{
    deduplicate_account_access::{deduplicate_licenses, deduplicate_ownership},
    fetch_other_owners_access::fetch_other_owners_access,
    unpaginated_records::unpaginated_records,
};
use crate::domain::{
    dtos::{
        email::Email,
        profile::{LicensedResources, Profile, TenantsOwnership},
        security_group::PermissionedRole,
    },
    entities::{LicensedResourcesFetching, ProfileFetching},
};

use futures::future;
use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ProfileResponse {
    RegisteredUser(Profile),
    UnregisteredUser(Email),
}

/// Fetch the user profile from email address.
///
/// The profile is the account's: when the account holds more than one
/// address, the grants and tenant ownership of every address are merged,
/// without duplicates (PROF-03, PROF-04).
#[tracing::instrument(
    name = "fetch_profile_from_email", 
    fields(
        email = %email.redacted_email(),
    ),
    skip(email, profile_fetching_repo, licensed_resources_fetching_repo)
)]
pub async fn fetch_profile_from_email(
    email: Email,
    was_verified: Option<bool>,
    tenant: Option<Uuid>,
    roles: Option<Vec<PermissionedRole>>,
    profile_fetching_repo: Box<&dyn ProfileFetching>,
    licensed_resources_fetching_repo: Box<&dyn LicensedResourcesFetching>,
) -> Result<ProfileResponse, MappedErrors> {
    // ? -----------------------------------------------------------------------
    // ? Fetch the profile and guest from database
    // ? -----------------------------------------------------------------------

    let (profile, licenses, ownership) = future::join3(
        profile_fetching_repo.get_from_email(email.to_owned()),
        licensed_resources_fetching_repo.list_licensed_resources(
            email.to_owned(),
            tenant,
            roles.to_owned(),
            None,
            was_verified,
        ),
        licensed_resources_fetching_repo
            .list_tenants_ownership(email.to_owned(), tenant),
    )
    .await;

    // ? -----------------------------------------------------------------------
    // ? Validate profile response
    // ? -----------------------------------------------------------------------

    let mut profile = match profile? {
        FetchResponseKind::NotFound(_) => {
            return Ok(ProfileResponse::UnregisteredUser(email))
        }
        FetchResponseKind::Found(profile) => profile,
    };

    // ? -----------------------------------------------------------------------
    // ? Validate guests and ownership responses
    // ? -----------------------------------------------------------------------

    let mut licenses = unpaginated_records(licenses?, "licenses")?;
    let mut ownership = unpaginated_records(ownership?, "ownership")?;

    // ? -----------------------------------------------------------------------
    // ? Merge the access of the account's other addresses
    // ? -----------------------------------------------------------------------

    if profile.owners.len() > 1 {
        let (other_licenses, other_ownership) = fetch_other_owners_access(
            &profile.owners[1..],
            tenant,
            roles,
            was_verified,
            *licensed_resources_fetching_repo,
        )
        .await?;

        licenses.extend(other_licenses);
        ownership.extend(other_ownership);
    }

    profile.licensed_resources = non_empty(deduplicate_licenses(licenses))
        .map(LicensedResources::Records);

    profile.tenants_ownership = non_empty(deduplicate_ownership(ownership))
        .map(TenantsOwnership::Records);

    // ? -----------------------------------------------------------------------
    // ? Return a positive response
    // ? -----------------------------------------------------------------------

    Ok(ProfileResponse::RegisteredUser(profile))
}

fn non_empty<T>(records: Vec<T>) -> Option<Vec<T>> {
    match records.is_empty() {
        true => None,
        false => Some(records),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{
        profile::{LicensedResource, Owner, TenantOwnership},
        related_accounts::RelatedAccounts,
    };

    use async_trait::async_trait;
    use mycelium_base::entities::FetchManyResponseKind;

    struct MockProfileRepo;

    #[async_trait]
    impl ProfileFetching for MockProfileRepo {
        async fn get_from_email(
            &self,
            email: Email,
        ) -> Result<FetchResponseKind<Profile, String>, MappedErrors> {
            Ok(FetchResponseKind::Found(Profile::new(
                vec![Owner {
                    id: Uuid::new_v4(),
                    email: email.email(),
                    first_name: None,
                    last_name: None,
                    username: None,
                    is_principal: true,
                }],
                Uuid::new_v4(),
                false,
                false,
                false,
                true,
                true,
                true,
                false,
                false,
                None,
                None,
                None,
            )))
        }

        async fn get_from_token(
            &self,
            _: String,
        ) -> Result<FetchResponseKind<Profile, String>, MappedErrors> {
            unimplemented!()
        }
    }

    struct MockLicensedResourcesRepo {
        paginated_licenses: bool,
        paginated_ownership: bool,
    }

    #[async_trait]
    impl LicensedResourcesFetching for MockLicensedResourcesRepo {
        async fn list_licensed_resources(
            &self,
            _: Email,
            _: Option<Uuid>,
            _: Option<Vec<PermissionedRole>>,
            _: Option<RelatedAccounts>,
            _: Option<bool>,
        ) -> Result<FetchManyResponseKind<LicensedResource>, MappedErrors>
        {
            match self.paginated_licenses {
                true => Ok(FetchManyResponseKind::FoundPaginated {
                    count: 0,
                    skip: None,
                    size: None,
                    records: vec![],
                }),
                false => Ok(FetchManyResponseKind::NotFound),
            }
        }

        async fn list_tenants_ownership(
            &self,
            _: Email,
            _: Option<Uuid>,
        ) -> Result<FetchManyResponseKind<TenantOwnership>, MappedErrors>
        {
            match self.paginated_ownership {
                true => Ok(FetchManyResponseKind::FoundPaginated {
                    count: 0,
                    skip: None,
                    size: None,
                    records: vec![],
                }),
                false => Ok(FetchManyResponseKind::NotFound),
            }
        }
    }

    async fn run(
        paginated_licenses: bool,
        paginated_ownership: bool,
    ) -> Result<ProfileResponse, MappedErrors> {
        fetch_profile_from_email(
            Email::from_string("user@domain.com".to_string()).unwrap(),
            None,
            None,
            None,
            Box::new(&MockProfileRepo),
            Box::new(&MockLicensedResourcesRepo {
                paginated_licenses,
                paginated_ownership,
            }),
        )
        .await
    }

    #[tokio::test]
    async fn non_paginated_responses_return_registered_user() {
        let response = run(false, false).await;

        assert!(matches!(response, Ok(ProfileResponse::RegisteredUser(_))));
    }

    #[tokio::test]
    async fn paginated_licenses_return_error_instead_of_panic() {
        assert!(run(true, false).await.is_err());
    }

    #[tokio::test]
    async fn paginated_ownership_return_error_instead_of_panic() {
        assert!(run(false, true).await.is_err());
    }

    // ? -----------------------------------------------------------------------
    // ? Accounts with more than one address (PROF-03, PROF-04)
    // ? -----------------------------------------------------------------------

    use crate::domain::dtos::guest_role::Permission;
    use std::{collections::HashMap, sync::Mutex};

    const SIGNED_IN: &str = "user-01@example.com";
    const OTHER: &str = "user-02@example.com";

    fn owner(email: &str, is_principal: bool) -> Owner {
        Owner {
            id: Uuid::new_v4(),
            email: email.to_string(),
            first_name: None,
            last_name: None,
            username: None,
            is_principal,
        }
    }

    /// The account profile: the signed-in address first, then the others
    struct AccountProfileRepo {
        others: Vec<&'static str>,
    }

    #[async_trait]
    impl ProfileFetching for AccountProfileRepo {
        async fn get_from_email(
            &self,
            email: Email,
        ) -> Result<FetchResponseKind<Profile, String>, MappedErrors> {
            let mut owners = vec![owner(&email.email(), false)];
            owners.extend(self.others.iter().map(|other| owner(other, true)));

            Ok(FetchResponseKind::Found(Profile::new(
                owners,
                Uuid::new_v4(),
                false,
                false,
                false,
                true,
                true,
                true,
                false,
                false,
                None,
                None,
                None,
            )))
        }

        async fn get_from_token(
            &self,
            _: String,
        ) -> Result<FetchResponseKind<Profile, String>, MappedErrors> {
            unimplemented!()
        }
    }

    /// Grants and ownership by address; records every address it was
    /// asked about
    #[derive(Default)]
    struct AccessByEmailRepo {
        licenses: HashMap<String, Vec<LicensedResource>>,
        ownership: HashMap<String, Vec<TenantOwnership>>,
        asked: Mutex<Vec<String>>,
    }

    impl AccessByEmailRepo {
        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    fn found<T: Clone + serde::Serialize>(
        records: Option<&Vec<T>>,
    ) -> FetchManyResponseKind<T> {
        match records {
            Some(records) => FetchManyResponseKind::Found(records.to_owned()),
            None => FetchManyResponseKind::NotFound,
        }
    }

    #[async_trait]
    impl LicensedResourcesFetching for AccessByEmailRepo {
        async fn list_licensed_resources(
            &self,
            email: Email,
            _: Option<Uuid>,
            _: Option<Vec<PermissionedRole>>,
            _: Option<RelatedAccounts>,
            _: Option<bool>,
        ) -> Result<FetchManyResponseKind<LicensedResource>, MappedErrors>
        {
            self.asked
                .lock()
                .unwrap()
                .push(format!("lic:{}", email.email()));

            Ok(found(self.licenses.get(&email.email())))
        }

        async fn list_tenants_ownership(
            &self,
            email: Email,
            _: Option<Uuid>,
        ) -> Result<FetchManyResponseKind<TenantOwnership>, MappedErrors>
        {
            self.asked
                .lock()
                .unwrap()
                .push(format!("own:{}", email.email()));

            Ok(found(self.ownership.get(&email.email())))
        }
    }

    fn grant(
        tenant_id: Uuid,
        role_id: Uuid,
        perm: Permission,
    ) -> LicensedResource {
        LicensedResource {
            acc_id: tenant_id,
            sys_acc: false,
            tenant_id,
            acc_name: "Account 01".to_string(),
            role: "role-01".to_string(),
            role_id,
            perm,
            verified: true,
            permit_flags: None,
            deny_flags: None,
        }
    }

    fn tenant(id: Uuid) -> TenantOwnership {
        TenantOwnership {
            id,
            name: "Tenant 01".to_string(),
            since: chrono::Local::now(),
        }
    }

    async fn profile_of(
        others: Vec<&'static str>,
        access: &AccessByEmailRepo,
    ) -> Profile {
        let response = fetch_profile_from_email(
            Email::from_string(SIGNED_IN.to_string()).unwrap(),
            None,
            None,
            None,
            Box::new(&AccountProfileRepo { others }),
            Box::new(access),
        )
        .await
        .unwrap();

        match response {
            ProfileResponse::RegisteredUser(profile) => profile,
            ProfileResponse::UnregisteredUser(_) => panic!("expected a user"),
        }
    }

    fn licenses_of(profile: &Profile) -> Vec<LicensedResource> {
        match profile.licensed_resources.to_owned() {
            Some(LicensedResources::Records(records)) => records,
            _ => vec![],
        }
    }

    fn tenants_of(profile: &Profile) -> Vec<Uuid> {
        match profile.tenants_ownership.to_owned() {
            Some(TenantsOwnership::Records(records)) => {
                records.iter().map(|tenant| tenant.id).collect()
            }
            _ => vec![],
        }
    }

    #[tokio::test]
    async fn a_single_address_account_asks_only_about_its_address() {
        let access = AccessByEmailRepo::default();

        let profile = profile_of(vec![], &access).await;

        let mut asked = access.asked();
        asked.sort();
        assert_eq!(
            asked,
            vec![format!("lic:{SIGNED_IN}"), format!("own:{SIGNED_IN}")]
        );
        assert!(profile.licensed_resources.is_none());
        assert!(profile.tenants_ownership.is_none());
    }

    #[tokio::test]
    async fn a_grant_sent_to_another_address_reaches_the_profile() {
        let (tenant_id, role_id) = (Uuid::new_v4(), Uuid::new_v4());
        let mut access = AccessByEmailRepo::default();
        access.licenses.insert(
            OTHER.to_string(),
            vec![grant(tenant_id, role_id, Permission::Write)],
        );

        let profile = profile_of(vec![OTHER], &access).await;

        assert_eq!(
            licenses_of(&profile),
            vec![grant(tenant_id, role_id, Permission::Write)]
        );
        assert!(access.asked().contains(&format!("lic:{OTHER}")));
    }

    #[tokio::test]
    async fn a_tenant_owned_by_another_address_reaches_the_profile() {
        let tenant_id = Uuid::new_v4();
        let mut access = AccessByEmailRepo::default();
        access
            .ownership
            .insert(OTHER.to_string(), vec![tenant(tenant_id)]);

        let profile = profile_of(vec![OTHER], &access).await;

        assert_eq!(tenants_of(&profile), vec![tenant_id]);
        assert!(access.asked().contains(&format!("own:{OTHER}")));
    }

    #[tokio::test]
    async fn grants_and_tenants_of_every_address_are_deduplicated() {
        let (tenant_id, role_id) = (Uuid::new_v4(), Uuid::new_v4());
        let shared_tenant = Uuid::new_v4();
        let read = grant(tenant_id, role_id, Permission::Read);
        let write = grant(tenant_id, role_id, Permission::Write);
        let mut access = AccessByEmailRepo::default();
        access
            .licenses
            .insert(SIGNED_IN.to_string(), vec![read.to_owned()]);
        access
            .licenses
            .insert(OTHER.to_string(), vec![read.to_owned(), write.to_owned()]);
        access
            .ownership
            .insert(SIGNED_IN.to_string(), vec![tenant(shared_tenant)]);
        access
            .ownership
            .insert(OTHER.to_string(), vec![tenant(shared_tenant)]);

        let profile = profile_of(vec![OTHER], &access).await;

        assert_eq!(licenses_of(&profile), vec![read, write]);
        assert_eq!(tenants_of(&profile), vec![shared_tenant]);
    }

    #[tokio::test]
    async fn grants_differing_in_verification_are_all_kept() {
        let (tenant_id, role_id) = (Uuid::new_v4(), Uuid::new_v4());
        let verified = grant(tenant_id, role_id, Permission::Read);
        let pending = LicensedResource {
            verified: false,
            ..verified.to_owned()
        };
        let mut access = AccessByEmailRepo::default();
        access
            .licenses
            .insert(SIGNED_IN.to_string(), vec![pending.to_owned()]);
        access
            .licenses
            .insert(OTHER.to_string(), vec![verified.to_owned()]);

        let profile = profile_of(vec![OTHER], &access).await;

        assert_eq!(licenses_of(&profile), vec![pending, verified]);
    }
}

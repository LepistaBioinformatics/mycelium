use super::{
    license_verification::LicenseVerification, FederatedResources,
    LicensedResource, LicensedResources, Profile,
};

use std::str::FromStr;

/// The licenses a profile may act on, under its verification policy (GLA-09)
///
/// `licensed_resources` itself stays raw: accepting an invitation and listing
/// pending invitations need the pending licenses (GLA-14). Every filter and
/// terminal check reads `effective_licenses` instead.
///
impl Profile {
    /// Ignore licenses whose invitation was not accepted yet, in this profile
    /// and in every profile a filter derives from it
    pub fn requiring_accepted_licenses(self) -> Self {
        Self {
            license_verification: LicenseVerification::AcceptedOnly,
            ..self
        }
    }

    /// The policy filters apply to the licenses of this profile
    pub fn license_verification(&self) -> LicenseVerification {
        self.license_verification
    }

    /// The licenses the policy admits, for code outside the filters
    ///
    /// With `IncludePending` this is `licensed_resources` unchanged.
    pub fn effective_licensed_resources(&self) -> Option<LicensedResources> {
        match self.license_verification {
            LicenseVerification::IncludePending => {
                self.licensed_resources.clone()
            }
            LicenseVerification::AcceptedOnly => {
                records_or_none(self.effective_licenses())
            }
        }
    }

    /// Whether the policy admits at least one license
    pub fn has_effective_licenses(&self) -> bool {
        self.effective_licensed_resources().is_some()
    }

    /// A copy holding only accepted licenses, for the downstream header
    ///
    /// The variant (`records` or `urls`) and the kept entries are unchanged;
    /// no license left gives `None`. Federated grants are filtered the same
    /// way: a peer without the policy may assert pending ones.
    pub fn without_pending_licenses(&self) -> Profile {
        Self {
            licensed_resources: self
                .licensed_resources
                .as_ref()
                .and_then(accepted_only),
            federated_resources: self
                .federated_resources
                .as_ref()
                .and_then(accepted_federated_only),
            ..self.clone()
        }
    }

    pub(super) fn effective_licenses(&self) -> Vec<LicensedResource> {
        self.licensed_resources
            .as_ref()
            .map(|resources| resources.to_licenses_vector())
            .unwrap_or_default()
            .into_iter()
            .filter(|license| self.license_verification.admits(license))
            .collect()
    }

    /// The effective licenses `keep` accepts, `None` when there is none
    pub(super) fn narrowed_licenses(
        &self,
        keep: impl Fn(&LicensedResource) -> bool,
    ) -> Option<LicensedResources> {
        records_or_none(
            self.effective_licenses()
                .into_iter()
                .filter(|license| keep(license))
                .collect(),
        )
    }
}

pub(super) fn records_or_none(
    grants: Vec<LicensedResource>,
) -> Option<LicensedResources> {
    match grants.is_empty() {
        true => None,
        false => Some(LicensedResources::Records(grants)),
    }
}

fn accepted_only(resources: &LicensedResources) -> Option<LicensedResources> {
    match resources {
        LicensedResources::Records(records) => records_or_none(
            records
                .iter()
                .filter(|license| license.verified)
                .cloned()
                .collect(),
        ),
        LicensedResources::Urls(urls) => urls_or_none(
            urls.iter()
                .filter(|url| url_is_accepted(url))
                .cloned()
                .collect(),
        ),
    }
}

fn accepted_federated_only(
    resources: &FederatedResources,
) -> Option<FederatedResources> {
    let accepted: Vec<_> = resources
        .0
        .iter()
        .filter(|resource| resource.grant.verified)
        .cloned()
        .collect();

    match accepted.is_empty() {
        true => None,
        false => Some(FederatedResources(accepted)),
    }
}

/// An unparseable URL has no known verification, so it is not accepted
fn url_is_accepted(url: &str) -> bool {
    LicensedResource::from_str(url).is_ok_and(|license| license.verified)
}

fn urls_or_none(urls: Vec<String>) -> Option<LicensedResources> {
    match urls.is_empty() {
        true => None,
        false => Some(LicensedResources::Urls(urls)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        actors::SystemActor,
        dtos::{
            guest_role::Permission, profile::FederatedResource,
            related_accounts::RelatedAccounts,
        },
    };

    use uuid::Uuid;

    const FLAG: &str = "feature-01";

    struct Fixture {
        tenant_id: Uuid,
        account_id: Uuid,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                tenant_id: Uuid::new_v4(),
                account_id: Uuid::new_v4(),
            }
        }

        fn license(&self, verified: bool) -> LicensedResource {
            LicensedResource {
                acc_id: self.account_id,
                sys_acc: true,
                tenant_id: self.tenant_id,
                acc_name: "account-01".to_string(),
                role: SystemActor::TenantManager.to_string(),
                role_id: Uuid::new_v4(),
                perm: Permission::Write,
                verified,
                permit_flags: Some(vec![FLAG.to_string()]),
                deny_flags: None,
            }
        }

        fn profile(&self, verified: &[bool]) -> Profile {
            let mut profile = Profile::default();
            profile.licensed_resources = Some(LicensedResources::Records(
                verified.iter().map(|v| self.license(*v)).collect(),
            ));
            profile
        }
    }

    fn count(profile: &Profile) -> usize {
        profile
            .licensed_resources
            .as_ref()
            .map(|resources| resources.to_licenses_vector().len())
            .unwrap_or_default()
    }

    fn filters(
        fixture: &Fixture,
    ) -> Vec<(&'static str, Box<dyn Fn(&Profile) -> Profile + '_>)> {
        vec![
            (
                "has_permit_flags",
                Box::new(|p| p.has_permit_flags(vec![FLAG])),
            ),
            (
                "has_not_deny_flags",
                Box::new(|p| p.has_not_deny_flags(vec!["denied-01"])),
            ),
            ("on_tenant", Box::new(|p| p.on_tenant(fixture.tenant_id))),
            (
                "on_tenant_as_manager",
                Box::new(|p| {
                    p.on_tenant_as_manager(fixture.tenant_id, Permission::Read)
                }),
            ),
            ("on_account", Box::new(|p| p.on_account(fixture.account_id))),
            (
                "with_system_accounts_access",
                Box::new(|p| p.with_system_accounts_access()),
            ),
            ("with_read_access", Box::new(|p| p.with_read_access())),
            ("with_write_access", Box::new(|p| p.with_write_access())),
            (
                "with_roles",
                Box::new(|p| p.with_roles(vec![SystemActor::TenantManager])),
            ),
            ("with_federated", Box::new(|p| p.with_federated())),
        ]
    }

    #[test]
    fn every_filter_drops_pending_licenses_only_when_accepted_only() {
        let fixture = Fixture::new();
        let raw = fixture.profile(&[true, false]);
        let enforced = raw.clone().requiring_accepted_licenses();

        for (name, filter) in filters(&fixture) {
            assert_eq!(count(&filter(&raw)), 2, "{name} include pending");
            assert_eq!(count(&filter(&enforced)), 1, "{name} accepted only");
            assert_eq!(
                filter(&enforced).license_verification(),
                LicenseVerification::AcceptedOnly,
                "{name} propagates the policy"
            );
        }
    }

    #[test]
    fn terminal_checks_refuse_pending_only_profiles_when_accepted_only() {
        let fixture = Fixture::new();
        let tenant_id = fixture.tenant_id;
        let raw = fixture.profile(&[false]);
        let enforced = raw.clone().requiring_accepted_licenses();

        type Check = fn(&Profile, Uuid) -> bool;
        let checks: [(&str, Check); 4] = [
            ("get_related_account_or_error", |p, _| {
                p.get_related_account_or_error().is_ok()
            }),
            ("get_ids_or_error", |p, _| p.get_ids_or_error().is_ok()),
            ("get_tenant_wide_permission_or_error", |p, t| {
                p.get_tenant_wide_permission_or_error(t, Permission::Read)
                    .is_ok()
            }),
            (
                "get_related_accounts_or_tenant_wide_permission_or_error",
                |p, t| {
                    p.get_related_accounts_or_tenant_wide_permission_or_error(
                        t,
                        Permission::Read,
                    )
                    .is_ok()
                },
            ),
        ];

        for (name, check) in checks {
            assert!(check(&raw, tenant_id), "{name} include pending");
            assert!(!check(&enforced, tenant_id), "{name} accepted only");
        }
    }

    #[test]
    fn terminal_checks_accept_verified_licenses_when_accepted_only() {
        let fixture = Fixture::new();
        let enforced = fixture
            .profile(&[true, false])
            .requiring_accepted_licenses();

        assert_eq!(
            enforced.get_related_account_or_error().unwrap(),
            RelatedAccounts::AllowedAccounts(vec![fixture.account_id])
        );
        assert_eq!(
            enforced.get_ids_or_error().unwrap(),
            vec![fixture.account_id]
        );
        assert_eq!(
            enforced
                .get_tenant_wide_permission_or_error(
                    fixture.tenant_id,
                    Permission::Read
                )
                .unwrap(),
            RelatedAccounts::HasTenantWidePrivileges(fixture.tenant_id)
        );
    }

    #[test]
    fn staff_and_manager_short_circuits_are_unchanged() {
        let fixture = Fixture::new();
        let mut staff = fixture.profile(&[false]).requiring_accepted_licenses();
        staff.is_staff = true;
        let mut manager = staff.clone();
        manager.is_staff = false;
        manager.is_manager = true;

        assert_eq!(
            staff.get_related_account_or_error().unwrap(),
            RelatedAccounts::HasStaffPrivileges
        );
        assert_eq!(
            manager.get_related_account_or_error().unwrap(),
            RelatedAccounts::HasManagerPrivileges
        );
        assert!(manager.get_ids_or_error().unwrap().is_empty());
    }

    #[test]
    fn the_policy_follows_a_whole_chain() {
        let fixture = Fixture::new();
        let enforced = fixture.profile(&[false]).requiring_accepted_licenses();

        let chained = enforced
            .on_tenant(fixture.tenant_id)
            .with_read_access()
            .with_roles(vec![SystemActor::TenantManager])
            .on_account(fixture.account_id);

        assert_eq!(
            chained.license_verification(),
            LicenseVerification::AcceptedOnly
        );
        assert!(chained.get_ids_or_error().is_err());
        assert!(fixture
            .profile(&[false])
            .on_tenant(fixture.tenant_id)
            .with_read_access()
            .get_ids_or_error()
            .is_ok());
    }

    #[test]
    fn effective_accessors_follow_the_policy() {
        let fixture = Fixture::new();
        let raw = fixture.profile(&[false]);
        let enforced = raw.clone().requiring_accepted_licenses();

        assert_eq!(raw.effective_licensed_resources(), raw.licensed_resources);
        assert!(raw.has_effective_licenses());
        assert!(enforced.effective_licensed_resources().is_none());
        assert!(!enforced.has_effective_licenses());
        assert_eq!(
            count(&Profile {
                licensed_resources: fixture
                    .profile(&[true, false])
                    .requiring_accepted_licenses()
                    .effective_licensed_resources(),
                ..Profile::default()
            }),
            1
        );
    }

    #[test]
    fn licensed_resources_stay_raw_for_invitation_flows() {
        let fixture = Fixture::new();
        let enforced = fixture.profile(&[false]).requiring_accepted_licenses();

        let raw = enforced.licensed_resources.unwrap().to_licenses_vector();

        assert_eq!(raw.len(), 1);
        assert!(!raw[0].verified);
    }

    #[test]
    fn without_pending_licenses_keeps_accepted_records() {
        let fixture = Fixture::new();
        let accepted = fixture.license(true);
        let mut profile = Profile::default();
        profile.licensed_resources = Some(LicensedResources::Records(vec![
            accepted.clone(),
            fixture.license(false),
        ]));

        assert_eq!(
            profile.without_pending_licenses().licensed_resources,
            Some(LicensedResources::Records(vec![accepted]))
        );
        assert!(fixture
            .profile(&[false])
            .without_pending_licenses()
            .licensed_resources
            .is_none());
    }

    #[test]
    fn without_pending_licenses_keeps_accepted_urls_unchanged() {
        let fixture = Fixture::new();
        let accepted = fixture.license(true).to_string();
        let mut profile = Profile::default();
        profile.licensed_resources = Some(LicensedResources::Urls(vec![
            accepted.clone(),
            fixture.license(false).to_string(),
            "not-a-license".to_string(),
        ]));

        assert_eq!(
            profile.without_pending_licenses().licensed_resources,
            Some(LicensedResources::Urls(vec![accepted]))
        );

        profile.licensed_resources =
            Some(LicensedResources::Urls(vec![fixture
                .license(false)
                .to_string()]));
        assert!(profile
            .without_pending_licenses()
            .licensed_resources
            .is_none());
    }

    #[test]
    fn without_pending_licenses_keeps_accepted_federated_grants() {
        let fixture = Fixture::new();
        let issuer = Uuid::new_v4();
        let federated = |verified: bool| FederatedResource {
            issuer,
            grant: fixture.license(verified),
        };
        let (accepted, pending) = (federated(true), federated(false));
        let mut profile = Profile::default();
        profile.federated_resources =
            Some(FederatedResources(vec![accepted.clone(), pending.clone()]));

        assert_eq!(
            profile.without_pending_licenses().federated_resources,
            Some(FederatedResources(vec![accepted]))
        );

        profile.federated_resources = Some(FederatedResources(vec![pending]));
        assert!(profile
            .without_pending_licenses()
            .federated_resources
            .is_none());
    }

    #[test]
    fn the_policy_is_never_serialized() {
        let fixture = Fixture::new();
        let raw = fixture.profile(&[true, false]);
        let enforced = raw.clone().requiring_accepted_licenses();

        let raw_json = serde_json::to_string(&raw).unwrap();
        let enforced_json = serde_json::to_string(&enforced).unwrap();

        assert_eq!(raw_json, enforced_json);
        assert!(!enforced_json.to_lowercase().contains("verification"));

        let parsed: Profile = serde_json::from_str(&enforced_json).unwrap();
        assert_eq!(
            parsed.license_verification(),
            LicenseVerification::IncludePending
        );
    }
}

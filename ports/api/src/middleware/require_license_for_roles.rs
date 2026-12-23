use myc_http_tools::{responses::GatewayError, Profile};

/// The router role gate: a route protected by roles needs a license the
/// instance policy admits, unless the caller is staff or manager (GLA-10)
///
/// With accepted invitations required, a profile whose only licenses are
/// pending is refused like one with no license at all.
pub(crate) fn require_license_for_roles(
    profile: &Profile,
) -> Result<(), GatewayError> {
    if profile.is_manager || profile.is_staff {
        return Ok(());
    }

    if !profile.has_effective_licenses() {
        return Err(GatewayError::Forbidden(
            "User does not have permission to perform this action".to_string(),
        ));
    }

    Ok(())
}

#[cfg(test)]
pub(crate) mod license_test_fixtures {
    use myc_core::domain::dtos::{
        guest_role::Permission,
        profile::{LicensedResource, LicensedResources},
    };
    use myc_http_tools::Profile;
    use uuid::Uuid;

    pub(crate) fn license(verified: bool) -> LicensedResource {
        LicensedResource {
            acc_id: Uuid::new_v4(),
            sys_acc: false,
            tenant_id: Uuid::new_v4(),
            acc_name: "account-01".to_string(),
            role: "service-01-reader".to_string(),
            role_id: Uuid::new_v4(),
            perm: Permission::Read,
            verified,
            permit_flags: None,
            deny_flags: None,
        }
    }

    /// A regular user holding one license per entry, `true` = accepted
    pub(crate) fn licensed_profile(verified: &[bool]) -> Profile {
        let mut profile = Profile::default();
        profile.licensed_resources = Some(LicensedResources::Records(
            verified.iter().map(|accepted| license(*accepted)).collect(),
        ));
        profile
    }
}

#[cfg(test)]
mod tests {
    use super::{license_test_fixtures::licensed_profile, *};

    #[test]
    fn pending_only_passes_while_pending_invitations_grant_access() {
        assert!(require_license_for_roles(&licensed_profile(&[false])).is_ok());
    }

    #[test]
    fn pending_only_is_refused_when_accepted_invitations_are_required() {
        let profile = licensed_profile(&[false]).requiring_accepted_licenses();

        assert!(matches!(
            require_license_for_roles(&profile),
            Err(GatewayError::Forbidden(_))
        ));
    }

    #[test]
    fn an_accepted_license_passes_when_required() {
        let profile =
            licensed_profile(&[false, true]).requiring_accepted_licenses();

        assert!(require_license_for_roles(&profile).is_ok());
    }

    #[test]
    fn no_license_is_refused_and_staff_or_manager_pass() {
        let mut profile = Profile::default();
        assert!(require_license_for_roles(&profile).is_err());

        profile.is_manager = true;
        assert!(require_license_for_roles(&profile).is_ok());

        profile.is_manager = false;
        profile.is_staff = true;
        assert!(require_license_for_roles(
            &profile.requiring_accepted_licenses()
        )
        .is_ok());
    }
}

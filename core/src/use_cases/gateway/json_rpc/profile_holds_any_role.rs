use crate::domain::dtos::{
    profile::{LicensedResource, Profile},
    security_group::PermissionedRole,
};

/// Whether the profile satisfies a `protectedByRoles` rule by itself.
///
/// Staff and managers pass. Others need an effective license with the same
/// role and at least the permission asked, as the database filter compares.
pub(super) fn profile_holds_any_role(
    profile: &Profile,
    roles: &[PermissionedRole],
) -> bool {
    if profile.is_staff || profile.is_manager {
        return true;
    }

    profile
        .effective_licensed_resources()
        .map(|resources| resources.to_licenses_vector())
        .unwrap_or_default()
        .iter()
        .any(|license| roles.iter().any(|role| grants(license, role)))
}

fn grants(license: &LicensedResource, role: &PermissionedRole) -> bool {
    let asked = role.permission.clone().unwrap_or_default();

    license.role == role.name && license.perm.to_i32() >= asked.to_i32()
}

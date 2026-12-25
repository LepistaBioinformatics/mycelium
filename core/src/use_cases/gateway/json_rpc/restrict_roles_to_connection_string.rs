use crate::domain::dtos::security_group::PermissionedRole;

/// The roles of `required` that a connection string limited to `scope` keeps.
///
/// Names compare without case and permissions must be equal. A connection
/// string without roles does not restrict.
pub fn restrict_roles_to_connection_string(
    required: &[PermissionedRole],
    scope: Option<&[PermissionedRole]>,
) -> Vec<PermissionedRole> {
    let Some(scope) = scope.filter(|scope| !scope.is_empty()) else {
        return required.to_vec();
    };

    required
        .iter()
        .filter(|role| scope.iter().any(|allowed| same_role(role, allowed)))
        .cloned()
        .collect()
}

fn same_role(role: &PermissionedRole, allowed: &PermissionedRole) -> bool {
    let permission = role.permission.clone().unwrap_or_default();
    let allowed_permission = allowed.permission.clone().unwrap_or_default();

    role.name.to_lowercase() == allowed.name.to_lowercase()
        && permission == allowed_permission
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::guest_role::Permission;

    fn role(name: &str, permission: Option<Permission>) -> PermissionedRole {
        PermissionedRole {
            name: name.into(),
            permission,
        }
    }

    #[test]
    fn keeps_the_required_roles_inside_the_scope() {
        let required =
            [role("reader", None), role("admin", Some(Permission::Write))];
        let scope = [role("Reader", Some(Permission::Read))];

        assert_eq!(
            restrict_roles_to_connection_string(&required, Some(&scope)),
            vec![role("reader", None)]
        );
        for unrestricted in [None, Some(&[][..])] {
            assert_eq!(
                restrict_roles_to_connection_string(&required, unrestricted),
                required.to_vec()
            );
        }
    }

    #[test]
    fn the_permission_must_be_equal() {
        let required = [role("admin", Some(Permission::Read))];
        let scope = [role("admin", Some(Permission::Write))];

        assert!(restrict_roles_to_connection_string(&required, Some(&scope))
            .is_empty());
    }
}

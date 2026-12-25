use crate::domain::dtos::security_group::PermissionedRole;

/// Which licenses the profile of a request has to be resolved with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileFilter {
    Everything,

    /// The union of the roles, sorted and without repeats, so equal batches
    /// share one profile cache entry.
    Roles(Vec<PermissionedRole>),
}

impl ProfileFilter {
    pub fn roles(roles: &[PermissionedRole]) -> Self {
        Self::Roles(sorted_union(Vec::new(), roles))
    }

    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Everything, _) | (_, Self::Everything) => Self::Everything,
            (Self::Roles(left), Self::Roles(right)) => {
                Self::Roles(sorted_union(left, &right))
            }
        }
    }
}

fn sorted_union(
    mut roles: Vec<PermissionedRole>,
    more: &[PermissionedRole],
) -> Vec<PermissionedRole> {
    roles.extend_from_slice(more);
    roles.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
    roles.dedup_by(|a, b| sort_key(a) == sort_key(b));
    roles
}

fn sort_key(role: &PermissionedRole) -> (&str, i32) {
    let permission = role.permission.clone().unwrap_or_default();

    (role.name.as_str(), permission.to_i32())
}

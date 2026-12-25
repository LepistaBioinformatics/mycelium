use super::profile_filter::ProfileFilter;
use crate::domain::dtos::security_group::SecurityGroup;

/// The strongest identity the calls of one request ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityNeed {
    Nothing,
    Login,
    Profile(ProfileFilter),
}

impl IdentityNeed {
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Profile(left), Self::Profile(right)) => {
                Self::Profile(left.and(right))
            }
            (Self::Profile(filter), _) | (_, Self::Profile(filter)) => {
                Self::Profile(filter)
            }
            (Self::Login, _) | (_, Self::Login) => Self::Login,
            (Self::Nothing, Self::Nothing) => Self::Nothing,
        }
    }

    /// The group the identity is resolved under, sent to the service.
    pub fn security_group(&self) -> SecurityGroup {
        match self {
            Self::Nothing => SecurityGroup::Public,
            Self::Login => SecurityGroup::Authenticated,
            Self::Profile(ProfileFilter::Everything) => {
                SecurityGroup::Protected
            }
            Self::Profile(ProfileFilter::Roles(roles)) => {
                SecurityGroup::ProtectedByRoles(roles.clone())
            }
        }
    }
}

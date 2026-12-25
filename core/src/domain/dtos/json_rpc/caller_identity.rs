use crate::domain::dtos::{profile::Profile, security_group::PermissionedRole};

/// Who the caller turned out to be, as far as the request needed to know.
#[derive(Debug, Clone, Copy)]
pub enum CallerIdentity<'a> {
    Anonymous,
    Email,
    TokenProfile(&'a Profile),
    ConnectionStringProfile {
        profile: &'a Profile,

        /// The roles the connection string is limited to, when it is.
        scope: Option<&'a [PermissionedRole]>,
    },
}

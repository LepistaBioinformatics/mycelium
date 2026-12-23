use super::user::User;

/// The principal user an email ownership proof resolved to
#[derive(Debug, Clone)]
pub struct EnsuredPrincipalUser {
    /// The active principal user
    pub user: User,

    /// Whether an existing user was just made an active principal, which
    /// changes its profile (`owner_is_active`)
    pub upgraded: bool,
}

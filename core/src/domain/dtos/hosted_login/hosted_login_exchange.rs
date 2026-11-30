use crate::domain::dtos::{login_tracking::LoginClientContext, user::User};

/// The user an authorization code was exchanged for, with the browser that
/// started the login (`None` for sessions created before login tracking).
#[derive(Debug, Clone)]
pub struct HostedLoginExchange {
    pub user: User,
    pub client_context: Option<LoginClientContext>,
}

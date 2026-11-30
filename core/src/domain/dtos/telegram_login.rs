use super::token::UserAccountScope;

use chrono::{DateTime, Local};
use uuid::Uuid;

/// A Telegram login: the connection string issued for the linked personal
/// account, and that account
#[derive(Debug, Clone)]
pub struct TelegramLogin {
    pub connection_string: UserAccountScope,
    pub expires_at: DateTime<Local>,
    pub account_id: Uuid,
}

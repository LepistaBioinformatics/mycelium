use std::net::IpAddr;
use uuid::Uuid;

/// Who is counted by a rate limit. Never persisted in clear text: the key
/// only carries the HMAC tag derived from this value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RateLimitSubject {
    /// Already masked (see `mask_client_ip`).
    ClientIp(IpAddr),
    /// Stored lowercase and trimmed.
    Email(String),
    Account(Uuid),
}

impl RateLimitSubject {
    pub fn email(raw: &str) -> Self {
        Self::Email(raw.trim().to_lowercase())
    }

    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::ClientIp(_) => "ip",
            Self::Email(_) => "email",
            Self::Account(_) => "acc",
        }
    }

    pub fn canonical_value(&self) -> String {
        match self {
            Self::ClientIp(ip) => ip.to_string(),
            Self::Email(email) => email.clone(),
            Self::Account(id) => id.to_string(),
        }
    }
}

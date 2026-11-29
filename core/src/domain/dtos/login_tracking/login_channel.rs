use serde::{Deserialize, Serialize};
use std::{
    fmt::{self, Display},
    str::FromStr,
};
use utoipa::ToSchema;

/// The gateway flow through which a login succeeded
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum LoginChannel {
    /// Hosted login consumed by the OAuth token exchange
    HostedLogin,

    /// Hosted login consumed by a federation link
    FederationLink,

    /// Telegram login (no browser cookie)
    Telegram,
}

impl LoginChannel {
    fn as_str(self) -> &'static str {
        match self {
            Self::HostedLogin => "hostedLogin",
            Self::FederationLink => "federationLink",
            Self::Telegram => "telegram",
        }
    }
}

impl Display for LoginChannel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for LoginChannel {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "hostedLogin" => Ok(Self::HostedLogin),
            "federationLink" => Ok(Self::FederationLink),
            "telegram" => Ok(Self::Telegram),
            _ => Err(format!("Invalid login channel: {value}")),
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_round_trips_through_from_str_and_serde() {
        let channels = [
            LoginChannel::HostedLogin,
            LoginChannel::FederationLink,
            LoginChannel::Telegram,
        ];

        for channel in channels {
            let text = channel.to_string();
            let json = serde_json::to_string(&channel).unwrap();

            assert_eq!(text.parse::<LoginChannel>().unwrap(), channel);
            assert_eq!(json, format!("\"{text}\""));
        }
    }

    #[test]
    fn unknown_channel_is_rejected() {
        assert!("password".parse::<LoginChannel>().is_err());
    }
}

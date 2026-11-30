use super::{BrowserFamily, LoginChannel, LoginEvent, LoginLocation, OsFamily};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use utoipa::ToSchema;

/// One login as shown to its own user
///
/// The device cookie digest, the raw `User-Agent` and the alert flag stay
/// server side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginActivityEntry {
    pub created_at: DateTime<Utc>,
    pub channel: LoginChannel,
    pub browser: BrowserFamily,
    pub os: OsFamily,

    #[schema(value_type = Option<String>)]
    pub ip: Option<IpAddr>,

    pub location: Option<LoginLocation>,

    /// The device was not known for the user at login time
    pub is_new_device: bool,
}

impl From<LoginEvent> for LoginActivityEntry {
    fn from(event: LoginEvent) -> Self {
        Self {
            created_at: event.created_at,
            channel: event.channel,
            browser: event.fingerprint.browser_family,
            os: event.fingerprint.os_family,
            ip: event.ip,
            location: event.location,
            is_new_device: event.is_new_device,
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::login_tracking::{
        DeviceFingerprint, DeviceIdDigest, UserAgentText,
    };
    use uuid::Uuid;

    #[test]
    fn keeps_the_device_digest_and_user_agent_out() {
        let event = LoginEvent {
            id: Uuid::from_u128(1),
            user_id: Uuid::from_u128(2),
            device_id_digest: Some(DeviceIdDigest::from_stored(
                "digest-01".into(),
            )),
            fingerprint: DeviceFingerprint {
                browser_family: BrowserFamily::Firefox,
                os_family: OsFamily::Linux,
            },
            ip: Some("203.0.113.9".parse().unwrap()),
            user_agent: Some(UserAgentText::new("Mozilla/5.0")),
            channel: LoginChannel::Telegram,
            location: None,
            is_new_device: true,
            alert_sent: true,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
        };

        let json =
            serde_json::to_value(LoginActivityEntry::from(event)).unwrap();
        let mut keys: Vec<&String> = json.as_object().unwrap().keys().collect();
        keys.sort();

        assert_eq!(json["browser"], "firefox");
        assert_eq!(json["os"], "linux");
        assert_eq!(json["ip"], "203.0.113.9");
        assert_eq!(json["isNewDevice"], true);
        assert_eq!(
            keys,
            [
                "browser",
                "channel",
                "createdAt",
                "ip",
                "isNewDevice",
                "location",
                "os"
            ]
        );
    }
}

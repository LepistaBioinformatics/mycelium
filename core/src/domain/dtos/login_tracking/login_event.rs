use super::{
    DeviceFingerprint, DeviceIdDigest, LoginChannel, LoginLocation,
    UserAgentText,
};
use crate::domain::dtos::email::Email;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use utoipa::ToSchema;
use uuid::Uuid;

/// One successful gateway-issued login
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginEvent {
    pub id: Uuid,
    pub user_id: Uuid,
    pub device_id_digest: Option<DeviceIdDigest>,
    pub fingerprint: DeviceFingerprint,

    #[schema(value_type = Option<String>)]
    pub ip: Option<IpAddr>,

    pub user_agent: Option<UserAgentText>,
    pub channel: LoginChannel,
    pub location: Option<LoginLocation>,

    /// The device was not known for the user at login time
    pub is_new_device: bool,

    /// A new-device email was queued for this login
    pub alert_sent: bool,

    pub created_at: DateTime<Utc>,

    /// The address used to sign in; the event's `user_id` is the account's
    /// second factor holder, so a secondary address is recorded here.
    /// `None` for events recorded before addresses were stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<Email>,
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::login_tracking::{BrowserFamily, OsFamily};

    #[test]
    fn serializes_camel_case_and_round_trips() {
        let event = LoginEvent {
            id: Uuid::from_u128(1),
            user_id: Uuid::from_u128(2),
            device_id_digest: None,
            fingerprint: DeviceFingerprint {
                browser_family: BrowserFamily::Firefox,
                os_family: OsFamily::Linux,
            },
            ip: Some("203.0.113.9".parse().unwrap()),
            user_agent: Some(UserAgentText::new("Mozilla/5.0")),
            channel: LoginChannel::HostedLogin,
            location: Some(LoginLocation {
                country_code: "BR".into(),
                city: None,
            }),
            is_new_device: true,
            alert_sent: false,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            email: Some(
                Email::from_string("user-02@example.com".to_string()).unwrap(),
            ),
        };

        let json = serde_json::to_value(&event).unwrap();

        assert_eq!(json["ip"], "203.0.113.9");
        assert_eq!(json["channel"], "hostedLogin");
        assert_eq!(json["fingerprint"]["browserFamily"], "firefox");
        assert_eq!(json["location"]["countryCode"], "BR");
        assert_eq!(json["isNewDevice"], true);
        assert_eq!(serde_json::from_value::<LoginEvent>(json).unwrap(), event);
    }
}

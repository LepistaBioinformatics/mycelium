use super::{DeviceIdDigest, UserAgentText};

use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Browser-side facts captured when the login form is submitted and read
/// back when the login is recorded
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginClientContext {
    /// Digest of the device cookie, when the browser presented a valid one
    #[serde(default)]
    pub device_id_digest: Option<DeviceIdDigest>,

    /// Client IP resolved through the trusted proxies
    #[serde(default)]
    pub ip: Option<IpAddr>,

    #[serde(default)]
    pub user_agent: Option<UserAgentText>,
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_camel_case_with_ip_as_string() {
        let context = LoginClientContext {
            device_id_digest: Some(DeviceIdDigest::from_stored("ab".into())),
            ip: Some("2001:db8::1".parse().unwrap()),
            user_agent: Some(UserAgentText::new("Mozilla/5.0")),
        };

        let json = serde_json::to_value(&context).unwrap();

        assert_eq!(
            json,
            serde_json::json!({
                "deviceIdDigest": "ab",
                "ip": "2001:db8::1",
                "userAgent": "Mozilla/5.0",
            })
        );
        assert_eq!(
            serde_json::from_value::<LoginClientContext>(json).unwrap(),
            context
        );
    }

    #[test]
    fn missing_fields_deserialize_as_empty() {
        let context: LoginClientContext = serde_json::from_str("{}").unwrap();

        assert_eq!(context, LoginClientContext::default());
    }
}

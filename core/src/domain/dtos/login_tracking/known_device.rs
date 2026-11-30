use super::{DeviceFingerprint, DeviceIdDigest, LoginChannel};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A device a user has logged in from
///
/// Identified by the device cookie digest when the channel has one
/// (hosted login), otherwise by fingerprint + channel (Telegram).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownDevice {
    pub id: Uuid,
    pub user_id: Uuid,
    pub device_id_digest: Option<DeviceIdDigest>,
    pub fingerprint: DeviceFingerprint,
    pub channel: LoginChannel,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,

    /// Country of the last login from this device, when GeoIP is enabled
    pub last_country_code: Option<String>,
}

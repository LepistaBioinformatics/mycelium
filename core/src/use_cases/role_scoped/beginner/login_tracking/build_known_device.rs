use crate::domain::dtos::login_tracking::{
    DeviceFingerprint, KnownDevice, LoginChannel, LoginClientContext,
    LoginLocation,
};

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// The device record to upsert for a login
///
/// A matched device keeps its id and first sighting, and its last country
/// when this login has no location (GeoIP off or private IP), so one
/// location-less login does not disable the next country check.
pub(super) fn build_known_device(
    user_id: Uuid,
    context: &LoginClientContext,
    fingerprint: DeviceFingerprint,
    channel: LoginChannel,
    location: Option<&LoginLocation>,
    matched_device: Option<&KnownDevice>,
    now: DateTime<Utc>,
) -> KnownDevice {
    KnownDevice {
        id: matched_device.map_or_else(Uuid::new_v4, |device| device.id),
        user_id,
        device_id_digest: context.device_id_digest.clone(),
        fingerprint,
        channel,
        first_seen_at: matched_device
            .map_or(now, |device| device.first_seen_at),
        last_seen_at: now,
        last_country_code: location
            .map(|location| location.country_code.clone())
            .or_else(|| {
                matched_device
                    .and_then(|device| device.last_country_code.clone())
            }),
    }
}

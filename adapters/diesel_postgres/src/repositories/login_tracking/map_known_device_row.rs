use crate::models::known_device::KnownDeviceRow;

use myc_core::domain::dtos::login_tracking::{DeviceIdDigest, KnownDevice};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};

pub(super) fn known_device_to_row(device: &KnownDevice) -> KnownDeviceRow {
    KnownDeviceRow {
        id: device.id,
        user_id: device.user_id,
        device_id_digest: device
            .device_id_digest
            .as_ref()
            .map(|digest| digest.as_str().to_owned()),
        fingerprint: device.fingerprint.to_string(),
        channel: device.channel.to_string(),
        first_seen_at: device.first_seen_at,
        last_seen_at: device.last_seen_at,
        last_country_code: device.last_country_code.to_owned(),
    }
}

pub(super) fn known_device_from_row(
    row: KnownDeviceRow,
) -> Result<KnownDevice, MappedErrors> {
    Ok(KnownDevice {
        id: row.id,
        user_id: row.user_id,
        device_id_digest: row.device_id_digest.map(DeviceIdDigest::from_stored),
        fingerprint: row.fingerprint.parse().map_err(fetching_err)?,
        channel: row.channel.parse().map_err(fetching_err)?,
        first_seen_at: row.first_seen_at,
        last_seen_at: row.last_seen_at,
        last_country_code: row.last_country_code,
    })
}

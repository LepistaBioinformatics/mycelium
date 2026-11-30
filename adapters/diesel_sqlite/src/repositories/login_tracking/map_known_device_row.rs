use super::login_timestamp_to_text::login_timestamp_to_text;
use crate::{
    models::known_device::KnownDeviceRow,
    types::{timestamp_from_text, uuid_from_text, uuid_to_text},
};

use myc_core::domain::dtos::login_tracking::{DeviceIdDigest, KnownDevice};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};

pub(super) fn known_device_to_row(device: &KnownDevice) -> KnownDeviceRow {
    KnownDeviceRow {
        id: uuid_to_text(&device.id),
        user_id: uuid_to_text(&device.user_id),
        device_id_digest: device
            .device_id_digest
            .as_ref()
            .map(|digest| digest.as_str().to_owned()),
        fingerprint: device.fingerprint.to_string(),
        channel: device.channel.to_string(),
        first_seen_at: login_timestamp_to_text(&device.first_seen_at),
        last_seen_at: login_timestamp_to_text(&device.last_seen_at),
        last_country_code: device.last_country_code.to_owned(),
    }
}

pub(super) fn known_device_from_row(
    row: KnownDeviceRow,
) -> Result<KnownDevice, MappedErrors> {
    Ok(KnownDevice {
        id: uuid_from_text(&row.id)?,
        user_id: uuid_from_text(&row.user_id)?,
        device_id_digest: row.device_id_digest.map(DeviceIdDigest::from_stored),
        fingerprint: row.fingerprint.parse().map_err(fetching_err)?,
        channel: row.channel.parse().map_err(fetching_err)?,
        first_seen_at: timestamp_from_text(&row.first_seen_at)?,
        last_seen_at: timestamp_from_text(&row.last_seen_at)?,
        last_country_code: row.last_country_code,
    })
}

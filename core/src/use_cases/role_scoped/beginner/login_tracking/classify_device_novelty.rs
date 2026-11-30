use crate::{
    domain::dtos::login_tracking::{
        DeviceFingerprint, DeviceNovelty, KnownDevice, LoginLocation,
    },
    models::LoginTrackingConfig,
};

/// Whether a login is from a known device, given the matched device
///
/// Known only when a device matched, its fingerprint is the login's one and,
/// when country change alerts are on, both countries are known and equal or
/// either is unknown.
pub(super) fn classify_device_novelty(
    matched_device: Option<&KnownDevice>,
    fingerprint: DeviceFingerprint,
    location: Option<&LoginLocation>,
    config: &LoginTrackingConfig,
) -> DeviceNovelty {
    let Some(device) = matched_device else {
        return DeviceNovelty::New;
    };

    if device.fingerprint != fingerprint {
        return DeviceNovelty::New;
    }

    if alerts_on_country_change(config) && country_changed(device, location) {
        return DeviceNovelty::New;
    }

    DeviceNovelty::Known
}

fn alerts_on_country_change(config: &LoginTrackingConfig) -> bool {
    config
        .geo_ip
        .as_ref()
        .is_some_and(|geo_ip| geo_ip.alert_on_country_change)
}

fn country_changed(
    device: &KnownDevice,
    location: Option<&LoginLocation>,
) -> bool {
    let (Some(last_country), Some(location)) =
        (&device.last_country_code, location)
    else {
        return false;
    };

    *last_country != location.country_code
}

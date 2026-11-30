use crate::{
    domain::{
        dtos::login_tracking::{
            DeviceFingerprint, DeviceNovelty, DeviceNoveltyDecision,
        },
        entities::LoginEventFetching,
    },
    models::LoginTrackingConfig,
};

use chrono::{DateTime, Duration, Utc};
use mycelium_base::utils::errors::MappedErrors;
use std::net::IpAddr;
use uuid::Uuid;

/// Whether a login deserves a new-device alert
///
/// Only a new device of a user who had devices before, with alerts on, and
/// no alert sent for the same fingerprint and IP within the dedup window.
/// Without an IP there is nothing to dedup on and the alert is sent.
pub(super) async fn should_send_new_device_alert(
    decision: &DeviceNoveltyDecision,
    config: &LoginTrackingConfig,
    user_id: Uuid,
    fingerprint: DeviceFingerprint,
    ip: Option<IpAddr>,
    now: DateTime<Utc>,
    login_event_fetching_repo: &dyn LoginEventFetching,
) -> Result<bool, MappedErrors> {
    if decision.novelty != DeviceNovelty::New
        || !decision.had_devices_before
        || !config.notify_new_device
    {
        return Ok(false);
    }

    let dedup_minutes = i64::from(config.new_device_alert_dedup_minutes);

    let (Some(ip), true) = (ip, dedup_minutes > 0) else {
        return Ok(true);
    };

    let since = now - Duration::minutes(dedup_minutes);

    Ok(!login_event_fetching_repo
        .exists_sent_alert_since(user_id, fingerprint, ip, since)
        .await?)
}

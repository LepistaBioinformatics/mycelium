use crate::domain::dtos::{
    email::Email,
    login_tracking::{
        DeviceFingerprint, DeviceNovelty, LoginChannel, LoginClientContext,
        LoginEvent, LoginLocation,
    },
};

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// The login event to record, before any alert was sent. `user_id` is the
/// second factor holder; `email` the address that signed in.
pub(super) fn build_login_event(
    user_id: Uuid,
    email: Email,
    context: LoginClientContext,
    fingerprint: DeviceFingerprint,
    channel: LoginChannel,
    location: Option<LoginLocation>,
    novelty: DeviceNovelty,
    now: DateTime<Utc>,
) -> LoginEvent {
    LoginEvent {
        id: Uuid::new_v4(),
        user_id,
        device_id_digest: context.device_id_digest,
        fingerprint,
        ip: context.ip,
        user_agent: context.user_agent,
        channel,
        location,
        is_new_device: novelty == DeviceNovelty::New,
        alert_sent: false,
        created_at: now,
        email: Some(email),
    }
}

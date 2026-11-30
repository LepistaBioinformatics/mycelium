use crate::{schema::known_device as known_device_model, types::uuid_to_text};

use diesel::{prelude::*, sqlite::Sqlite};
use myc_core::domain::dtos::login_tracking::{DeviceFingerprint, LoginChannel};
use uuid::Uuid;

/// The user's devices without a cookie digest seen with this fingerprint on
/// this channel, most recently seen first
///
/// Shared by `find_by_fingerprint` and the no-digest upsert so both match the
/// same row. Rows with a digest are excluded: a login that drops the device
/// cookie must not pass for the cookie-bearing device of the same browser
/// family. No unique key covers these rows, so callers take the first one.
pub(super) fn devices_without_cookie(
    user_id: Uuid,
    fingerprint: DeviceFingerprint,
    channel: LoginChannel,
) -> known_device_model::BoxedQuery<'static, Sqlite> {
    known_device_model::table
        .filter(known_device_model::user_id.eq(uuid_to_text(&user_id)))
        .filter(known_device_model::fingerprint.eq(fingerprint.to_string()))
        .filter(known_device_model::channel.eq(channel.to_string()))
        .filter(known_device_model::device_id_digest.is_null())
        .order(known_device_model::last_seen_at.desc())
        .into_boxed()
}

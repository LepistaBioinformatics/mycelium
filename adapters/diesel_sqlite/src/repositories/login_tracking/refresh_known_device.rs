use super::devices_without_cookie::devices_without_cookie;
use crate::{
    models::known_device::KnownDeviceRow,
    schema::known_device as known_device_model,
};

use diesel::{prelude::*, SqliteConnection};
use myc_core::domain::dtos::login_tracking::KnownDevice;

/// Insert the device, or refresh the user's existing row
///
/// The existing row is the one with the same cookie digest or, without a
/// digest, the one `find_by_fingerprint` returns. Diesel cannot emit the
/// partial unique index as a SQLite conflict target, so this is a select then
/// an update or insert; it must run inside `BEGIN IMMEDIATE`. The refresh
/// keeps `id`, `channel` and `first_seen_at`.
pub(super) fn refresh_known_device(
    conn: &mut SqliteConnection,
    device: &KnownDevice,
    row: &KnownDeviceRow,
) -> QueryResult<KnownDeviceRow> {
    let Some(id) = existing_device_id(conn, device, row)? else {
        return diesel::insert_into(known_device_model::table)
            .values(row)
            .returning(KnownDeviceRow::as_returning())
            .get_result(conn);
    };

    diesel::update(known_device_model::table.find(id))
        .set((
            known_device_model::fingerprint.eq(&row.fingerprint),
            known_device_model::last_seen_at.eq(&row.last_seen_at),
            known_device_model::last_country_code.eq(&row.last_country_code),
        ))
        .returning(KnownDeviceRow::as_returning())
        .get_result(conn)
}

fn existing_device_id(
    conn: &mut SqliteConnection,
    device: &KnownDevice,
    row: &KnownDeviceRow,
) -> QueryResult<Option<String>> {
    let Some(digest) = &row.device_id_digest else {
        return devices_without_cookie(
            device.user_id,
            device.fingerprint,
            device.channel,
        )
        .select(known_device_model::id)
        .first::<String>(conn)
        .optional();
    };

    known_device_model::table
        .filter(known_device_model::user_id.eq(&row.user_id))
        .filter(known_device_model::device_id_digest.eq(digest))
        .select(known_device_model::id)
        .first::<String>(conn)
        .optional()
}

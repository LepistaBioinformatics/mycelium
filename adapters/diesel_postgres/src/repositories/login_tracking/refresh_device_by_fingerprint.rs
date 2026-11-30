use super::devices_without_cookie::devices_without_cookie;
use crate::{
    models::known_device::KnownDeviceRow,
    schema::known_device as known_device_model,
};

use diesel::{prelude::*, PgConnection};
use myc_core::domain::dtos::login_tracking::KnownDevice;
use uuid::Uuid;

/// Insert the device, or refresh the user's cookie-less row with the same
/// fingerprint and channel
///
/// No unique key covers cookie-less rows, so this is a select then an update
/// or insert inside one transaction. The refresh keeps `id` and
/// `first_seen_at`.
pub(super) fn refresh_device_by_fingerprint(
    conn: &mut PgConnection,
    device: &KnownDevice,
    row: &KnownDeviceRow,
) -> QueryResult<KnownDeviceRow> {
    conn.transaction(|conn| {
        let existing = devices_without_cookie(
            device.user_id,
            device.fingerprint,
            device.channel,
        )
        .select(known_device_model::id)
        .first::<Uuid>(conn)
        .optional()?;

        let Some(id) = existing else {
            return diesel::insert_into(known_device_model::table)
                .values(row)
                .returning(KnownDeviceRow::as_returning())
                .get_result(conn);
        };

        refresh_existing_device(conn, id, row)
    })
}

fn refresh_existing_device(
    conn: &mut PgConnection,
    id: Uuid,
    row: &KnownDeviceRow,
) -> QueryResult<KnownDeviceRow> {
    diesel::update(known_device_model::table.find(id))
        .set((
            known_device_model::last_seen_at.eq(row.last_seen_at),
            known_device_model::last_country_code
                .eq(row.last_country_code.to_owned()),
        ))
        .returning(KnownDeviceRow::as_returning())
        .get_result(conn)
}

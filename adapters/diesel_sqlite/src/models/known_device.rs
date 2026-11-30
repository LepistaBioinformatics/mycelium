use diesel::prelude::*;

/// One `known_device` row. Timestamps use the fixed-width form of
/// `login_timestamp_to_text`, so they can be compared as text.
#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = crate::schema::known_device)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(crate) struct KnownDeviceRow {
    pub id: String,
    pub user_id: String,
    pub device_id_digest: Option<String>,
    pub fingerprint: String,
    pub channel: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub last_country_code: Option<String>,
}

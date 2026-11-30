use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = crate::schema::known_device)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub(crate) struct KnownDeviceRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub device_id_digest: Option<String>,
    pub fingerprint: String,
    pub channel: String,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    pub last_country_code: Option<String>,
}

use diesel::prelude::*;

/// One `login_event` row. `created_at` uses the fixed-width form of
/// `login_timestamp_to_text`, so it can be compared as text.
#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = crate::schema::login_event)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(crate) struct LoginEventRow {
    pub id: String,
    pub user_id: String,
    pub device_id_digest: Option<String>,
    pub fingerprint: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub channel: String,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub is_new_device: bool,
    pub alert_sent: bool,
    pub created_at: String,
    pub email: Option<String>,
}

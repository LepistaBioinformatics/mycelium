use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = crate::schema::login_event)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub(crate) struct LoginEventRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub device_id_digest: Option<String>,
    pub fingerprint: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub channel: String,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub is_new_device: bool,
    pub alert_sent: bool,
    pub created_at: DateTime<Utc>,
    pub email: Option<String>,
}

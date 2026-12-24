use myc_core::domain::dtos::login_tracking::{
    BrowserFamily, DeviceFingerprint, DeviceIdDigest, KnownDevice,
    LoginChannel, LoginEvent, OsFamily,
};

use chrono::{DateTime, Duration, Utc};
use diesel::{RunQueryDsl, SqliteConnection};
use std::net::IpAddr;
use uuid::Uuid;

pub(super) fn insert_user(conn: &mut SqliteConnection) -> Uuid {
    let id = Uuid::new_v4();

    diesel::sql_query(format!(
        "INSERT INTO \"user\" (id, username, email, first_name, last_name, \
         created) VALUES ('{id}', 'user-01', '{id}@example.com', 'First', \
         'Last', '2026-11-01T00:00:00Z')"
    ))
    .execute(conn)
    .unwrap();

    id
}

pub(super) fn delete_user(conn: &mut SqliteConnection, user_id: Uuid) {
    diesel::sql_query(format!("DELETE FROM \"user\" WHERE id = '{user_id}'"))
        .execute(conn)
        .unwrap();
}

pub(super) fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000, 0).unwrap()
        + Duration::minutes(minutes)
}

pub(super) fn chrome_windows() -> DeviceFingerprint {
    DeviceFingerprint {
        browser_family: BrowserFamily::Chrome,
        os_family: OsFamily::Windows,
    }
}

pub(super) fn firefox_linux() -> DeviceFingerprint {
    DeviceFingerprint {
        browser_family: BrowserFamily::Firefox,
        os_family: OsFamily::Linux,
    }
}

pub(super) fn device(
    user_id: Uuid,
    digest: Option<&str>,
    fingerprint: DeviceFingerprint,
    seen_at: DateTime<Utc>,
) -> KnownDevice {
    KnownDevice {
        id: Uuid::new_v4(),
        user_id,
        device_id_digest: digest
            .map(|value| DeviceIdDigest::from_stored(value.into())),
        fingerprint,
        channel: LoginChannel::HostedLogin,
        first_seen_at: seen_at,
        last_seen_at: seen_at,
        last_country_code: None,
    }
}

pub(super) fn event(
    user_id: Uuid,
    fingerprint: DeviceFingerprint,
    ip: &str,
    alert_sent: bool,
    created_at: DateTime<Utc>,
) -> LoginEvent {
    LoginEvent {
        id: Uuid::new_v4(),
        user_id,
        device_id_digest: None,
        fingerprint,
        ip: Some(ip.parse::<IpAddr>().unwrap()),
        user_agent: None,
        channel: LoginChannel::HostedLogin,
        location: None,
        is_new_device: true,
        alert_sent,
        created_at,
        email: None,
    }
}

use super::login_timestamp_to_text::login_timestamp_to_text;
use crate::{
    models::login_event::LoginEventRow,
    types::{timestamp_from_text, uuid_from_text, uuid_to_text},
};

use myc_core::domain::dtos::{
    email::Email,
    login_tracking::{
        DeviceIdDigest, LoginEvent, LoginLocation, UserAgentText,
    },
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};
use std::net::IpAddr;

pub(super) fn login_event_to_row(event: LoginEvent) -> LoginEventRow {
    let (country_code, city) = event
        .location
        .map(|location| (Some(location.country_code), location.city))
        .unwrap_or_default();

    LoginEventRow {
        id: uuid_to_text(&event.id),
        user_id: uuid_to_text(&event.user_id),
        device_id_digest: event
            .device_id_digest
            .map(|digest| digest.as_str().to_owned()),
        fingerprint: event.fingerprint.to_string(),
        ip: event.ip.map(|ip| ip.to_string()),
        user_agent: event.user_agent.map(String::from),
        channel: event.channel.to_string(),
        country_code,
        city,
        is_new_device: event.is_new_device,
        alert_sent: event.alert_sent,
        created_at: login_timestamp_to_text(&event.created_at),
        email: event.email.map(|email| email.email()),
    }
}

pub(super) fn login_event_from_row(
    row: LoginEventRow,
) -> Result<LoginEvent, MappedErrors> {
    Ok(LoginEvent {
        id: uuid_from_text(&row.id)?,
        user_id: uuid_from_text(&row.user_id)?,
        device_id_digest: row.device_id_digest.map(DeviceIdDigest::from_stored),
        fingerprint: row.fingerprint.parse().map_err(fetching_err)?,
        ip: parse_ip(row.ip)?,
        user_agent: row.user_agent.map(UserAgentText::from),
        channel: row.channel.parse().map_err(fetching_err)?,
        location: row.country_code.map(|country_code| LoginLocation {
            country_code,
            city: row.city,
        }),
        is_new_device: row.is_new_device,
        alert_sent: row.alert_sent,
        created_at: timestamp_from_text(&row.created_at)?,
        email: parse_email(row.email)?,
    })
}

fn parse_email(email: Option<String>) -> Result<Option<Email>, MappedErrors> {
    email.map(Email::from_string).transpose()
}

fn parse_ip(ip: Option<String>) -> Result<Option<IpAddr>, MappedErrors> {
    let Some(text) = ip else {
        return Ok(None);
    };

    text.parse()
        .map(Some)
        .map_err(|error| fetching_err(format!("Invalid login IP: {error}")))
}

use crate::domain::dtos::login_tracking::{DeviceFingerprint, LoginEvent};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
#[cfg(test)]
use mockall::automock;
use mycelium_base::{
    entities::FetchManyResponseKind, utils::errors::MappedErrors,
};
use shaku::Interface;
use std::net::IpAddr;
use uuid::Uuid;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait LoginEventFetching: Interface + Send + Sync {
    /// The user's login events, newest first
    async fn list_by_user(
        &self,
        user_id: Uuid,
        page_size: i32,
        skip: i32,
    ) -> Result<FetchManyResponseKind<LoginEvent>, MappedErrors>;

    /// Whether a new-device alert was sent to the user since `since` for a
    /// login with this fingerprint from this IP
    ///
    /// Only events with `alert_sent` count: a silent login never suppresses
    /// an alert.
    async fn exists_sent_alert_since(
        &self,
        user_id: Uuid,
        fingerprint: DeviceFingerprint,
        ip: IpAddr,
        since: DateTime<Utc>,
    ) -> Result<bool, MappedErrors>;
}

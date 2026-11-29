use crate::domain::dtos::login_tracking::LoginEvent;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
#[cfg(test)]
use mockall::automock;
use mycelium_base::utils::errors::MappedErrors;
use shaku::Interface;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait LoginEventRegistration: Interface + Send + Sync {
    async fn create(&self, event: LoginEvent) -> Result<(), MappedErrors>;

    /// Delete the events created before `cutoff`, returning how many
    async fn purge_older_than(
        &self,
        cutoff: DateTime<Utc>,
    ) -> Result<u64, MappedErrors>;
}

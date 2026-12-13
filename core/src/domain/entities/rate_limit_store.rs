use crate::domain::dtos::rate_limit::{
    consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
};

use async_trait::async_trait;
use mycelium_base::utils::errors::MappedErrors;
use shaku::Interface;

/// Port of the rate limit backend.
///
/// `consume` evaluates every lock in one atomic step: it writes all the
/// locks that pass only when no enforced lock refuses, and writes nothing
/// otherwise. Implementations use their own clock.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait RateLimitStore: Interface + Send + Sync {
    async fn consume(
        &self,
        request: &ConsumeRequest,
    ) -> Result<ConsumeOutcome, MappedErrors>;

    /// Stable name for metrics: "redis" | "postgres" | "memory".
    fn backend_name(&self) -> &'static str;
}

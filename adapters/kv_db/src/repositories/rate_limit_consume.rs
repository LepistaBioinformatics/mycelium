use super::decode_consume_reply::decode_consume_reply;

use async_trait::async_trait;
use myc_core::domain::{
    dtos::{
        native_error_codes::NativeErrorCodes,
        rate_limit::{
            consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
        },
    },
    entities::RateLimitStore,
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};
use redis::{aio::ConnectionManager, Script};

const GCRA_CONSUME_SCRIPT: &str = include_str!("../scripts/gcra_consume.lua");

/// Redis rate limit store: one round trip, one atomic script for all locks.
pub struct RedisRateLimitStore {
    connection: ConnectionManager,
    script: Script,
}

impl RedisRateLimitStore {
    pub fn new(connection: ConnectionManager) -> Self {
        Self {
            connection,
            script: Script::new(GCRA_CONSUME_SCRIPT),
        }
    }
}

#[async_trait]
impl RateLimitStore for RedisRateLimitStore {
    #[tracing::instrument(name = "redis_rate_limit_consume", skip_all)]
    async fn consume(
        &self,
        request: &ConsumeRequest,
    ) -> Result<ConsumeOutcome, MappedErrors> {
        if request.is_empty() {
            return Ok(ConsumeOutcome::new(vec![], true));
        }

        let mut invocation = self.script.prepare_invoke();
        for lock in request.locks() {
            invocation.key(lock.key.value());
        }
        invocation.arg(request.locks().len());
        for lock in request.locks() {
            invocation
                .arg(lock.gcra.interval_us)
                .arg(lock.gcra.cost_us)
                .arg(lock.gcra.tolerance_us)
                .arg(match lock.enforced {
                    true => "1",
                    false => "0",
                });
        }

        let mut connection = self.connection.clone();
        let reply: Vec<i64> = invocation
            .invoke_async(&mut connection)
            .await
            .map_err(|err| {
                tracing::error!("Error on redis rate limit consume: {err}");

                fetching_err("Error on redis rate limit consume")
                    .with_code(NativeErrorCodes::MYC00047)
            })?;

        decode_consume_reply(request, &reply)
    }

    fn backend_name(&self) -> &'static str {
        "redis"
    }
}

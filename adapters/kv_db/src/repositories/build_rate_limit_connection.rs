use mycelium_base::utils::errors::{creation_err, MappedErrors};
use redis::{
    aio::{ConnectionManager, ConnectionManagerConfig},
    Client,
};
use std::time::Duration;

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(1);

/// One multiplexed, self-reconnecting connection for the rate limit store.
///
/// Every command waits at most `response_timeout`, so a stuck Redis cannot
/// hold a request past the gateway's rate limit budget.
pub async fn build_rate_limit_connection(
    client: &Client,
    response_timeout: Duration,
) -> Result<ConnectionManager, MappedErrors> {
    let config = ConnectionManagerConfig::new()
        .set_response_timeout(response_timeout)
        .set_connection_timeout(CONNECTION_TIMEOUT);

    ConnectionManager::new_with_config(client.clone(), config)
        .await
        .map_err(|err| {
            tracing::error!("Error on building rate limit connection: {err}");

            creation_err("Error on building rate limit connection")
        })
}

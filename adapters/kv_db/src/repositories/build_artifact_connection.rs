use mycelium_base::utils::errors::{fetching_err, MappedErrors};
use redis::{
    aio::{ConnectionManager, ConnectionManagerConfig},
    Client,
};
use std::time::Duration;
use tokio::sync::OnceCell;

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(1);

/// A stuck Redis cannot hold a request for longer than this.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);

/// The artifact repository's multiplexed, self-reconnecting connection.
///
/// It is built on first use and then shared by every call of the repository
/// instance. A failed build is not cached, so the next call tries again.
pub(crate) async fn artifact_connection(
    connection: &OnceCell<ConnectionManager>,
    client: &Client,
) -> Result<ConnectionManager, MappedErrors> {
    connection
        .get_or_try_init(|| build_artifact_connection(client))
        .await
        .cloned()
}

async fn build_artifact_connection(
    client: &Client,
) -> Result<ConnectionManager, MappedErrors> {
    let config = ConnectionManagerConfig::new()
        .set_response_timeout(RESPONSE_TIMEOUT)
        .set_connection_timeout(CONNECTION_TIMEOUT);

    ConnectionManager::new_with_config(client.clone(), config)
        .await
        .map_err(|err| {
            tracing::error!(
                "Error on building redis artifact connection: {err}"
            );

            fetching_err("Error on building redis artifact connection")
        })
}

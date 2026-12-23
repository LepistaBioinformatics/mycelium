use crate::dispatchers::FederationDispatcher;

use tracing::info;

/// Await the federation dispatcher's shutdown, when one was fired
pub(crate) async fn stop_federation_dispatcher(
    dispatcher: Option<FederationDispatcher>,
) {
    let Some(dispatcher) = dispatcher else {
        return;
    };

    info!("Stopping federation dispatcher");
    dispatcher.shutdown().await;
}

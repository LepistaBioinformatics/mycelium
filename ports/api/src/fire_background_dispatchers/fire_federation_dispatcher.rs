use crate::{
    dispatchers::{
        forget_stored_assertions, spawn_federation_dispatcher, AssertionPurge,
        FailedRevocationPurge, FederationDispatcher, FederationRoundPorts,
        LinkConsentPurge, LinkRequestPurge, RequestNoncePurge, RevocationRound,
        TombstonePurge,
    },
    federation::{
        describe_this_instance, PreparedFederation, SignedPeerPoster,
        SignedPeerTombstoneSender,
    },
    models::active_backend_modules::SqlAppModule,
};

use myc_core::domain::entities::{AssertionStoreWrite, PeerClient};
use shaku::HasComponent;
use std::sync::Arc;
use tracing::info;

/// Drop the stored assertions, then fire the federation dispatcher
///
/// Both only when `[core.federation]` is present. The returned handle is
/// kept and awaited on shutdown.
///
pub(crate) async fn fire_federation_dispatcher(
    federation: Option<&PreparedFederation>,
    peer_client: Option<Arc<dyn PeerClient>>,
    sql_module: &Arc<SqlAppModule>,
) -> Option<FederationDispatcher> {
    // ? -----------------------------------------------------------------------
    // ? DROP STORED ASSERTIONS BEFORE SERVING
    //
    // This instance cannot know which tombstones it missed while it was down:
    // every federated grant is asked again before it is served (FED-24).
    //
    // ? -----------------------------------------------------------------------
    if federation.is_some() {
        forget_stored_assertions(
            sql_module.resolve_ref() as &dyn AssertionStoreWrite
        )
        .await;
    }

    // ? -----------------------------------------------------------------------
    // ? FIRE THE FEDERATION DISPATCHER
    //
    // Periodic peer health rounds (re-handshake, key refresh, circuit breaker,
    // nonce purge).
    //
    // ? -----------------------------------------------------------------------
    federation.zip(peer_client).map(|(prepared, peer_client)| {
        info!("Fire federation dispatcher");

        let sender = Arc::new(SignedPeerTombstoneSender {
            poster: SignedPeerPoster {
                prepared: prepared.clone(),
                peer_client: peer_client.clone(),
            },
        });

        spawn_federation_dispatcher(
            FederationRoundPorts {
                peer_read: sql_module.resolve(),
                peer_write: sql_module.resolve(),
                purges: vec![
                    Arc::new(RequestNoncePurge(sql_module.resolve())),
                    Arc::new(LinkRequestPurge(sql_module.resolve())),
                    Arc::new(LinkConsentPurge(sql_module.resolve())),
                    Arc::new(AssertionPurge(sql_module.resolve())),
                    Arc::new(TombstonePurge(sql_module.resolve())),
                    Arc::new(FailedRevocationPurge(sql_module.resolve())),
                ],
                settings: sql_module.resolve(),
                peer_client,
            },
            RevocationRound {
                outbox: sql_module.resolve(),
                peers: sql_module.resolve(),
                sender,
                settings: sql_module.resolve(),
            },
            describe_this_instance(prepared, false).assertion_kinds,
            prepared.config.max_failures_before_open,
        )
    })
}

use super::{describe_this_instance, PreparedFederation};

use chrono::{Local, Utc};
use myc_core::{
    domain::{
        dtos::federation::{FederationPeer, PeerKey},
        entities::{FederationPeerRead, FederationPeerWrite, PeerClient},
    },
    use_cases::federation::{handshake_peer, peer_keys_refresh_due},
};
use myc_http_tools::federation::{
    verify_assertion, AssertionClaims, ExpectedAssertion, PeerRequestRejection,
};
use mycelium_base::utils::errors::MappedErrors;
use serde::de::DeserializeOwned;
use std::{sync::Arc, time::Duration};

/// Least time between two key refreshes an assertion can trigger for a peer
const KEY_REFRESH_COOL_DOWN: Duration = Duration::from_secs(30);

/// What verifying a peer's assertion needs
pub(crate) struct AssertionVerifier {
    pub(crate) prepared: PreparedFederation,
    pub(crate) peer_client: Arc<dyn PeerClient>,
    pub(crate) peer_read: Arc<dyn FederationPeerRead>,
    pub(crate) peer_write: Arc<dyn FederationPeerWrite>,
}

impl AssertionVerifier {
    /// Verify an assertion of `kind` with the stored keys; an unknown `kid`
    /// refreshes them once, at most every `KEY_REFRESH_COOL_DOWN` (FED-14)
    ///
    /// `post_quantum_jws` is the answer's `assertionPq`: required, over the
    /// same claims, when the keys stored for the issuer include an
    /// ML-DSA-65 key, and not read otherwise.
    ///
    pub(crate) async fn verify<P: DeserializeOwned>(
        &self,
        peer: &FederationPeer,
        jws: &str,
        post_quantum_jws: Option<&str>,
        subject: &str,
        kind: &str,
    ) -> Result<Result<AssertionClaims<P>, PeerRequestRejection>, MappedErrors>
    {
        let expected = self.expected(peer, subject, kind);
        let keys = self.peer_read.list_keys(peer.id).await?;

        match verify_assertion(jws, post_quantum_jws, &keys, &expected) {
            Err(PeerRequestRejection::UnknownKid(_))
                if self.refresh_due(&keys, peer) =>
            {
                self.refresh(peer).await?;
                let keys = self.peer_read.list_keys(peer.id).await?;
                Ok(verify_assertion(jws, post_quantum_jws, &keys, &expected))
            }
            outcome => Ok(outcome),
        }
    }

    fn expected(
        &self,
        peer: &FederationPeer,
        subject: &str,
        kind: &str,
    ) -> ExpectedAssertion {
        ExpectedAssertion {
            issuer: peer.instance_id,
            audience: self.prepared.instance_id,
            subject: subject.to_string(),
            kind: kind.to_string(),
            now: Utc::now().timestamp().max(0) as u64,
            tolerance_secs: self.prepared.config.request_tolerance_secs,
        }
    }

    fn refresh_due(&self, keys: &[PeerKey], peer: &FederationPeer) -> bool {
        peer_keys_refresh_due(
            keys,
            peer.updated,
            Local::now(),
            KEY_REFRESH_COOL_DOWN,
        )
    }

    async fn refresh(&self, peer: &FederationPeer) -> Result<(), MappedErrors> {
        handshake_peer(
            peer,
            &describe_this_instance(&self.prepared, false).assertion_kinds,
            self.prepared.config.max_failures_before_open,
            Box::new(&*self.peer_client),
            Box::new(&*self.peer_write),
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        federation::issue_assertion,
        rest::federation::peer_request_test_doubles::{
            dual_federation_world, federation_world, FederationWorld,
        },
    };
    use myc_core::domain::dtos::federation::{PeerStatus, ResolutionAnswer};
    use serde_json::{json, Value};

    const SUBJECT: &str = "subject-ref-01";
    const KIND: &str = "profile.v1";

    /// What the declared peer answers this instance: the issuer's side of
    /// the same world
    fn answer(world: &FederationWorld) -> (String, Option<String>) {
        let issuer = PreparedFederation {
            instance_id: world.peers.peer.instance_id,
            signing: world.peer_signing.clone(),
            config: world.local.config.clone(),
        };
        let asking = FederationPeer {
            instance_id: world.local.instance_id,
            ..world.peers.peer.clone()
        };
        let answer = issue_assertion(
            &issuer,
            &asking,
            SUBJECT.to_string(),
            KIND,
            json!({"answered": true}),
        )
        .unwrap();
        let ResolutionAnswer::Assertion { jws, assertion_pq } = answer else {
            panic!("an assertion was issued");
        };

        (jws, assertion_pq)
    }

    async fn verify(
        world: &FederationWorld,
        jws: &str,
        post_quantum_jws: Option<&str>,
    ) -> Result<AssertionClaims<Value>, PeerRequestRejection> {
        let verifier = AssertionVerifier {
            prepared: world.local.clone(),
            peer_client: world.remote.clone(),
            peer_read: world.peers.clone(),
            peer_write: world.peers.clone(),
        };

        verifier
            .verify(&world.peers.peer, jws, post_quantum_jws, SUBJECT, KIND)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn the_old_shape_verifies_for_an_issuer_with_ed25519_keys_only() {
        let world = federation_world(PeerStatus::Active);
        let (jws, assertion_pq) = answer(&world);

        assert_eq!(assertion_pq, None);
        assert!(verify(&world, &jws, None).await.is_ok());
    }

    #[tokio::test]
    async fn a_dual_issuer_answers_two_signatures_and_both_are_required() {
        let world = dual_federation_world(PeerStatus::Active);
        let (jws, assertion_pq) = answer(&world);

        let verified = verify(&world, &jws, assertion_pq.as_deref()).await;

        assert_eq!(verified.unwrap().payload, json!({"answered": true}));
        assert_eq!(
            verify(&world, &jws, None).await,
            Err(PeerRequestRejection::MissingPostQuantumSignature)
        );
        assert_eq!(
            verify(&world, &jws, Some(&jws)).await,
            Err(PeerRequestRejection::InvalidPostQuantumSignature)
        );
    }

    #[tokio::test]
    async fn the_second_signature_of_another_assertion_is_refused() {
        let world = dual_federation_world(PeerStatus::Active);
        let (jws, _) = answer(&world);
        let (_, other) = answer(&world);

        assert_eq!(
            verify(&world, &jws, other.as_deref()).await,
            Err(PeerRequestRejection::PostQuantumClaimsMismatch)
        );
    }

    /// A consumer that has not stored the issuer's ML-DSA-65 key yet keeps
    /// verifying as before, and does not read `assertionPq`
    #[tokio::test]
    async fn a_dual_answer_verifies_for_a_consumer_holding_ed25519_keys_only() {
        let world = dual_federation_world(PeerStatus::Active);
        world
            .peers
            .keys
            .lock()
            .unwrap()
            .retain(|key| key.alg == "EdDSA");
        let (jws, assertion_pq) = answer(&world);

        assert!(assertion_pq.is_some());
        assert!(verify(&world, &jws, assertion_pq.as_deref()).await.is_ok());
        assert!(verify(&world, &jws, Some("garbage")).await.is_ok());
    }
}

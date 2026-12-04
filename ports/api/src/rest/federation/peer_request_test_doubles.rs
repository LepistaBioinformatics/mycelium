//! In-process doubles of the federation ports, so the peer-authenticated
//! endpoints are tested over HTTP without a database or a real peer.

use crate::federation::{
    describe_this_instance, federation_signing_for_tests, FederationSigning,
    PreparedFederation,
};

use actix_web::web;
use async_trait::async_trait;
use chrono::{DateTime, Local, Utc};
use myc_core::{
    domain::{
        dtos::{
            federation::{
                FederationPeer, FederationPolicy, FederationPublicJwk,
                InstanceSelfDescription, NewFederationPeer, NewPeerKey,
                PeerKey, PeerRequestSignatures, PeerStatus,
            },
            instance_settings::{InstanceSetting, FEDERATION_ROLE_CATALOG_KEY},
            profile_signature::PostQuantumSignatureMode,
            written_by::WrittenBy,
        },
        entities::{
            FederationPeerRead, FederationPeerWrite, InstanceSettingsFetching,
            PeerClient, RequestNonceRegistration,
        },
    },
    models::FederationConfig,
};
use myc_http_tools::federation::{sign_peer_request, PeerRequest};
use mycelium_base::{
    entities::{
        CreateResponseKind, DeletionResponseKind, FetchManyResponseKind,
        FetchResponseKind, UpdatingResponseKind,
    },
    utils::errors::{execution_err, MappedErrors},
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
use uuid::Uuid;

/// One declared peer, its stored key, and what was done to it
pub(crate) struct PeerBook {
    pub(crate) peer: FederationPeer,
    pub(crate) keys: Mutex<Vec<PeerKey>>,
    pub(crate) key_reads: AtomicUsize,
    pub(crate) statuses: Mutex<Vec<PeerStatus>>,
}

impl PeerBook {
    pub(crate) fn key_reads(&self) -> usize {
        self.key_reads.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl FederationPeerRead for PeerBook {
    async fn get(
        &self,
        _: Uuid,
    ) -> Result<FetchResponseKind<FederationPeer, Uuid>, MappedErrors> {
        unreachable!()
    }

    async fn get_by_instance_id(
        &self,
        instance_id: Uuid,
    ) -> Result<FetchResponseKind<FederationPeer, Uuid>, MappedErrors> {
        match self.peer.instance_id == instance_id {
            true => Ok(FetchResponseKind::Found(self.peer.clone())),
            false => Ok(FetchResponseKind::NotFound(Some(instance_id))),
        }
    }

    async fn list(
        &self,
    ) -> Result<FetchManyResponseKind<FederationPeer>, MappedErrors> {
        unreachable!()
    }

    async fn list_keys(&self, _: Uuid) -> Result<Vec<PeerKey>, MappedErrors> {
        self.key_reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.keys.lock().unwrap().clone())
    }
}

#[async_trait]
impl FederationPeerWrite for PeerBook {
    async fn declare(
        &self,
        _: NewFederationPeer,
        _: Option<WrittenBy>,
    ) -> Result<CreateResponseKind<FederationPeer>, MappedErrors> {
        unreachable!()
    }

    async fn update_status(
        &self,
        _: Uuid,
        status: PeerStatus,
    ) -> Result<UpdatingResponseKind<FederationPeer>, MappedErrors> {
        self.statuses.lock().unwrap().push(status);
        Ok(UpdatingResponseKind::Updated(FederationPeer {
            status,
            ..self.peer.clone()
        }))
    }

    async fn settle_status(
        &self,

        peer_id: Uuid,

        status: PeerStatus,
    ) -> Result<UpdatingResponseKind<FederationPeer>, MappedErrors> {
        self.update_status(peer_id, status).await
    }

    async fn record_keys(
        &self,
        peer_id: Uuid,
        keys: Vec<NewPeerKey>,
    ) -> Result<(), MappedErrors> {
        *self.keys.lock().unwrap() = keys
            .into_iter()
            .map(|key| PeerKey {
                peer_id,
                kid: key.kid,
                alg: key.alg,
                public_key: key.public_key,
                fetched_at: Local::now(),
                expires_at: None,
            })
            .collect();
        Ok(())
    }

    async fn set_negotiated_kinds(
        &self,
        _: Uuid,
        _: Vec<String>,
    ) -> Result<(), MappedErrors> {
        Ok(())
    }

    async fn record_success(&self, _: Uuid) -> Result<(), MappedErrors> {
        Ok(())
    }

    async fn record_failure(&self, _: Uuid) -> Result<u32, MappedErrors> {
        Ok(1)
    }

    async fn remove(
        &self,
        _: Uuid,
    ) -> Result<DeletionResponseKind<Uuid>, MappedErrors> {
        unreachable!()
    }
}

#[derive(Default)]
pub(crate) struct SeenNonces(Mutex<HashSet<String>>);

impl SeenNonces {
    /// How many distinct `jti`s were claimed
    pub(crate) fn claimed(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

#[async_trait]
impl RequestNonceRegistration for SeenNonces {
    async fn claim(
        &self,
        jti: String,
        _: Uuid,
        _: DateTime<Local>,
    ) -> Result<bool, MappedErrors> {
        Ok(self.0.lock().unwrap().insert(jti))
    }

    async fn purge_expired(&self) -> Result<u64, MappedErrors> {
        Ok(0)
    }
}

/// The federation instance settings: the runtime switch and, when set,
/// the role catalog mode
pub(crate) struct Settings {
    pub(crate) enabled: bool,
    pub(crate) role_catalog: Option<&'static str>,
}

#[async_trait]
impl InstanceSettingsFetching for Settings {
    async fn get(
        &self,
        key: String,
    ) -> Result<FetchResponseKind<InstanceSetting, ()>, MappedErrors> {
        let value = match key.as_str() {
            FEDERATION_ROLE_CATALOG_KEY => match self.role_catalog {
                Some(mode) => serde_json::json!(mode),
                None => return Ok(FetchResponseKind::NotFound(None)),
            },
            _ => serde_json::json!(self.enabled),
        };

        Ok(FetchResponseKind::Found(InstanceSetting {
            key,
            value,
            created_by: None,
            updated_by: None,
            created: Local::now(),
            updated: None,
        }))
    }
}

/// A peer that answers with `description`, or is unreachable when `None`
pub(crate) struct RemotePeer {
    pub(crate) description: Option<InstanceSelfDescription>,
    pub(crate) calls: AtomicUsize,
}

impl RemotePeer {
    pub(crate) fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl PeerClient for RemotePeer {
    async fn fetch_self_description(
        &self,
        _: &str,
    ) -> Result<InstanceSelfDescription, MappedErrors> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.description
            .clone()
            .ok_or_else(|| execution_err("peer unreachable"))
    }

    async fn post_signed(
        &self,
        _: &str,
        _: &str,
        _: Vec<u8>,
        _: &PeerRequestSignatures,
    ) -> Result<Vec<u8>, MappedErrors> {
        unreachable!()
    }
}

/// This instance, one declared peer, and the doubles both sides talk through
pub(crate) struct FederationWorld {
    pub(crate) local: PreparedFederation,
    pub(crate) peer_signing: FederationSigning,
    pub(crate) peers: Arc<PeerBook>,
    pub(crate) nonces: Arc<SeenNonces>,
    pub(crate) remote: Arc<RemotePeer>,
    pub(crate) enabled: bool,
    pub(crate) role_catalog: Option<&'static str>,
}

/// Two instances signing with Ed25519 alone (`postQuantumSignatures = "off"`)
pub(crate) fn federation_world(status: PeerStatus) -> FederationWorld {
    world_signing_in(PostQuantumSignatureMode::Off, status)
}

/// Two instances signing in `dual` mode: this one stores the peer's Ed25519
/// and ML-DSA-65 keys
pub(crate) fn dual_federation_world(status: PeerStatus) -> FederationWorld {
    world_signing_in(PostQuantumSignatureMode::Dual, status)
}

fn world_signing_in(
    mode: PostQuantumSignatureMode,
    status: PeerStatus,
) -> FederationWorld {
    let peer = declared_peer(status);
    let peer_side = PreparedFederation {
        instance_id: peer.instance_id,
        ..prepared(federation_signing_for_tests(b"peer-test-secret", mode))
    };
    let published = describe_this_instance(&peer_side, false).keys;
    let remote = RemotePeer {
        description: Some(remote_description(
            peer.instance_id,
            published.clone(),
        )),
        calls: AtomicUsize::new(0),
    };

    FederationWorld {
        local: prepared(federation_signing_for_tests(
            b"local-test-secret",
            mode,
        )),
        peer_signing: peer_side.signing,
        peers: Arc::new(PeerBook {
            keys: Mutex::new(stored_keys(peer.id, &published)),
            peer,
            key_reads: AtomicUsize::new(0),
            statuses: Mutex::new(vec![]),
        }),
        nonces: Arc::new(SeenNonces::default()),
        remote: Arc::new(remote),
        enabled: true,
        role_catalog: None,
    }
}

/// What a handshake would store of the peer's published keys
fn stored_keys(
    peer_id: Uuid,
    published: &[FederationPublicJwk],
) -> Vec<PeerKey> {
    published
        .iter()
        .filter_map(|key| Some((key, key.usable_key()?)))
        .map(|(key, (algorithm, public_key))| PeerKey {
            peer_id,
            kid: key.kid.clone(),
            alg: algorithm.jose_name().to_string(),
            public_key: public_key.to_string(),
            fetched_at: Local::now(),
            expires_at: None,
        })
        .collect()
}

fn prepared(signing: FederationSigning) -> PreparedFederation {
    PreparedFederation {
        config: serde_json::from_value::<FederationConfig>(
            serde_json::json!({"baseUrl": "https://myc-01.example.com"}),
        )
        .unwrap(),
        instance_id: Uuid::new_v4(),
        signing,
    }
}

fn declared_peer(status: PeerStatus) -> FederationPeer {
    FederationPeer {
        id: Uuid::new_v4(),
        instance_id: Uuid::new_v4(),
        base_url: "https://myc-02.example.com".to_string(),
        display_name: None,
        status,
        consume_kinds: vec![],
        serve_kinds: vec![],
        negotiated_kinds: vec![],
        policy: FederationPolicy::default(),
        last_contact_at: None,
        failure_count: 0,
        created: Local::now(),
        created_by: None,
        updated: None,
        updated_by: None,
    }
}

fn remote_description(
    instance_id: Uuid,
    keys: Vec<FederationPublicJwk>,
) -> InstanceSelfDescription {
    InstanceSelfDescription {
        instance_id,
        display_name: None,
        base_url: "https://myc-02.example.com".to_string(),
        version: "9.0.1".to_string(),
        assertion_kinds: vec![],
        keys,
        role_catalog_url: None,
    }
}

impl FederationWorld {
    /// A POST signed by the declared peer's key, claiming `issuer`
    pub(crate) fn sign(
        &self,
        issuer: Uuid,
        path: &str,
        jti: &str,
        body: &[u8],
    ) -> String {
        self.sign_request(issuer, "POST", path, jti, body)
    }

    /// A request signed by the declared peer's key, claiming `issuer`
    pub(crate) fn sign_request(
        &self,
        issuer: Uuid,
        method: &str,
        path: &str,
        jti: &str,
        body: &[u8],
    ) -> String {
        sign_peer_request(
            &*self.peer_signing.primary,
            &PeerRequest {
                iss: issuer,
                aud: self.local.instance_id,
                method,
                path,
                body,
                jti,
                issued_at: Utc::now().timestamp() as u64,
                lifetime_secs: 60,
            },
        )
        .unwrap()
    }

    /// A POST signed by every key the declared peer signs with
    pub(crate) fn sign_with_every_key(
        &self,
        path: &str,
        jti: &str,
        body: &[u8],
    ) -> PeerRequestSignatures {
        self.peer_signing
            .sign_peer_request(&PeerRequest {
                iss: self.peers.peer.instance_id,
                aud: self.local.instance_id,
                method: "POST",
                path,
                body,
                jti,
                issued_at: Utc::now().timestamp() as u64,
                lifetime_secs: 60,
            })
            .unwrap()
    }

    /// Register every federation port of this world on an actix app
    pub(crate) fn configure(&self, config: &mut web::ServiceConfig) {
        let read: Arc<dyn FederationPeerRead> = self.peers.clone();
        let write: Arc<dyn FederationPeerWrite> = self.peers.clone();
        let nonces: Arc<dyn RequestNonceRegistration> = self.nonces.clone();
        let settings: Arc<dyn InstanceSettingsFetching> = Arc::new(Settings {
            enabled: self.enabled,
            role_catalog: self.role_catalog,
        });
        let remote: Arc<dyn PeerClient> = self.remote.clone();

        config
            .app_data(web::Data::new(Some(self.local.clone())))
            .app_data(web::Data::from(read))
            .app_data(web::Data::from(write))
            .app_data(web::Data::from(nonces))
            .app_data(web::Data::from(settings))
            .app_data(web::Data::from(remote));
    }
}

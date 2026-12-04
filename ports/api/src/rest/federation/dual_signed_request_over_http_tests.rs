//! A dual-signed peer request through a real HTTP server
//!
//! The ML-DSA-65 JWS of `x-mycelium-peer-signature-pq` is about 4.6 KB in a
//! single header line. The in-process test harness skips HTTP parsing, so
//! these tests run a real server: a change of server limits that would lock
//! dual-signed peers out is caught here.

use super::{
    peer_request_test_doubles::{dual_federation_world, FederationWorld},
    SignedPeerRequest,
};

use actix_web::{web, App, HttpResponse, HttpServer};
use myc_core::domain::dtos::federation::{PeerRequestSignatures, PeerStatus};
use myc_http_tools::settings::{
    PEER_REQUEST_SIGNATURE_KEY, PEER_REQUEST_SIGNATURE_PQ_KEY,
};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
};

const PATH: &str = "/federation/echo";
const BODY: &str = r#"{"subject":"opaque-ref"}"#;

async fn echo(request: SignedPeerRequest) -> HttpResponse {
    HttpResponse::Ok().body(request.peer.instance_id.to_string())
}

fn raw_request(signatures: &PeerRequestSignatures) -> String {
    let second = signatures
        .post_quantum
        .as_ref()
        .map(|jws| format!("{PEER_REQUEST_SIGNATURE_PQ_KEY}: {jws}\r\n"))
        .unwrap_or_default();

    format!(
        "POST {PATH} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\
         {PEER_REQUEST_SIGNATURE_KEY}: {}\r\n{second}\r\n{BODY}",
        BODY.len(),
        signatures.classical,
    )
}

/// The raw HTTP response of a real server to `signatures`
async fn respond_to(
    world: Arc<FederationWorld>,
    signatures: PeerRequestSignatures,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = HttpServer::new(move || {
        let world = world.clone();

        App::new()
            .configure(move |config| world.configure(config))
            .route(PATH, web::post().to(echo))
    })
    .workers(1)
    .listen(listener)
    .unwrap()
    .run();
    let handle = server.handle();
    tokio::spawn(server);

    let response = tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        let _ = stream.write_all(raw_request(&signatures).as_bytes());
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        response
    })
    .await
    .unwrap();

    handle.stop(false).await;
    response
}

#[tokio::test]
async fn a_dual_signed_request_passes_the_http_server_and_is_served() {
    let world = Arc::new(dual_federation_world(PeerStatus::Active));
    let signatures =
        world.sign_with_every_key(PATH, "jti-over-http", BODY.as_bytes());
    let issuer = world.peers.peer.instance_id.to_string();

    assert!(signatures.post_quantum.as_ref().unwrap().len() > 4412);
    let response = respond_to(world, signatures).await;

    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with(&issuer), "{response}");
}

#[tokio::test]
async fn the_same_request_without_its_second_header_is_unauthorized() {
    let world = Arc::new(dual_federation_world(PeerStatus::Active));
    let signatures = PeerRequestSignatures {
        post_quantum: None,
        ..world.sign_with_every_key(PATH, "jti-over-http", BODY.as_bytes())
    };

    let response = respond_to(world, signatures).await;

    assert!(response.starts_with("HTTP/1.1 401"), "{response}");
}

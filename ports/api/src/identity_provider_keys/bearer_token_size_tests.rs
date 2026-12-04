//! How large a bearer token the HTTP server accepts
//!
//! A post-quantum token is several times larger than a classical one: an
//! ML-DSA-87 signature alone is 4627 bytes, 6170 characters in Base64URL.
//! These tests run a real server (the in-process test harness skips HTTP
//! parsing) so a change of server limits that would lock such tokens out is
//! caught here.

use actix_web::{web, App, HttpRequest, HttpResponse, HttpServer};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
};

/// Characters of an ML-DSA-87 token: header and claims (generous 2 KiB)
/// plus the Base64URL signature
const ML_DSA_87_TOKEN_CHARS: usize = 2048 + 6170;

async fn echo_authorization_len(req: HttpRequest) -> HttpResponse {
    let len = req
        .headers()
        .get("authorization")
        .map(|value| value.len())
        .unwrap_or(0);

    HttpResponse::Ok().body(len.to_string())
}

/// The raw HTTP response to a GET carrying a bearer token of `chars`
async fn respond_to_token_of(chars: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = HttpServer::new(|| {
        App::new().default_service(web::to(echo_authorization_len))
    })
    .workers(1)
    .listen(listener)
    .unwrap()
    .run();
    let handle = server.handle();
    tokio::spawn(server);

    let response = tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        let request = format!(
            "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
             Authorization: Bearer {}\r\n\r\n",
            "a".repeat(chars)
        );
        let _ = stream.write_all(request.as_bytes());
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
async fn accepts_a_token_the_size_of_the_largest_ml_dsa_signature() {
    let response = respond_to_token_of(ML_DSA_87_TOKEN_CHARS).await;

    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response
        .ends_with(&("Bearer ".len() + ML_DSA_87_TOKEN_CHARS).to_string()));
}

/// Measured 2026-12-04 with actix-web 4.20: headers pass up to about
/// 128 KiB; beyond that the server answers 431 by itself
#[tokio::test]
async fn answers_431_to_a_token_beyond_the_server_limit() {
    let response = respond_to_token_of(300_000).await;

    assert!(
        response.starts_with("HTTP/1.1 431"),
        "{}",
        response.lines().next().unwrap_or("<no response>")
    );
}

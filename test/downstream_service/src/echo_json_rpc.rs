//! `POST /rpc`: what a service behind a `jsonRpc` route receives.

use actix_web::{post, web, HttpRequest, HttpResponse, Responder};

/// Answer with the same bytes, and with each `x-mycelium-*` header that
/// arrived as `x-echo-*`.
#[post("/rpc")]
pub(crate) async fn echo_json_rpc_call(
    req: HttpRequest,
    body: web::Bytes,
) -> impl Responder {
    let mut response = HttpResponse::Ok();
    response.content_type("application/json");

    for (name, value) in req.headers() {
        if let Some(suffix) = name.as_str().strip_prefix("x-mycelium-") {
            response.append_header((format!("x-echo-{suffix}"), value.clone()));
        }
    }

    response.body(body)
}

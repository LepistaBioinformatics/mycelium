//! HTTP-level tests of `jsonRpc` routes, through the real router: what is
//! read, who is let in, what the client gets back and what the service sees.

use super::{
    http_test_support::{api_config, fingerprint, memory_gate, PEER},
    json_rpc_test_support::{
        rpc_app, rpc_route, rpc_service, start_recording_downstream, EMAIL,
    },
};
use crate::middleware::{
    interactive_credential_test_fixtures::internal_bearer,
    license_test_fixtures::license,
};

use actix_web::{
    http::{header, Method, StatusCode},
    test::TestRequest,
};
use myc_core::domain::dtos::{
    guest_role::Permission, profile::LicensedResources,
    rate_limit::rate_limit_mode::RateLimitMode, security_group::SecurityGroup,
};
use myc_http_tools::{
    settings::{
        DEFAULT_EMAIL_KEY, DEFAULT_PROFILE_KEY, MYCELIUM_SECURITY_GROUP,
    },
    Profile,
};
use serde_json::{json, Value};

const ADMIN: &str = "service-01-admin";
const READER: &str = "service-01-reader";

fn policy() -> Value {
    json!({
        "maxBodyBytes": 2 * 1024 * 1024,
        "methods": [
            { "method": "ping" },
            { "method": "whoami", "group": "authenticated" },
            { "method": "notes.*", "group": "protected" },
            {
                "method": "admin.*",
                "group": { "protectedByRoles": [{ "name": ADMIN }] }
            },
            {
                "method": "reader.*",
                "group": { "protectedByRoles": [{ "name": READER }] }
            },
        ]
    })
}

fn profile_with(roles: &[&str]) -> Profile {
    let mut profile = Profile::default();
    let licenses = roles
        .iter()
        .map(|role| {
            let mut license = license(true);
            license.role = role.to_string();
            license.perm = Permission::Write;
            license
        })
        .collect();
    profile.licensed_resources = Some(LicensedResources::Records(licenses));
    profile
}

fn call(id: u32, method: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}"}}"#)
}

fn notification(method: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","method":"{method}"}}"#)
}

fn batch(calls: &[String]) -> String {
    format!("[{}]", calls.join(","))
}

fn post(body: impl Into<Vec<u8>>) -> TestRequest {
    TestRequest::post()
        .uri("/svc/rpc")
        .peer_addr(PEER.parse().unwrap())
        .insert_header((header::CONTENT_TYPE, "application/json"))
        .set_payload(body.into())
}

fn signed_in(request: TestRequest) -> TestRequest {
    let bearer = format!("Bearer {}", internal_bearer(EMAIL));
    request.insert_header((header::AUTHORIZATION, bearer))
}

/// The `error.code` of each answer, `0` for a body without one.
fn codes(body: &[u8]) -> Vec<i64> {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    let answers = match value {
        Value::Array(answers) => answers,
        single => vec![single],
    };

    answers
        .iter()
        .map(|answer| answer["error"]["code"].as_i64().unwrap_or(0))
        .collect()
}

/// A gateway over one recording service, for a caller with `$profile`.
macro_rules! gateway {
    ($profile:expr) => {{
        let (port, downstream) = start_recording_downstream().await;
        let route = rpc_route(SecurityGroup::Public, policy());
        let services = rpc_service(port, vec![route]);
        let app = rpc_app!(
            api_config(services.clone()),
            services,
            $profile,
            memory_gate(RateLimitMode::Enforce)
        );
        (app, downstream)
    }};
}

macro_rules! answer {
    ($app:expr, $request:expr) => {
        fingerprint(&$app, $request.to_request()).await
    };
}

// ? ---------------------------------------------------------------------------
// ? Reading the body
// ? ---------------------------------------------------------------------------

#[actix_web::test]
async fn the_service_receives_the_bytes_the_client_sent() {
    let (app, downstream) = gateway!(None);
    let body = "{ \"method\" : \"ping\",\n\t\"params\":{\"a\":1,\"a\":2},\
                \"id\":\"\\u0041\",\"jsonrpc\":\"2.0\"  }";

    let (status, _, _) = answer!(app, post(body));

    assert_eq!(status, StatusCode::OK);
    assert_eq!(downstream.requests()[0].body, body.as_bytes());
}

#[actix_web::test]
async fn a_body_above_the_inline_parse_limit_is_decided_alike() {
    let (app, downstream) = gateway!(None);
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":["{}"]}}"#,
        "x".repeat(1024 * 1024)
    );

    let (status, _, _) = answer!(app, post(body.clone()));

    assert_eq!(status, StatusCode::OK);
    assert_eq!(downstream.requests()[0].body.len(), body.len());
}

#[actix_web::test]
async fn only_post_is_accepted() {
    let (app, downstream) = gateway!(None);
    let request = TestRequest::with_uri("/svc/rpc")
        .method(Method::GET)
        .peer_addr(PEER.parse().unwrap());

    let (status, _, _) = answer!(app, request);

    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(downstream.requests().is_empty());
}

#[actix_web::test]
async fn unreadable_content_is_refused() {
    let (app, downstream) = gateway!(None);
    let refused: [&[(&str, &str)]; 4] = [
        &[("content-type", "text/plain")],
        &[("content-type", "application/json; charset=latin1")],
        &[("content-encoding", "gzip")],
        &[("content-encoding", "br")],
    ];

    for headers in refused {
        let mut request = post(call(1, "ping"));
        for header in headers {
            request = request.insert_header(*header);
        }
        let (status, body, _) = answer!(app, request);

        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{headers:?}");
        assert_eq!(codes(&body), [-32600]);
    }
    assert!(downstream.requests().is_empty());
}

#[actix_web::test]
async fn a_missing_or_doubled_content_type_is_refused() {
    let (app, _) = gateway!(None);
    let bare = TestRequest::post()
        .uri("/svc/rpc")
        .peer_addr(PEER.parse().unwrap())
        .set_payload(call(1, "ping"));
    let doubled = post(call(1, "ping"))
        .append_header((header::CONTENT_TYPE, "application/json"));

    for request in [bare, doubled] {
        let (status, _, _) = answer!(app, request);

        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
}

#[actix_web::test]
async fn equivalent_content_labels_pass() {
    let (app, _) = gateway!(None);
    let labels = [
        "Application/JSON; charset=\"UTF-8\"",
        "application/json-rpc",
    ];

    for label in labels {
        let request = post(call(1, "ping"))
            .insert_header((header::CONTENT_TYPE, label))
            .insert_header((header::CONTENT_ENCODING, "identity"));
        let (status, _, _) = answer!(app, request);

        assert_eq!(status, StatusCode::OK, "{label}");
    }
}

#[actix_web::test]
async fn invalid_json_and_invalid_requests_are_told_apart() {
    let (app, downstream) = gateway!(None);

    let (status, body, _) = answer!(app, post("{nope"));
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(codes(&body), [-32700]);

    let (status, body, _) = answer!(app, post(r#"{"method":"ping"}"#));
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(codes(&body), [-32600]);
    assert!(downstream.requests().is_empty());
}

#[actix_web::test]
async fn a_declared_length_above_the_limit_is_refused() {
    let (app, _) = gateway!(None);
    let request = post(call(1, "ping"))
        .insert_header((header::CONTENT_LENGTH, "3000000"));

    let (status, body, _) = answer!(app, request);

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(codes(&body), [-32600]);
}

// ? ---------------------------------------------------------------------------
// ? Who is let in
// ? ---------------------------------------------------------------------------

#[actix_web::test]
async fn each_method_has_its_own_level() {
    let profile = profile_with(&[READER]);
    let (app, _) = gateway!(Some(&profile));
    let cases = [
        ("ping", false, StatusCode::OK),
        ("whoami", false, StatusCode::UNAUTHORIZED),
        ("whoami", true, StatusCode::OK),
        ("notes.list", true, StatusCode::OK),
        ("reader.list", true, StatusCode::OK),
        ("admin.drop", true, StatusCode::FORBIDDEN),
        ("unknown", true, StatusCode::NOT_FOUND),
    ];

    for (method, authenticated, expected) in cases {
        let request = post(call(1, method));
        let request = match authenticated {
            true => signed_in(request),
            false => request,
        };
        let (status, _, _) = answer!(app, request);

        assert_eq!(status, expected, "{method} {authenticated}");
    }
}

/// An anonymous or badly signed caller cannot tell a protected method from
/// one that does not exist.
#[actix_web::test]
async fn refusals_do_not_reveal_which_methods_exist() {
    let (app, _) = gateway!(None);
    let credentials: [Option<(&str, &str)>; 3] = [
        None,
        Some(("authorization", "Bearer not-a-token")),
        Some(("x-mycelium-connection-string", "bm90LWEtc3RyaW5n")),
    ];

    for credential in credentials {
        let ask = |body: String| match credential {
            Some(header) => post(body).insert_header(header),
            None => post(body),
        };
        let alone = |method| ask(call(1, method));
        let within = |method| ask(batch(&[call(2, "ping"), call(1, method)]));

        assert_eq!(
            answer!(app, alone("admin.drop")),
            answer!(app, alone("unknown")),
            "{credential:?}"
        );
        assert_eq!(
            answer!(app, within("admin.drop")),
            answer!(app, within("unknown")),
            "{credential:?}"
        );
    }
}

#[actix_web::test]
async fn a_user_without_an_account_is_refused() {
    let (app, downstream) = gateway!(None);

    let (status, body, _) =
        answer!(app, signed_in(post(call(1, "notes.list"))));

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(codes(&body), [-32003]);
    assert!(downstream.requests().is_empty());
}

#[actix_web::test]
async fn one_denied_call_refuses_the_whole_batch() {
    let profile = profile_with(&[READER]);
    let (app, downstream) = gateway!(Some(&profile));
    let body = batch(&[
        call(1, "reader.list"),
        call(2, "admin.drop"),
        call(3, "ping"),
    ]);

    let (status, answer, _) = answer!(app, signed_in(post(body)));

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(codes(&answer), [-32005, -32003, -32005]);
    assert!(downstream.requests().is_empty());
}

#[actix_web::test]
async fn a_batch_passes_only_when_each_role_is_held() {
    let body = batch(&[call(1, "admin.drop"), call(2, "reader.list")]);
    let both = profile_with(&[ADMIN, READER]);
    let (app, _) = gateway!(Some(&both));
    let (status, _, _) = answer!(app, signed_in(post(body.clone())));
    assert_eq!(status, StatusCode::OK);

    let reader = profile_with(&[READER]);
    let (app, _) = gateway!(Some(&reader));
    let (status, _, _) = answer!(app, signed_in(post(body)));
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[actix_web::test]
async fn refused_notifications_get_no_answer() {
    let reader = profile_with(&[READER]);
    let (app, _) = gateway!(Some(&reader));

    let body = batch(&[notification("admin.drop")]);
    let (status, answer, _) = answer!(app, signed_in(post(body)));
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(answer.is_empty());

    let body = batch(&[notification("admin.drop"), call(7, "ping")]);
    let (_, answer, _) = answer!(app, signed_in(post(body)));
    assert_eq!(codes(&answer), [-32005]);

    let body = r#"{"jsonrpc":"2.0","id":null,"method":"admin.drop"}"#;
    let (_, answer, _) = answer!(app, post(body));
    assert_eq!(codes(&answer), [-32001]);
}

/// The `id` the client chose comes back as it was sent.
#[actix_web::test]
async fn any_text_in_an_id_is_answered_intact() {
    let (app, _) = gateway!(None);

    for id in ["a\"b", "a\\b", "a/b", "\u{1f600}", "a\nb", "</script>"] {
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": "admin.a" });

        let (_, answer, _) = answer!(app, post(body.to_string()));

        let answer: Value = serde_json::from_slice(&answer).unwrap();
        assert_eq!(answer["id"], id);
        assert_eq!(answer["error"]["code"], -32001);
    }
}

// ? ---------------------------------------------------------------------------
// ? What the service sees
// ? ---------------------------------------------------------------------------

#[actix_web::test]
async fn identity_headers_follow_the_strongest_need() {
    let profile = profile_with(&[READER]);
    let (app, downstream) = gateway!(Some(&profile));
    let cases = [
        (call(1, "ping"), false, false),
        (call(1, "whoami"), true, false),
        (call(1, "notes.list"), false, true),
        (batch(&[call(1, "ping"), call(2, "whoami")]), true, false),
        (batch(&[call(1, "whoami"), call(2, "notes.a")]), false, true),
    ];

    for (index, (body, email, with_profile)) in cases.into_iter().enumerate() {
        let request = signed_in(post(body))
            .insert_header((DEFAULT_PROFILE_KEY, "forged"))
            .insert_header(("x-mycelium-anything", "forged"));
        let (status, _, _) = answer!(app, request);

        let received = downstream.requests()[index].headers.clone();
        assert_eq!(status, StatusCode::OK, "case {index}");
        assert_eq!(received.contains_key(DEFAULT_EMAIL_KEY), email);
        assert_eq!(received.contains_key(DEFAULT_PROFILE_KEY), with_profile);
        assert!(!received.contains_key("x-mycelium-anything"));
        assert!(received
            .get(DEFAULT_PROFILE_KEY)
            .is_none_or(|value| value != "forged"));
    }
}

#[actix_web::test]
async fn an_unreachable_service_answers_in_json_rpc() {
    let route = rpc_route(SecurityGroup::Public, policy());
    // Port 9 (discard) has no listener in the test environment.
    let services = rpc_service(9, vec![route]);
    let app = rpc_app!(
        api_config(services.clone()),
        services,
        None,
        memory_gate(RateLimitMode::Enforce)
    );

    let (status, body, _) = answer!(app, post(call(1, "ping")));

    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(codes(&body), [-32603]);
}

// ? ---------------------------------------------------------------------------
// ? Edges of the body, probing and the other refusals
// ? ---------------------------------------------------------------------------

#[actix_web::test]
async fn a_route_without_the_block_forwards_anything() {
    let (port, downstream) = start_recording_downstream().await;
    let mut route = rpc_route(SecurityGroup::Public, policy());
    route.json_rpc = None;
    let services = rpc_service(port, vec![route]);
    let app = rpc_app!(
        api_config(services.clone()),
        services,
        None,
        memory_gate(RateLimitMode::Enforce)
    );

    let (status, _, _) = answer!(app, post("{nope"));

    assert_eq!(status, StatusCode::OK);
    assert_eq!(downstream.requests()[0].body, "{nope".as_bytes());
}

#[actix_web::test]
async fn a_body_at_the_limit_passes_and_one_byte_more_does_not() {
    let (app, downstream) = gateway!(None);
    let body = |length: usize| {
        let base = call(1, "ping");
        format!("{base}{}", " ".repeat(length - base.len()))
    };
    let limit = 2 * 1024 * 1024;

    for length in [limit - 1, limit] {
        let (status, _, _) = answer!(app, post(body(length)));
        assert_eq!(status, StatusCode::OK, "{length}");
    }
    let (status, _, _) = answer!(app, post(body(limit + 1)));
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(downstream.requests().len(), 2);
}

#[actix_web::test]
async fn the_status_is_that_of_the_first_refused_call() {
    let reader = profile_with(&[READER]);
    let (app, _) = gateway!(Some(&reader));
    let body = batch(&[notification("unknown"), call(2, "admin.drop")]);

    let (status, answer, _) = answer!(app, signed_in(post(body)));

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(codes(&answer), [-32003]);
}

fn expired_bearer() -> String {
    let now = chrono::Utc::now().timestamp();
    let claims = json!({
        "sub": uuid::Uuid::new_v4(), "email": EMAIL, "aud": "example.com",
        "iss": myc_http_tools::settings::MYCELIUM_PROVIDER_KEY,
        "iat": now - 1200, "exp": now - 600,
    });
    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS512),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(
            b"0123456789abcdef0123456789abcdef",
        ),
    )
    .unwrap();

    format!("Bearer {token}")
}

/// Alone or in a batch, whatever the position, a protected method and an
/// unknown one get the same bytes.
macro_rules! assert_indistinguishable {
    ($app:expr, $ask:expr, $status:expr) => {
        let bodies: [fn(&str) -> String; 3] = [
            |method| call(1, method),
            |method| batch(&[call(2, "ping"), call(1, method)]),
            |method| batch(&[call(1, method), call(2, "ping")]),
        ];
        for body in bodies {
            let known = answer!($app, $ask(body("admin.drop")));
            let unknown = answer!($app, $ask(body("unknown")));

            assert_eq!(known.0, $status);
            assert_eq!(known, unknown);
        }
    };
}

#[actix_web::test]
async fn an_expired_token_learns_nothing_about_the_methods() {
    let (app, _) = gateway!(None);
    let bearer = expired_bearer();
    let ask = |body: String| {
        post(body).insert_header((header::AUTHORIZATION, bearer.clone()))
    };

    assert_indistinguishable!(app, ask, StatusCode::UNAUTHORIZED);
}

#[actix_web::test]
async fn waiting_for_the_first_staff_reveals_nothing_either() {
    let (port, _) = start_recording_downstream().await;
    let route = rpc_route(SecurityGroup::Public, policy());
    let services = rpc_service(port, vec![route]);
    let mut life_cycle =
        crate::middleware::connection_string_test_fixtures::life_cycle();
    life_cycle.staff_bootstrap_secret =
        Some(serde_json::from_value(json!("placeholder")).unwrap());
    let app = rpc_app!(
        api_config(services.clone()),
        services,
        None,
        memory_gate(RateLimitMode::Enforce),
        life_cycle
    );
    let ask = |body: String| signed_in(post(body));

    assert_indistinguishable!(app, ask, StatusCode::FORBIDDEN);
}

#[actix_web::test]
async fn the_security_group_header_names_what_was_required() {
    let profile = profile_with(&[ADMIN, READER]);
    let (app, downstream) = gateway!(Some(&profile));
    let cases = [
        (call(1, "ping"), json!("public")),
        (call(1, "whoami"), json!("authenticated")),
        (call(1, "notes.a"), json!("protected")),
        (
            batch(&[call(1, "reader.a"), call(2, "admin.a")]),
            json!({ "protectedByRoles": [ADMIN, READER] }),
        ),
    ];

    for (index, (body, expected)) in cases.into_iter().enumerate() {
        let (status, _, _) = answer!(app, signed_in(post(body)));
        assert_eq!(status, StatusCode::OK, "case {index}");

        let sent = downstream.requests()[index].headers.clone();
        let group: Value = serde_json::from_slice(
            sent.get(MYCELIUM_SECURITY_GROUP).unwrap().as_bytes(),
        )
        .unwrap();
        match expected.get("protectedByRoles") {
            None => assert_eq!(group, expected),
            Some(roles) => {
                let names: Vec<_> = group["protectedByRoles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|role| role["name"].clone())
                    .collect();
                assert_eq!(&Value::Array(names), roles);
            }
        }
    }
}

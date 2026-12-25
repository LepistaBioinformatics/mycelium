//! How `jsonRpc` routes behave with the rest of the gateway: retries, MCP
//! tool calls and the public catalog.

use super::{
    http_test_support::{api_config, mem_module, memory_gate, PEER},
    json_rpc_test_support::{
        profile_cache, rpc_app, rpc_route, rpc_service,
        start_recording_downstream,
    },
};
use crate::{
    dtos::{ServiceWrapper, ToolOperation},
    mcp::handlers::{handle_call_tool, list_tools::build_mcp_tool_name},
    openapi_processor::ServiceOpenApiSchema,
    rest::service::tools_endpoints,
    rpc::types::JsonRpcRequest,
};

use actix_web::{
    http::{header, StatusCode},
    test::{self, TestRequest},
    web, App, HttpServer,
};
use myc_core::domain::dtos::{
    health_check_info::HealthStatus, http::HttpMethod,
    rate_limit::rate_limit_mode::RateLimitMode, security_group::SecurityGroup,
};
use serde_json::{json, Value};
use std::collections::HashMap;

fn policy() -> Value {
    json!({ "methods": [
        { "method": "tools/*" },
        { "method": "secret.method", "group": "authenticated" },
    ]})
}

#[actix_web::test]
async fn a_retry_sends_the_same_bytes_again() {
    let (port, downstream) = start_recording_downstream().await;
    let mut route = rpc_route(SecurityGroup::Public, policy());
    route.retry = serde_json::from_value(json!({
        "maxAttempts": 2, "baseDelayMs": 1, "maxDelayMs": 1,
        "retryOnStatus": [503], "retryNonIdempotent": true,
    }))
    .unwrap();
    let services = rpc_service(port, vec![route]);
    let app = rpc_app!(
        api_config(services.clone()),
        services,
        None,
        memory_gate(RateLimitMode::Enforce)
    );
    downstream.fail_next(1);
    let body = r#"{ "jsonrpc":"2.0", "id":1, "method":"tools/list" }"#;

    let request = TestRequest::post()
        .uri("/svc/rpc")
        .peer_addr(PEER.parse().unwrap())
        .insert_header((header::CONTENT_TYPE, "application/json"))
        .set_payload(body);
    let response = test::call_service(&app, request.to_request()).await;

    assert_eq!(response.status(), StatusCode::OK);
    let received = downstream.requests();
    assert_eq!(received.len(), 2);
    assert!(received.iter().all(|sent| sent.body == body.as_bytes()));
}

/// The gateway on a real port, as the MCP loopback reaches it.
async fn start_gateway(downstream_port: u16) -> u16 {
    let route = rpc_route(SecurityGroup::Public, policy());
    let services = rpc_service(downstream_port, vec![route]);
    let config = web::Data::new(api_config(services.clone()));
    let modules = web::Data::new(mem_module(services));
    let cache = web::Data::new(profile_cache(None).await);
    let gate = web::Data::new(memory_gate(RateLimitMode::Enforce));
    let server = HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(awc::Client::default()))
            .app_data(config.clone())
            .app_data(modules.clone())
            .app_data(cache.clone())
            .app_data(gate.clone())
            .app_data(web::Data::new(
                myc_http_tools::models::ProfileSigningState::Disabled,
            ))
            .app_data(web::Data::new(super::http_test_support::auth_config()))
            .app_data(web::Data::new(
                crate::rate_limit::McpLoopbackProof::generate(),
            ))
            .default_service(web::to(super::route_request))
    })
    .workers(1)
    .bind(("127.0.0.1", 0))
    .unwrap();
    let port = server.addrs()[0].port();
    actix_web::rt::spawn(server.run());

    port
}

/// The text a `tools/call` gets back for this JSON-RPC body.
async fn call_tool(gateway_port: u16, body: Value) -> String {
    let operation = ToolOperation {
        path: "/svc/rpc".to_string(),
        method: HttpMethod::Post,
        operation: serde_json::from_value(
            json!({ "operationId": "rpc", "responses": {} }),
        )
        .unwrap(),
        operation_value: None,
        security_group: SecurityGroup::Public,
        service: ServiceWrapper {
            name: "svc".to_string(),
            health_status: HealthStatus::Unknown,
            capabilities: None,
            description: None,
        },
    };
    let registry =
        ServiceOpenApiSchema::new(vec![operation], HashMap::new()).unwrap();
    let name = build_mcp_tool_name(
        "POST",
        Some(&"rpc".to_string()),
        "svc",
        "/svc/rpc",
    );
    let request = JsonRpcRequest {
        jsonrpc: Some("2.0".to_string()),
        method: "tools/call".to_string(),
        params: Some(json!({ "name": name, "arguments": { "__body": body } })),
        id: Some(json!(1)),
    };
    let mut config = api_config(vec![]);
    config.service_ip = "127.0.0.1".to_string();
    config.service_port = gateway_port;

    let response = handle_call_tool(
        &TestRequest::default().to_http_request(),
        &request,
        &web::Data::new(registry),
        &web::Data::new(awc::Client::default()),
        &web::Data::new(config),
    )
    .await;

    serde_json::to_value(response).unwrap()["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string()
}

#[actix_web::test]
async fn an_mcp_tool_call_is_decided_by_the_method_rules() {
    let (port, downstream) = start_recording_downstream().await;
    let gateway = start_gateway(port).await;
    let body = |method| json!({ "jsonrpc": "2.0", "id": 9, "method": method });

    let allowed = call_tool(gateway, body("tools/list")).await;
    assert!(!allowed.starts_with("HTTP "), "{allowed}");
    assert_eq!(downstream.requests().len(), 1);

    let refused = call_tool(gateway, body("secret.method")).await;
    assert!(refused.starts_with("HTTP 401"), "{refused}");
    assert!(refused.contains("-32001"), "{refused}");
    assert_eq!(downstream.requests().len(), 1);
}

#[actix_web::test]
async fn the_public_catalog_does_not_show_the_method_rules() {
    let route = rpc_route(SecurityGroup::Public, policy());
    let mut services = rpc_service(1, vec![route]);
    services[0].discoverable = Some(true);
    services[0].description = Some("A service".to_string());
    services[0].openapi_path = Some("openapi.json".to_string());
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(mem_module(services)))
            .service(
                web::scope("/tools").configure(tools_endpoints::configure),
            ),
    )
    .await;

    let response =
        test::call_service(&app, TestRequest::get().uri("/tools").to_request())
            .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body =
        String::from_utf8(test::read_body(response).await.to_vec()).unwrap();

    assert!(body.contains("\"svc\""), "{body}");
    for hidden in ["jsonRpc", "secret.method", "tools/*"] {
        assert!(!body.contains(hidden), "{body}");
    }
}

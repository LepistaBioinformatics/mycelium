#[cfg(feature = "rate-limit")]
use crate::rate_limit::{resolve_rate_limit_client_ip, McpLoopbackProof};
use crate::{
    mcp::{
        dtos::{CallToolParams, CallToolResult, ToolContent},
        handlers::list_tools::build_mcp_tool_name,
    },
    models::api_config::ApiConfig,
    openapi_processor::ServiceOpenApiSchema,
    rpc::types::{
        self, error_response, success_response, JsonRpcRequest, JsonRpcResponse,
    },
};

use actix_web::{web, HttpRequest};
use awc::Client;
#[cfg(feature = "rate-limit")]
use myc_http_tools::settings::{
    MCP_LOOPBACK_CLIENT_IP_KEY, MCP_LOOPBACK_PROOF_KEY,
};
use serde_json::Value;
use std::time::Duration;
use url::form_urlencoded;

pub(crate) async fn handle_call_tool(
    http_req: &HttpRequest,
    rpc_req: &JsonRpcRequest,
    registry: &web::Data<ServiceOpenApiSchema>,
    client: &web::Data<Client>,
    config: &web::Data<ApiConfig>,
) -> JsonRpcResponse {
    // ── Parse params ─────────────────────────────────────────────────────────
    let call: CallToolParams = match rpc_req
        .params
        .as_ref()
        .and_then(|p| serde_json::from_value(p.clone()).ok())
    {
        Some(c) => c,
        None => {
            return error_response(
                rpc_req.id.clone(),
                types::JsonRpcError {
                    code: types::codes::INVALID_PARAMS,
                    message: "Missing or invalid params for tools/call"
                        .to_string(),
                    data: None,
                },
            );
        }
    };

    // ── Find ToolOperation by deterministic name ─────────────────────────────
    let tool_op = registry.operations.iter().find(|op| {
        build_mcp_tool_name(
            &op.method.to_string(),
            op.operation.operation_id.as_ref(),
            &op.service.name,
            &op.path,
        ) == call.name
    });

    let tool_op = match tool_op {
        Some(op) => op,
        None => {
            return error_response(
                rpc_req.id.clone(),
                types::JsonRpcError {
                    code: types::codes::INVALID_PARAMS,
                    message: format!("Tool not found: {}", call.name),
                    data: None,
                },
            );
        }
    };

    // ── Extract structured arguments ─────────────────────────────────────────
    let args = call
        .arguments
        .unwrap_or(Value::Object(serde_json::Map::new()));

    let path_params = args
        .get("__path_params")
        .cloned()
        .unwrap_or(Value::Object(serde_json::Map::new()));
    let query_params = args.get("__query_params").cloned();
    let body = args.get("__body").cloned();

    // ── Substitute path parameters ───────────────────────────────────────────
    let mut path = tool_op.path.clone();
    if let Some(obj) = path_params.as_object() {
        for (key, value) in obj {
            let placeholder = format!("{{{key}}}");
            let val_str = match value {
                Value::String(s) => s.clone(),
                other => other.to_string().trim_matches('"').to_string(),
            };
            path = path.replace(&placeholder, &val_str);
        }
    }

    // ── Build loopback URL ───────────────────────────────────────────────────
    let ip = &config.service_ip;
    let port = config.service_port;
    let path = if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    };
    let mut url = format!("http://{ip}:{port}{path}");

    tracing::info!(mcp.loopback_url = %url, "MCP loopback URL");

    if let Some(qp) = &query_params {
        if let Some(obj) = qp.as_object() {
            let qs: String = form_urlencoded::Serializer::new(String::new())
                .extend_pairs(obj.iter().map(|(k, v)| {
                    let val = match v {
                        Value::String(s) => s.clone(),
                        other => {
                            other.to_string().trim_matches('"').to_string()
                        }
                    };
                    (k.as_str(), val)
                }))
                .finish();

            if !qs.is_empty() {
                url = format!("{url}?{qs}");
            }
        }
    }

    // ── Build downstream request ─────────────────────────────────────────────
    let method_str = tool_op.method.to_string().to_uppercase();
    let mut downstream = match method_str.as_str() {
        "GET" => client.get(&url),
        "POST" => client.post(&url),
        "PUT" => client.put(&url),
        "DELETE" => client.delete(&url),
        "PATCH" => client.patch(&url),
        "HEAD" => client.head(&url),
        "OPTIONS" => client.options(&url),
        _ => client.get(&url),
    };

    downstream =
        downstream.timeout(Duration::from_secs(config.gateway_timeout));

    // Forward Authorization header from the original MCP request
    if let Some(auth) = http_req.headers().get("Authorization") {
        if let Ok(auth_str) = auth.to_str() {
            tracing::debug!(
                mcp.auth_header_present = true,
                "Forwarding Authorization header"
            );
            downstream = downstream.insert_header(("Authorization", auth_str));
        }
    }

    // Forward Connection String header from the original MCP request
    if let Some(cs) = http_req.headers().get("x-mycelium-connection-string") {
        if let Ok(cs_str) = cs.to_str() {
            tracing::debug!(
                mcp.cs_header_present = true,
                "Forwarding Connection String header"
            );
            downstream = downstream
                .insert_header(("x-mycelium-connection-string", cs_str));
        }
    }

    // Forward the caller's real IP and this process's loopback proof, so the
    // router counts this call against the caller, not the loopback address.
    #[cfg(feature = "rate-limit")]
    if let Some(proof) = http_req.app_data::<web::Data<McpLoopbackProof>>() {
        if let Some(client_ip) =
            resolve_rate_limit_client_ip(http_req, config.get_ref(), proof)
        {
            downstream = downstream
                .insert_header((
                    MCP_LOOPBACK_CLIENT_IP_KEY,
                    client_ip.to_string(),
                ))
                .insert_header((MCP_LOOPBACK_PROOF_KEY, proof.header_value()));
        }
    }

    // ── Send ─────────────────────────────────────────────────────────────────
    let send_result = if let Some(body_val) = body {
        match serde_json::to_vec(&body_val) {
            Ok(bytes) => {
                downstream
                    .insert_header(("Content-Type", "application/json"))
                    .send_body(bytes)
                    .await
            }
            Err(e) => {
                return error_response(
                    rpc_req.id.clone(),
                    types::JsonRpcError {
                        code: types::codes::INTERNAL_ERROR,
                        message: format!(
                            "Failed to serialize request body: {e}"
                        ),
                        data: None,
                    },
                );
            }
        }
    } else {
        downstream.send().await
    };

    // ── Build MCP result from downstream response ────────────────────────────
    let tool_result = match send_result {
        Ok(mut resp) => {
            let status = resp.status().as_u16();
            let body_text = resp
                .body()
                .limit(10 * 1024 * 1024)
                .await
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_else(|e| {
                    format!("Failed to read response body: {e}")
                });

            let is_error = if status >= 400 { Some(true) } else { None };

            CallToolResult {
                content: vec![ToolContent {
                    r#type: "text".to_string(),
                    text: if status >= 400 {
                        format!("HTTP {status}\n{body_text}")
                    } else {
                        body_text
                    },
                }],
                is_error,
            }
        }
        Err(e) => CallToolResult {
            content: vec![ToolContent {
                r#type: "text".to_string(),
                text: format!("Loopback request failed: {e}"),
            }],
            is_error: Some(true),
        },
    };

    match serde_json::to_value(tool_result) {
        Ok(v) => success_response(rpc_req.id.clone(), v),
        Err(e) => error_response(
            rpc_req.id.clone(),
            types::JsonRpcError {
                code: types::codes::INTERNAL_ERROR,
                message: format!("Failed to serialize tool result: {e}"),
                data: None,
            },
        ),
    }
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

#[cfg(all(test, feature = "rate-limit"))]
mod tests {
    //! The loopback call of a tool carries the caller's real IP and this
    //! process's proof, so the router counts it against the caller.

    use super::*;
    use crate::dtos::{ServiceWrapper, ToolOperation};

    use actix_web::{
        test::TestRequest, App, HttpRequest as Req, HttpResponse, HttpServer,
    };
    use myc_core::domain::dtos::{
        health_check_info::HealthStatus, http::HttpMethod,
        security_group::SecurityGroup,
    };
    use serde_json::json;
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    const TOOL_PATH: &str = "/svc/echo";
    const CALLER: &str = "203.0.113.7:5000";

    type Seen = Arc<Mutex<Vec<(Option<String>, Option<String>)>>>;

    /// Stands in for the gateway's own router: records the two internal
    /// headers of every call it receives.
    async fn start_loopback() -> (u16, Seen) {
        let seen = Seen::default();
        let shared = seen.clone();
        let server = HttpServer::new(move || {
            let seen = shared.clone();
            App::new().default_service(web::to(move |req: Req| {
                let seen = seen.clone();
                async move {
                    let header = |name: &str| {
                        req.headers()
                            .get(name)
                            .and_then(|value| value.to_str().ok())
                            .map(str::to_string)
                    };
                    seen.lock().unwrap().push((
                        header(MCP_LOOPBACK_CLIENT_IP_KEY),
                        header(MCP_LOOPBACK_PROOF_KEY),
                    ));
                    HttpResponse::Ok().body("{}")
                }
            }))
        })
        .workers(1)
        .bind(("127.0.0.1", 0))
        .unwrap();
        let port = server.addrs()[0].port();
        actix_web::rt::spawn(server.run());

        (port, seen)
    }

    fn registry() -> web::Data<ServiceOpenApiSchema> {
        let operation = ToolOperation {
            path: TOOL_PATH.to_string(),
            method: HttpMethod::Get,
            operation: serde_json::from_value(
                json!({ "operationId": "echo", "responses": {} }),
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

        web::Data::new(
            ServiceOpenApiSchema::new(vec![operation], HashMap::new()).unwrap(),
        )
    }

    fn config(port: u16) -> web::Data<ApiConfig> {
        let mut config: ApiConfig =
            serde_json::from_value(json!({ "logging": {} })).unwrap();
        config.service_ip = "127.0.0.1".to_string();
        config.service_port = port;

        web::Data::new(config)
    }

    fn call_request() -> JsonRpcRequest {
        let name = build_mcp_tool_name(
            "GET",
            Some(&"echo".to_string()),
            "svc",
            TOOL_PATH,
        );

        JsonRpcRequest {
            jsonrpc: Some("2.0".to_string()),
            method: "tools/call".to_string(),
            params: Some(json!({ "name": name, "arguments": {} })),
            id: Some(json!(1)),
        }
    }

    async fn call_tool(http_req: &HttpRequest, port: u16) -> JsonRpcResponse {
        handle_call_tool(
            http_req,
            &call_request(),
            &registry(),
            &web::Data::new(Client::default()),
            &config(port),
        )
        .await
    }

    #[actix_web::test]
    async fn the_loopback_carries_the_caller_ip_and_the_proof() {
        let (port, seen) = start_loopback().await;
        let proof = McpLoopbackProof::generate();
        // A client cannot choose the forwarded IP: its own copy is ignored.
        let http_req = TestRequest::default()
            .peer_addr(CALLER.parse().unwrap())
            .insert_header((MCP_LOOPBACK_CLIENT_IP_KEY, "198.51.100.1"))
            .app_data(web::Data::new(proof.clone()))
            .to_http_request();

        call_tool(&http_req, port).await;

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let (client_ip, presented) = &seen[0];
        assert_eq!(client_ip.as_deref(), Some("203.0.113.7"));
        assert!(proof.matches(presented.as_deref().unwrap()));
    }

    #[actix_web::test]
    async fn without_the_proof_in_app_data_nothing_is_forwarded() {
        let (port, seen) = start_loopback().await;
        let http_req = TestRequest::default()
            .peer_addr(CALLER.parse().unwrap())
            .to_http_request();

        call_tool(&http_req, port).await;

        assert_eq!(seen.lock().unwrap().as_slice(), &[(None, None)]);
    }
}

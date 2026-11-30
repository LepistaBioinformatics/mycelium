use super::super::schema;
use crate::rpc::{method_names, params};

pub fn methods() -> Vec<serde_json::Value> {
    let upgrade_schema =
        schema::param_schema_value::<params::UpgradeAccountPrivilegesParams>();
    let downgrade_schema = schema::param_schema_value::<
        params::DowngradeAccountPrivilegesParams,
    >();
    let reset_totp_schema =
        schema::param_schema_value::<params::ResetUserTotpParams>();

    vec![
        serde_json::json!({
            "name": method_names::STAFF_ACCOUNTS_UPGRADE_PRIVILEGES,
            "summary": "Upgrade account privileges",
            "description": "Increases permissions of the account. Target type (to): Staff or Manager. Requires Staff privileges.",
            "tags": [{ "name": "staff" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": upgrade_schema }],
            "result": { "name": "result", "description": "Updated account (UpdatingResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::STAFF_ACCOUNTS_DOWNGRADE_PRIVILEGES,
            "summary": "Downgrade account privileges",
            "description": "Decreases permissions of the account. Target type (to): Manager or User. Requires Staff privileges.",
            "tags": [{ "name": "staff" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": downgrade_schema }],
            "result": { "name": "result", "description": "Updated account (UpdatingResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::STAFF_USERS_RESET_TOTP,
            "summary": "Reset a user's TOTP",
            "description": "Disables the TOTP of another user so they enroll again on their next login (accounts covered by [auth.totp] requiredFor are forced to). Audited and notified to the user by email. Staff cannot reset their own TOTP (MYC00018). Requires Staff privileges (MYC00019).",
            "tags": [{ "name": "staff" }, { "name": "users" }],
            "params": [{ "name": "params", "required": true, "schema": reset_totp_schema }],
            "result": { "name": "result", "description": "{ reset: true }", "schema": { "type": "object", "properties": { "reset": { "type": "boolean" } }, "required": ["reset"] } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
    ]
}

#[cfg(test)]
mod tests {
    use crate::rpc::{
        method_names,
        openrpc::{generate_openrpc_spec, OpenRpcSpecConfig},
    };

    #[test]
    fn openrpc_spec_documents_the_reset_totp_method() {
        let spec = generate_openrpc_spec(&OpenRpcSpecConfig::default());

        let method = spec["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|method| {
                method["name"] == method_names::STAFF_USERS_RESET_TOTP
            })
            .expect("method missing from the OpenRPC spec");

        let schema = &method["params"][0]["schema"];

        assert!(schema["properties"]["email"].is_object(), "{method}");
        assert_eq!(schema["required"][0], "email", "{method}");
    }
}

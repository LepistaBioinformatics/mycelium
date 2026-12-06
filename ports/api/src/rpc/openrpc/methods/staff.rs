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
    let set_license_verification_schema =
        schema::param_schema_value::<params::SetLicenseVerificationParams>();
    let license_verification_result = license_verification_result();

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
        serde_json::json!({
            "name": method_names::STAFF_INSTANCE_GET_LICENSE_VERIFICATION,
            "summary": "Read the license verification policy",
            "description": "Whether pending invitations grant access on this instance, and who last changed it. requireVerifiedLicenses false (also when never set): a license grants access before its invitation is accepted. Requires Staff privileges (MYC00019). No params.",
            "tags": [{ "name": "staff" }, { "name": "instance" }],
            "params": [],
            "result": license_verification_result.clone(),
            "errors": [{ "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::STAFF_INSTANCE_SET_LICENSE_VERIFICATION,
            "summary": "Require accepted invitations, or stop requiring them",
            "description": "With requireVerifiedLicenses true, a license whose invitation is still pending grants nothing on REST, JSON-RPC, MCP, downstream routes or federation, and is left out of x-mycelium-profile. Stored in instance_settings; this gateway applies it at once, other instances within 30 seconds. Requires Staff privileges (MYC00019).",
            "tags": [{ "name": "staff" }, { "name": "instance" }],
            "params": [{ "name": "params", "required": true, "schema": set_license_verification_schema }],
            "result": license_verification_result,
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
    ]
}

/// The stored policy, as both license verification methods answer it
fn license_verification_result() -> serde_json::Value {
    serde_json::json!({
        "name": "result",
        "description": "The license verification policy (LicenseVerificationSetting)",
        "schema": {
            "type": "object",
            "properties": {
                "requireVerifiedLicenses": { "type": "boolean" },
                "updated": { "type": "string", "format": "date-time" },
                "updatedBy": { "type": "object" }
            },
            "required": ["requireVerifiedLicenses"]
        }
    })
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

    fn documented(name: &str) -> serde_json::Value {
        let spec = generate_openrpc_spec(&OpenRpcSpecConfig::default());

        spec["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|method| method["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("{name} missing from the OpenRPC spec"))
    }

    #[test]
    fn openrpc_spec_documents_the_license_verification_methods() {
        let get =
            documented(method_names::STAFF_INSTANCE_GET_LICENSE_VERIFICATION);
        let set =
            documented(method_names::STAFF_INSTANCE_SET_LICENSE_VERIFICATION);

        assert_eq!(get["params"], serde_json::json!([]), "{get}");

        let schema = &set["params"][0]["schema"];
        assert!(
            schema["properties"]["requireVerifiedLicenses"].is_object(),
            "{set}"
        );
        assert_eq!(schema["required"][0], "requireVerifiedLicenses", "{set}");

        for method in [get, set] {
            assert_eq!(
                method["result"]["schema"]["required"][0],
                "requireVerifiedLicenses",
                "{method}"
            );
        }
    }
}

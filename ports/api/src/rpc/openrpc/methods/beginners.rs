use super::super::schema;
use crate::rpc::{method_names, params};

pub fn methods() -> Vec<serde_json::Value> {
    let create_default_account_schema =
        schema::param_schema_value::<params::CreateDefaultAccountParams>();
    let update_own_account_name_schema =
        schema::param_schema_value::<params::UpdateOwnAccountNameParams>();
    let delete_my_account_schema =
        schema::param_schema_value::<params::DeleteMyAccountParams>();
    let accept_invitation_schema =
        schema::param_schema_value::<params::AcceptInvitationParams>();
    let create_account_meta_schema =
        schema::param_schema_value::<params::CreateAccountMetaParams>();
    let update_account_meta_schema =
        schema::param_schema_value::<params::UpdateAccountMetaParams>();
    let delete_account_meta_schema =
        schema::param_schema_value::<params::DeleteAccountMetaParams>();
    let link_telegram_schema =
        schema::param_schema_value::<params::LinkTelegramParams>();
    let fetch_my_profile_schema =
        schema::param_schema_value::<params::FetchMyProfileParams>();
    let fetch_tenant_public_info_schema =
        schema::param_schema_value::<params::FetchTenantPublicInfoParams>();
    let create_connection_string_schema =
        schema::param_schema_value::<params::CreateConnectionStringParams>();
    let create_notification_connection_string_schema =
        schema::param_schema_value::<
            params::CreateNotificationConnectionStringParams,
        >();
    let revoke_connection_string_schema =
        schema::param_schema_value::<params::RevokeConnectionStringParams>();
    let delete_connection_string_schema =
        schema::param_schema_value::<params::DeleteConnectionStringParams>();
    let create_default_user_schema =
        schema::param_schema_value::<params::CreateDefaultUserParams>();
    let totp_start_activation_schema =
        schema::param_schema_value::<params::TotpStartActivationParams>();
    let totp_finish_activation_schema =
        schema::param_schema_value::<params::TotpFinishActivationParams>();
    let totp_disable_schema =
        schema::param_schema_value::<params::TotpDisableParams>();
    let list_login_activity_schema =
        schema::param_schema_value::<params::ListLoginActivityParams>();

    vec![
        serde_json::json!({
            "name": method_names::BEGINNERS_APP_CONFIG_GET_PUBLIC_INFO,
            "summary": "Get public application configuration",
            "description": "Returns the application's public branding and locale settings (domainName, domainUrl, locale). No authentication required.",
            "tags": [{ "name": "beginners" }, { "name": "appConfig" }],
            "params": [],
            "result": {
                "name": "result",
                "description": "Public config with domainName, domainUrl and locale",
                "schema": {
                    "type": "object",
                    "properties": {
                        "domainName": { "type": "string" },
                        "domainUrl": { "type": ["string", "null"] },
                        "locale": { "type": ["string", "null"] }
                    },
                    "required": ["domainName"]
                }
            },
            "errors": [{ "code": -32603, "message": "Internal error" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_CREATE,
            "summary": "Create a user-related account",
            "description": "Creates an account for a physical person. Uses credentials from the request (multi-identity provider).",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [{ "name": "params", "description": "Creation parameters", "required": true, "schema": create_default_account_schema }],
            "result": { "name": "result", "description": "Created or existing account", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32600, "message": "Invalid request" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_GET,
            "summary": "Get my account details",
            "description": "Returns the details of the account associated with the current user.",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [],
            "result": { "name": "result", "description": "Account or not found (FetchResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_UPDATE_NAME,
            "summary": "Update account name",
            "description": "Updates the account name. Restricted to the account owner (accountId must match authenticated user's account).",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": update_own_account_name_schema }],
            "result": { "name": "result", "description": "Updated or not modified (UpdatingResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_DELETE,
            "summary": "Delete my account",
            "description": "Deletes the account associated with the current user. Restricted to the account owner (accountId must match authenticated user's account).",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": delete_my_account_schema }],
            "result": { "name": "result", "description": "null on success (DeletionResponseKind)", "schema": { "type": "null" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_GUESTS_ACCEPT_INVITATION,
            "summary": "Accept invitation",
            "description": "Accepts an invitation to join an account as a guest. License must match account_id, guest_role_name and permission.",
            "tags": [{ "name": "beginners" }, { "name": "guests" }],
            "params": [{ "name": "params", "description": "Account ID, guest role name, permission (0=Read, 1=Write)", "required": true, "schema": accept_invitation_schema }],
            "result": { "name": "result", "description": "Updated (UpdatingResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_META_CREATE,
            "summary": "Create account metadata",
            "description": "Registers a metadata key-value for the current account (e.g. phone_number, telegram_user, locale, custom:key).",
            "tags": [{ "name": "beginners" }, { "name": "meta" }],
            "params": [{ "name": "params", "description": "Key and value", "required": true, "schema": create_account_meta_schema }],
            "result": { "name": "result", "description": "Created (CreateResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TELEGRAM_LINK,
            "summary": "Link Telegram identity",
            "description": "Verifies the Telegram Mini App initData against the tenant's bot and stores the Telegram user on the current account.",
            "tags": [{ "name": "beginners" }, { "name": "telegram" }],
            "params": [{ "name": "params", "description": "Tenant and initData", "required": true, "schema": link_telegram_schema }],
            "result": { "name": "result", "description": "null on success", "schema": { "type": "null" } },
            "errors": [{ "code": -32602, "message": "Invalid params, invalid initData or Telegram not configured for the tenant" }, { "code": 409, "message": "MYC00050: the account already has a Telegram identity, or the Telegram id is linked to another account" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TELEGRAM_UNLINK,
            "summary": "Unlink Telegram identity",
            "description": "Removes the Telegram user from the current account.",
            "tags": [{ "name": "beginners" }, { "name": "telegram" }],
            "params": [],
            "result": { "name": "result", "description": "null on success", "schema": { "type": "null" } },
            "errors": [{ "code": -32602, "message": "MYC00051: the account has no Telegram identity" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_META_UPDATE,
            "summary": "Update account metadata",
            "description": "Updates a metadata key-value for the current account.",
            "tags": [{ "name": "beginners" }, { "name": "meta" }],
            "params": [{ "name": "params", "description": "Key and value", "required": true, "schema": update_account_meta_schema }],
            "result": { "name": "result", "description": "Updated (UpdatingResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_META_DELETE,
            "summary": "Delete account metadata",
            "description": "Deletes a metadata key for the current account.",
            "tags": [{ "name": "beginners" }, { "name": "meta" }],
            "params": [{ "name": "params", "description": "Meta key", "required": true, "schema": delete_account_meta_schema }],
            "result": { "name": "result", "description": "The string \"Deleted\" on success, or { \"NotDeleted\": [id, reason] } when nothing was deleted (DeletionResponseKind as serialized by serde)", "schema": { "type": ["string", "object"] } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_PROFILE_GET,
            "summary": "Fetch my profile",
            "description": "Returns the current user's Mycelium profile. Optionally expand licensed resources and tenants ownership as URL strings (withUrl, default true).",
            "tags": [{ "name": "beginners" }, { "name": "profile" }],
            "params": [{ "name": "params", "description": "Optional withUrl (default true)", "required": false, "schema": fetch_my_profile_schema }],
            "result": { "name": "result", "description": "Profile", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TENANTS_GET_PUBLIC_INFO,
            "summary": "Fetch tenant public info",
            "description": "Returns public info for a tenant. Profile must have tenant license or ownership.",
            "tags": [{ "name": "beginners" }, { "name": "tenants" }],
            "params": [{ "name": "params", "required": true, "schema": fetch_tenant_public_info_schema }],
            "result": { "name": "result", "description": "Tenant or not found (FetchResponseKind)", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TOKENS_CREATE,
            "summary": "Create connection string",
            "description": "Creates a connection string for the user account. Optional tenant_id, service_account_id, roles to scope the token.",
            "tags": [{ "name": "beginners" }, { "name": "tokens" }],
            "params": [{ "name": "params", "required": true, "schema": create_connection_string_schema }],
            "result": { "name": "result", "description": "Object with connectionString", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TOKENS_CREATE_NOTIFICATION,
            "summary": "Create notification connection string",
            "description": "Creates a connection string a downstream service uses to send emails through the gateway. It carries the notify:email scope and the service senderTag, and is rejected on every other gateway surface. Errors: MYC00035 (invalid expiration, or tenant required), MYC00036 (service notifications not enabled), MYC00037 (issuer not allowed).",
            "tags": [{ "name": "beginners" }, { "name": "tokens" }],
            "params": [{ "name": "params", "required": true, "schema": create_notification_connection_string_schema }],
            "result": { "name": "result", "description": "Object with connectionString", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TOKENS_LIST_NOTIFICATION_SERVICES,
            "summary": "List notification issuance options",
            "description": "Lists the services the caller can issue notification connection strings for (senderTag, displayName, recipientPolicy, the tenants a string can be bound to and whether it can be issued without a tenant), plus the instance maxConnectionStringTtlInDays. Every option passes the same issuer check as beginners.tokens.createNotification.",
            "tags": [{ "name": "beginners" }, { "name": "tokens" }],
            "params": [],
            "result": { "name": "result", "description": "NotificationIssuanceOptions", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TOKENS_LIST,
            "summary": "List my connection strings",
            "description": "Lists all connection strings for the current user.",
            "tags": [{ "name": "beginners" }, { "name": "tokens" }],
            "params": [],
            "result": { "name": "result", "description": "List of PublicConnectionStringInfo", "schema": { "type": "array" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TOKENS_REVOKE,
            "summary": "Revoke connection string",
            "description": "Sets the token expiration to now, making it immediately invalid while keeping it visible in the listing.",
            "tags": [{ "name": "beginners" }, { "name": "tokens" }],
            "params": [{ "name": "params", "required": true, "schema": revoke_connection_string_schema }],
            "result": { "name": "result", "description": "null once the expiration is set to now; the token row is kept", "schema": { "type": "null" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_TOKENS_DELETE,
            "summary": "Delete connection string",
            "description": "Permanently removes a connection string row owned by the current account.",
            "tags": [{ "name": "beginners" }, { "name": "tokens" }],
            "params": [{ "name": "params", "required": true, "schema": delete_connection_string_schema }],
            "result": { "name": "result", "description": "null once the token row is deleted", "schema": { "type": "null" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_USERS,
            "summary": "Create default user",
            "description": "Registers a new user bound to an external identity provider. A Bearer token issued by that provider is required.",
            "tags": [{ "name": "beginners" }, { "name": "users" }],
            "params": [{ "name": "params", "required": true, "schema": create_default_user_schema }],
            "result": { "name": "result", "description": "Success message", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32600, "message": "Invalid request" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_USERS_TOTP_START_ACTIVATION,
            "summary": "TOTP start activation",
            "description": "Starts TOTP activation for the authenticated user. Optional qrCode to get QR code URL.",
            "tags": [{ "name": "beginners" }, { "name": "users" }],
            "params": [{ "name": "params", "required": true, "schema": totp_start_activation_schema }],
            "result": { "name": "result", "description": "totpUrl and totpSecret", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_USERS_TOTP_FINISH_ACTIVATION,
            "summary": "TOTP finish activation",
            "description": "Finishes TOTP activation of the authenticated user with the token from the authenticator app.",
            "tags": [{ "name": "beginners" }, { "name": "users" }],
            "params": [{ "name": "params", "required": true, "schema": totp_finish_activation_schema }],
            "result": { "name": "result", "description": "finished: true", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_USERS_TOTP_DISABLE,
            "summary": "TOTP disable",
            "description": "Disables TOTP for the authenticated user.",
            "tags": [{ "name": "beginners" }, { "name": "users" }],
            "params": [{ "name": "params", "required": true, "schema": totp_disable_schema }],
            "result": { "name": "result", "description": "Empty object on success", "schema": { "type": "object" } },
            "errors": [{ "code": -32602, "message": "Invalid params" }, { "code": -32401, "message": "Forbidden" }]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_LOGIN_ACTIVITY_LIST,
            "summary": "List my login activity",
            "description": "Lists the login events of the authenticated user, newest first: date, channel, browser, OS, IP, location (when GeoIP is enabled) and whether the device was new. Always the caller's own events; there is no user parameter.",
            "tags": [{ "name": "beginners" }, { "name": "loginActivity" }],
            "params": [{ "name": "params", "required": false, "schema": list_login_activity_schema }],
            "result": {
                "name": "result",
                "description": "Paginated LoginActivityEntry records: { count, skip, size, records }; null when the page has no event",
                "schema": {
                    "type": ["object", "null"],
                    "properties": {
                        "count": { "type": "integer" },
                        "skip": { "type": ["integer", "null"] },
                        "size": { "type": ["integer", "null"] },
                        "records": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "createdAt": { "type": "string", "format": "date-time" },
                                    "channel": { "type": "string", "enum": ["hostedLogin", "telegram", "federationLink"] },
                                    "browser": { "type": "string" },
                                    "os": { "type": "string" },
                                    "ip": { "type": ["string", "null"] },
                                    "location": {
                                        "type": ["object", "null"],
                                        "properties": {
                                            "countryCode": { "type": "string" },
                                            "city": { "type": ["string", "null"] }
                                        }
                                    },
                                    "isNewDevice": { "type": "boolean" }
                                },
                                "required": ["createdAt", "channel", "browser", "os", "isNewDevice"]
                            }
                        }
                    }
                }
            },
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
    fn openrpc_spec_documents_the_notification_issuance_options_method() {
        let spec = generate_openrpc_spec(&OpenRpcSpecConfig::default());

        let documented =
            spec["methods"].as_array().unwrap().iter().any(|method| {
                method["name"]
                    == method_names::BEGINNERS_TOKENS_LIST_NOTIFICATION_SERVICES
            });

        assert!(documented);
    }

    #[test]
    fn openrpc_spec_documents_the_notification_token_method() {
        let spec = generate_openrpc_spec(&OpenRpcSpecConfig::default());

        let method = spec["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|method| {
                method["name"]
                    == method_names::BEGINNERS_TOKENS_CREATE_NOTIFICATION
            })
            .expect("method missing from the OpenRPC spec");

        let properties = &method["params"][0]["schema"]["properties"];

        assert!(properties["senderTag"].is_object(), "{method}");
        assert!(properties["expiration"].is_object(), "{method}");
    }

    #[test]
    fn openrpc_spec_documents_the_login_activity_method_without_user_param() {
        let spec = generate_openrpc_spec(&OpenRpcSpecConfig::default());

        let method = spec["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|method| {
                method["name"] == method_names::BEGINNERS_LOGIN_ACTIVITY_LIST
            })
            .expect("method missing from the OpenRPC spec");

        let properties = method["params"][0]["schema"]["properties"]
            .as_object()
            .unwrap();
        let mut names: Vec<&String> = properties.keys().collect();
        names.sort();

        assert_eq!(names, ["page", "pageSize"], "{method}");
    }

    #[test]
    fn openrpc_spec_documents_the_telegram_methods() {
        let spec = generate_openrpc_spec(&OpenRpcSpecConfig::default());
        let methods = spec["methods"].as_array().unwrap();

        let params_of = |name: &str| {
            let method = methods
                .iter()
                .find(|method| method["name"] == name)
                .unwrap_or_else(|| panic!("{name} missing from the spec"));

            let mut names: Vec<String> = method["params"]
                .as_array()
                .unwrap()
                .first()
                .map(|param| {
                    param["schema"]["properties"]
                        .as_object()
                        .unwrap()
                        .keys()
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            names
        };

        assert_eq!(
            params_of(method_names::BEGINNERS_TELEGRAM_LINK),
            ["initData", "tenantId"]
        );
        assert!(params_of(method_names::BEGINNERS_TELEGRAM_UNLINK).is_empty());
        assert_eq!(
            params_of(method_names::TENANT_OWNER_TELEGRAM_SET_CONFIG),
            ["botToken", "tenantId", "webhookSecret"]
        );
    }
}

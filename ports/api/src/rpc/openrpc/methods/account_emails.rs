use super::super::schema;
use crate::rpc::{method_names, params};

/// An address of the caller's account, as `list` and `confirm` return it
fn account_email_entry_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "userId": { "type": "string", "format": "uuid" },
            "email": { "type": "string" },
            "isPrincipal": { "type": "boolean" },
            "created": { "type": "string", "format": "date-time" }
        },
        "required": ["userId", "email", "isPrincipal", "created"]
    })
}

pub fn methods() -> Vec<serde_json::Value> {
    let add_schema =
        schema::param_schema_value::<params::AddAccountEmailParams>();
    let confirm_schema =
        schema::param_schema_value::<params::ConfirmAccountEmailParams>();
    let remove_schema =
        schema::param_schema_value::<params::RemoveAccountEmailParams>();
    let make_principal_schema =
        schema::param_schema_value::<params::MakeAccountEmailPrincipalParams>();
    let no_account = serde_json::json!({ "code": -32602, "message": "MYC00009: the caller has no account" });
    let not_interactive = serde_json::json!({ "code": -32401, "message": "Forbidden: requires an interactive sign-in by an address of the account; connection strings are refused" });

    vec![
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_EMAILS_ADD,
            "summary": "Request an address addition",
            "description": "Sends an 8-digit code to the address, valid for the token lifetime. The answer is the same whether or not the address belongs to another account.",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": add_schema }],
            "result": { "name": "result", "description": "null on success", "schema": { "type": "null" } },
            "errors": [
                { "code": -32602, "message": "Invalid params or invalid address" },
                no_account,
                not_interactive.clone(),
                { "code": 409, "message": "MYC00053: the address is already on this account; MYC00054: the account already holds the maximum number of addresses" },
                { "code": 429, "message": "MYC00059: too many codes requested; retry later" }
            ]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_EMAILS_CONFIRM,
            "summary": "Confirm an address addition",
            "description": "Adds the address to the caller's account as a secondary address, given the code sent to it.",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": confirm_schema }],
            "result": { "name": "result", "description": "The added address", "schema": account_email_entry_schema() },
            "errors": [
                { "code": -32602, "message": "Invalid params; MYC00055: invalid, expired or spent code, or address unavailable" },
                no_account,
                not_interactive.clone()
            ]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_EMAILS_LIST,
            "summary": "List my account addresses",
            "description": "Lists the addresses of the caller's account, the principal first.",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [],
            "result": { "name": "result", "description": "The account addresses", "schema": { "type": "array", "items": account_email_entry_schema() } },
            "errors": [no_account, not_interactive.clone()]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_EMAILS_REMOVE,
            "summary": "Remove an address",
            "description": "Removes a secondary address from the caller's account and deletes its user.",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": remove_schema }],
            "result": { "name": "result", "description": "null on success", "schema": { "type": "null" } },
            "errors": [
                { "code": -32602, "message": "Invalid params; MYC00009: the address is not on the caller's account" },
                { "code": 409, "message": "MYC00056: the principal address; MYC00057: the address of the current session; MYC00058: the address owns a tenant" },
                not_interactive.clone()
            ]
        }),
        serde_json::json!({
            "name": method_names::BEGINNERS_ACCOUNTS_EMAILS_MAKE_PRINCIPAL,
            "summary": "Make an address the principal",
            "description": "The address becomes the principal of the caller's account and takes its second factor and known devices; the previous principal becomes a secondary address. Both addresses are notified.",
            "tags": [{ "name": "beginners" }, { "name": "accounts" }],
            "params": [{ "name": "params", "required": true, "schema": make_principal_schema }],
            "result": { "name": "result", "description": "null on success", "schema": { "type": "null" } },
            "errors": [
                { "code": -32602, "message": "Invalid params; MYC00009: the address is not on the caller's account" },
                not_interactive
            ]
        }),
    ]
}

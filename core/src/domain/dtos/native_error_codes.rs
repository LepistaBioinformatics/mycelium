use crate::domain::dtos::error_code::ErrorCode;

use enum_iterator::{all, Sequence};
use mycelium_base::utils::errors::{execution_err, MappedErrors};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fmt::{Display, Formatter, Result as FmtResult},
};

/// Here the mycelium native error codes are defined
///
/// This is a list of all the error codes that are used in the system.
#[derive(
    Debug, PartialEq, Sequence, Serialize, Deserialize, Hash, Eq, Clone, Copy,
)]
pub enum NativeErrorCodes {
    ///
    /// code: "MYC00001",
    /// message: "Database Client Unavailable error",
    /// details: "Database Client error. Could not fetch client.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00001 = 1,

    ///
    /// code: "MYC00002",
    /// message: "User already registered in Mycelium",
    /// details: "When a manager account try to register a new account and the account owner already exists this error should be returned.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00002,

    ///
    /// code: "MYC00003",
    /// message: "Account already registered in Mycelium",
    /// details: "When a manager account try to register a new account and the account already exists this error should be returned.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00003,

    ///
    /// code: "MYC00004",
    /// message: "Could not check profile verbose status",
    /// details: "This error should be dispatched when use-cases could not access the account verbose-status during validations.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00004,

    ///
    /// code: "MYC00005",
    /// message: "Action restricted to active users",
    /// details: "Indicates that the desired action should only be performed by active users.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00005,

    ///
    /// code: "MYC00006",
    /// message: "Action restricted to manager users",
    /// details: "Indicates that the action requires manager privileges.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00006,

    ///
    /// code: "MYC00007",
    /// message: "Updating action failed",
    /// details: "Action dispatched when an update action was preceded by unknown error.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00007,

    ///
    /// code: "MYC00008",
    /// message: "Token not found or expired",
    /// details: "Indicates that the token was not found or has expired.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00008,

    ///
    /// code: "MYC00009",
    /// message: "User not found",
    /// details: "Indicates that the user was not found.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00009,

    ///
    /// code: "MYC00010",
    /// message: "Unable to notify user",
    /// details: "Indicates that the system was unable to notify the user, but the action was successful.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00010,

    ///
    /// code: "MYC00011",
    /// message: "New Password is the same as the old one",
    /// details: "Indicates that the new password is the same as the old one.",
    /// is_internal: false,
    /// is_native: true
    ///
    /// Deprecated: no longer emitted since password login and password
    /// reset were removed. Kept reserved; never reuse this code.
    ///
    MYC00011,

    ///
    /// code: "MYC00012",
    /// message: "Unable to validate password",
    /// details: "Indicates that the system was unable to validate the password.",
    /// is_internal: false,
    /// is_native: true
    ///
    /// Deprecated: no longer emitted since password login and password
    /// reset were removed. Kept reserved; never reuse this code.
    ///
    MYC00012,

    ///
    /// code: "MYC00013",
    /// message: "Unauthorized action",
    /// details: "Indicates that the action is unauthorized.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00013,

    ///
    /// code: "MYC00014",
    /// message: "Tenant name already exists",
    /// details: "Indicates that the tenant name already exists.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00014,

    ///
    /// code: "MYC00015",
    /// message: "Tenant owner already exists",
    /// details: "Indicates that the tenant owner already exists.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00015,

    ///
    /// code: "MYC00016",
    /// message: "Tenant owner not found",
    /// details: "Indicates that the tenant owner was not found.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00016,

    ///
    /// code: "MYC00017",
    /// message: "Guest already exists",
    /// details: "Indicates that the guest already exists.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00017,

    ///
    /// code: "MYC00018",
    /// message: "Invalid user operation",
    /// details: "Indicates that the user operation is invalid.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00018,

    ///
    /// code: "MYC00019",
    /// message: "Insufficient privileges",
    /// details: "Indicates that the user has insufficient privileges.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00019,

    ///
    /// code: "MYC00020",
    /// message: "Possible security issue",
    /// details: "The informed scope is not valid.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00020,

    ///
    /// code: "MYC00021",
    /// message: "Totp Already Enabled",
    /// details: "Indicates that the user already has TOTP enabled.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00021,

    ///
    /// code: "MYC00022",
    /// message: "Totp Disabled",
    /// details: "Indicates that the user does not have TOTP enabled.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00022,

    ///
    /// code: "MYC00023",
    /// message: "Totp Token invalid",
    /// details: "Indicates that the TOTP token is invalid.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00023,

    ///
    /// code: "MYC00030",
    /// message: "Connection string is missing the HMAC key version (KVR).",
    /// details: "Dispatched when a connection string parses but does not carry a KVR bean; the signature cannot be located without a key version.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00030,

    ///
    /// code: "MYC00031",
    /// message: "Connection string references an unknown HMAC key version.",
    /// details: "Dispatched when the KVR bean points to a version that is not listed in the configured HMAC key set (key retired or never provisioned).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00031,

    ///
    /// code: "MYC00032",
    /// message: "Connection string signature mismatch.",
    /// details: "Dispatched when HMAC verification fails: the stored SIG does not match the recomputed signature under the version-selected HMAC key.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00032,

    ///
    /// code: "MYC00033",
    /// message: "Scoped connection string not allowed on this surface.",
    /// details: "Dispatched when a connection string carrying a scope (SCP bean, e.g. a notification string) is presented to a routed, REST or RPC surface that accepts only general connection strings.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00033,

    ///
    /// code: "MYC00034",
    /// message: "Connection string lacks the notification scope.",
    /// details: "Dispatched when a general connection string, or one without the notify:email scope, is presented to the notification send endpoint.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00034,

    ///
    /// code: "MYC00035",
    /// message: "Invalid notification connection string request.",
    /// details: "Dispatched when the requested expiration is not positive or exceeds the configured maximum, or when the service recipient policy is tenantMembers and no tenant was informed.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00035,

    ///
    /// code: "MYC00036",
    /// message: "Service notifications not enabled.",
    /// details: "Dispatched when the target service has no notifications block, or it was disabled after the connection string was issued.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00036,

    ///
    /// code: "MYC00037",
    /// message: "Notification issuer not allowed.",
    /// details: "Dispatched when the issuer lacks the service issuerRoles, or the tenant is not listed in the service issuerTenants, at issuance or at send time.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00037,

    ///
    /// code: "MYC00038",
    /// message: "Invalid notification content.",
    /// details: "Dispatched when the template is not declared or not found, a variable is missing or invalid, or the recipient count is out of range.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00038,

    ///
    /// code: "MYC00039",
    /// message: "Notification recipient not allowed.",
    /// details: "Dispatched when a recipient violates the service recipient policy.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00039,

    ///
    /// code: "MYC00040",
    /// message: "Notification quota exceeded.",
    /// details: "Dispatched when the service exceeded its hourly notification quota.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00040,

    ///
    /// code: "MYC00041",
    /// message: "Downstream profile signing could not be prepared.",
    /// details: "Dispatched at boot when an Ed25519 profile signing key cannot be derived from a configured connection-string HMAC secret (`core.accountLifeCycle.hmacSecrets`), or when a derived key fails its self-test. The gateway refuses to start.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00041,

    ///
    /// code: "MYC00042",
    /// message: "Downstream profile signature could not be issued.",
    /// details: "Dispatched when the gateway fails to produce the `x-mycelium-profile-signature` header for a request. The request is not forwarded to the downstream service.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00042,

    ///
    /// code: "MYC00043",
    /// message: "Invalid downstream profile signature verification configuration.",
    /// details: "Dispatched by a Rust downstream service (`GatewayProfileData`) when `MYCELIUM_JWKS_URL`, `MYCELIUM_JWKS_ALLOW_INSECURE_HTTP`, `MYC_PROFILE_SIGNATURE_TOLERANCE_SECONDS` or `MYC_PROFILE_SIGNATURE_AUDIENCE` is invalid, when the audience is missing while `MYCELIUM_JWKS_URL` is set, or when the gateway profile JWKS is unsafe or malformed. Requests fail closed instead of skipping verification.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00043,

    ///
    /// code: "MYC00044",
    /// message: "TOTP is required for this account.",
    /// details: "Dispatched when a user whose account type is listed in `[auth.totp] requiredFor` tries to disable TOTP, or tries to log in through Telegram (which has no TOTP step). The account must keep a verified TOTP; a staff member can reset it instead.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00044,

    ///
    /// code: "MYC00045",
    /// message: "Invalid guest flag.",
    /// details: "Dispatched when a permit or deny flag sent for a guest of a subscription account does not match `^[a-z0-9][a-z0-9._:-]{0,63}$` (lowercase letters, digits, `.`, `_`, `:`, `-`; starting with a letter or digit; at most 64 characters). The message names the first invalid flag; nothing is stored.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00045,

    ///
    /// code: "MYC00046",
    /// message: "Rate limit exceeded.",
    /// details: "Dispatched by the gateway router when a caller exceeds a route, service, default, max or perClientIp rate limit. Returned with HTTP 429 and a `Retry-After` header (seconds, rounded up, never 0) plus the `RateLimit*` headers when `api.rateLimit.headers` is `draft`.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00046,

    ///
    /// code: "MYC00047",
    /// message: "Rate limit backend unavailable.",
    /// details: "Dispatched when `api.rateLimit.failureMode` is `closed` and the rate limit storage cannot answer in time. The request is not forwarded. Returned with HTTP 503.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00047,

    ///
    /// code: "MYC00048",
    /// message: "Invalid guest flags change.",
    /// details: "Dispatched when a guest flag update mixes the replacing lists (`permitFlags`, `denyFlags`) with the partial lists (`addPermitFlags`, `removePermitFlags`, `addDenyFlags`, `removeDenyFlags`), names the same flag in the add and the remove list of one kind, sends more than 256 items in one list, or sends a flag to remove that is empty or longer than 256 characters. Nothing is read or stored.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00048,

    ///
    /// code: "MYC00049",
    /// message: "Guest flags changed since they were read.",
    /// details: "Dispatched when a guest flag update sends `ifMatch` (or, on REST, an `If-Match` header) that differs from the `flagsEtag` of the guest's current permit and deny lists: the lists changed since the caller read them. The comparison runs under the same row lock as the write, and nothing is written. Read the flags again and retry. Returned with HTTP 412 (JSON-RPC 409).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00049,

    ///
    /// code: "MYC00050",
    /// message: "Telegram identity already linked.",
    /// details: "Dispatched when a Telegram identity link is refused because the account already has a Telegram identity, or because the Telegram id is already linked to another account. Nothing is written. Returned with HTTP 409 (JSON-RPC 409).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00050,

    ///
    /// code: "MYC00051",
    /// message: "Telegram identity not linked.",
    /// details: "Dispatched when a Telegram identity unlink is requested for an account that has no Telegram identity. Nothing is changed. Returned with HTTP 404 (JSON-RPC -32602).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00051,

    ///
    /// code: "MYC00052",
    /// message: "Secret token must be a literal value.",
    /// details: "Dispatched when a webhook secret sent through the API has an environment or Vault reference as its token instead of a literal value. Nothing is stored. A stored webhook secret with such a token is refused at dispatch: that webhook is not called. Returned with HTTP 400 (JSON-RPC -32602).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00052,

    ///
    /// code: "MYC00053",
    /// message: "Address already on this account.",
    /// details: "Dispatched when a user asks to add an email address that is already one of the addresses of their own account. No code is sent. Returned with HTTP 409 (JSON-RPC 409).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00053,

    ///
    /// code: "MYC00054",
    /// message: "Account address limit reached.",
    /// details: "Dispatched when a user asks to add an email address to an account that already has the maximum number of addresses (10, the principal included). No code is sent. Returned with HTTP 409 (JSON-RPC 409).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00054,

    ///
    /// code: "MYC00055",
    /// message: "Invalid account email code.",
    /// details: "Dispatched when confirming an address addition with a code that is wrong, expired, already used or out of attempts, or when the address is not available. Nothing is added. Returned with HTTP 400 (JSON-RPC -32602).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00055,

    ///
    /// code: "MYC00056",
    /// message: "The principal address cannot be removed.",
    /// details: "Dispatched when a user asks to remove the principal address of their account. Make another address the principal first. Returned with HTTP 409 (JSON-RPC 409).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00056,

    ///
    /// code: "MYC00057",
    /// message: "The address of the current session cannot be removed.",
    /// details: "Dispatched when a user asks to remove the address they signed in with. Sign in with another address of the account first. Returned with HTTP 409 (JSON-RPC 409).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00057,

    ///
    /// code: "MYC00058",
    /// message: "The address owns a tenant.",
    /// details: "Dispatched when a user asks to remove an address of their account that owns a tenant. Transfer the tenant ownership first. Returned with HTTP 409 (JSON-RPC 409).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00058,

    ///
    /// code: "MYC00059",
    /// message: "Too many address verification codes requested.",
    /// details: "Dispatched when a code for the same account and address was requested less than 60 seconds ago, 5 wrong codes were already entered against the unexpired codes of that account and address, the account already has 5 unexpired codes, or the address already has, over every account, 20 unexpired codes or 20 wrong codes entered against its unexpired codes. Replaced codes count until they expire. No code is sent; retry later. Returned with HTTP 429 (JSON-RPC 429).",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00059,

    ///
    /// code: "MYC00062",
    /// message: "Request body is not valid JSON.",
    /// details: "JSON-RPC routes: the body cannot be parsed. Returned with HTTP 400 and JSON-RPC code -32700.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00062,

    ///
    /// code: "MYC00063",
    /// message: "Invalid JSON-RPC request.",
    /// details: "JSON-RPC routes: the body is not an accepted envelope, is too large or too slow, or has the wrong content type or encoding. Returned with JSON-RPC code -32600 and HTTP 400, 408, 413 or 415.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00063,

    ///
    /// code: "MYC00064",
    /// message: "JSON-RPC method not found.",
    /// details: "JSON-RPC routes: no rule of the route matches the method. Returned with HTTP 404 and JSON-RPC code -32601.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00064,

    ///
    /// code: "MYC00065",
    /// message: "Authentication required.",
    /// details: "JSON-RPC routes: the method needs a valid login. Returned with HTTP 401 and JSON-RPC code -32001.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00065,

    ///
    /// code: "MYC00066",
    /// message: "Permission denied.",
    /// details: "JSON-RPC routes: the caller may not call the method. Returned with HTTP 403 and JSON-RPC code -32003.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00066,

    ///
    /// code: "MYC00067",
    /// message: "Rejected with the batch.",
    /// details: "JSON-RPC routes: the call was not forwarded because another call of its batch was refused. Returned with JSON-RPC code -32005.",
    /// is_internal: false,
    /// is_native: true
    ///
    MYC00067,

    ///
    /// code: "MYC00068",
    /// message: "Internal error.",
    /// details: "JSON-RPC routes: the gateway failed or the service is unreachable. Returned with HTTP 500 or 502 and JSON-RPC code -32603.",
    /// is_internal: true,
    /// is_native: true
    ///
    MYC00068,
}

impl NativeErrorCodes {
    /// Get parts of a single error code enumerator element
    ///
    /// This method will return a tuple with the prefix and the code of the
    /// enumerator element.
    pub fn parts(&self) -> (String, i32) {
        let pattern = Self::get_self_validation_pattern();
        let error_item = &self.to_string();

        if !pattern.is_match(error_item) {
            panic!("Invalid native error code enum format.");
        }

        let capture = pattern.captures(error_item).unwrap();

        (capture[1].to_string(), capture[2].parse::<i32>().unwrap())
    }

    /// Get the error code as a str.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MYC00001 => "MYC00001",
            Self::MYC00002 => "MYC00002",
            Self::MYC00003 => "MYC00003",
            Self::MYC00004 => "MYC00004",
            Self::MYC00005 => "MYC00005",
            Self::MYC00006 => "MYC00006",
            Self::MYC00007 => "MYC00007",
            Self::MYC00008 => "MYC00008",
            Self::MYC00009 => "MYC00009",
            Self::MYC00010 => "MYC00010",
            Self::MYC00011 => "MYC00011",
            Self::MYC00012 => "MYC00012",
            Self::MYC00013 => "MYC00013",
            Self::MYC00014 => "MYC00014",
            Self::MYC00015 => "MYC00015",
            Self::MYC00016 => "MYC00016",
            Self::MYC00017 => "MYC00017",
            Self::MYC00018 => "MYC00018",
            Self::MYC00019 => "MYC00019",
            Self::MYC00020 => "MYC00020",
            Self::MYC00021 => "MYC00021",
            Self::MYC00022 => "MYC00022",
            Self::MYC00023 => "MYC00023",
            Self::MYC00030 => "MYC00030",
            Self::MYC00031 => "MYC00031",
            Self::MYC00032 => "MYC00032",
            Self::MYC00033 => "MYC00033",
            Self::MYC00034 => "MYC00034",
            Self::MYC00035 => "MYC00035",
            Self::MYC00036 => "MYC00036",
            Self::MYC00037 => "MYC00037",
            Self::MYC00038 => "MYC00038",
            Self::MYC00039 => "MYC00039",
            Self::MYC00040 => "MYC00040",
            Self::MYC00041 => "MYC00041",
            Self::MYC00042 => "MYC00042",
            Self::MYC00043 => "MYC00043",
            Self::MYC00044 => "MYC00044",
            Self::MYC00045 => "MYC00045",
            Self::MYC00046 => "MYC00046",
            Self::MYC00047 => "MYC00047",
            Self::MYC00048 => "MYC00048",
            Self::MYC00049 => "MYC00049",
            Self::MYC00050 => "MYC00050",
            Self::MYC00051 => "MYC00051",
            Self::MYC00052 => "MYC00052",
            Self::MYC00053 => "MYC00053",
            Self::MYC00054 => "MYC00054",
            Self::MYC00055 => "MYC00055",
            Self::MYC00056 => "MYC00056",
            Self::MYC00057 => "MYC00057",
            Self::MYC00058 => "MYC00058",
            Self::MYC00059 => "MYC00059",
            Self::MYC00062 => "MYC00062",
            Self::MYC00063 => "MYC00063",
            Self::MYC00064 => "MYC00064",
            Self::MYC00065 => "MYC00065",
            Self::MYC00066 => "MYC00066",
            Self::MYC00067 => "MYC00067",
            Self::MYC00068 => "MYC00068",
        }
    }

    pub fn iter() -> impl Iterator<Item = NativeErrorCodes> {
        all::<NativeErrorCodes>()
    }

    pub fn as_doc(&self) -> Result<ErrorCode, MappedErrors> {
        match self {
            Self::MYC00001 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                1,
                "Database Client Unavailable error".to_string(),
                true,
            )?.with_details("Database Client error. Could not fetch client.".to_string())),
            Self::MYC00002 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                2,
                "User already registered in Mycelium".to_string(),
                true,
            )?.with_details("When a manager account try to register a new account and the account owner already exists this error should be returned.".to_string())),
            Self::MYC00003 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                3,
                "Account already registered in Mycelium".to_string(),
                true,
            )?.with_details("When a manager account try to register a new account and the account already exists this error should be returned.".to_string())),
            Self::MYC00004 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                4,
                "Could not check profile verbose status".to_string(),
                true,
            )?.with_details("This error should be dispatched when use-cases could not access the account verbose-status during validations.".to_string())),
            Self::MYC00005 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                5,
                "Action restricted to active users".to_string(),
                true,
            )?.with_details("Indicates that the desired action should only be performed by active users.".to_string())),
            Self::MYC00006 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                6,
                "Action restricted to manager users".to_string(),
                true,
            )?.with_details("Indicates that the action requires manager privileges.".to_string())),
            Self::MYC00007 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                7,
                "Updating action failed".to_string(),
                true,
            )?.with_details("Action dispatched when an update action was preceded by unknown error.".to_string())),
            Self::MYC00008 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                8,
                "Token not found or expired".to_string(),
                true,
            )?.with_details("Indicates that the token was not found or has expired.".to_string())),
            Self::MYC00009 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                9,
                "User not found".to_string(),
                true,
            )?.with_details("Indicates that the user was not found.".to_string())),
            Self::MYC00010 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                10,
                "Unable to notify user".to_string(),
                true,
            )?.with_details("Indicates that the system was unable to notify the user, but the action was successful.".to_string())),
            Self::MYC00011 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                11,
                "New Password is the same as the old one".to_string(),
                true,
            )?.with_details("Indicates that the new password is the same as the old one.".to_string())),
            Self::MYC00012 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                12,
                "Unable to validate password".to_string(),
                true,
            )?.with_details("Indicates that the system was unable to validate the password.".to_string())),
            Self::MYC00013 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                13,
                "Unauthorized action".to_string(),
                true,
            )?.with_details("Indicates that the action is unauthorized.".to_string())),
            Self::MYC00014 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                14,
                "Tenant name already exists".to_string(),
                true,
            )?.with_details("Indicates that the tenant name already exists.".to_string())),
            Self::MYC00015 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                15,
                "Tenant owner already exists".to_string(),
                true,
            )?.with_details("Indicates that the tenant owner already exists.".to_string())),
            Self::MYC00016 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                16,
                "Tenant owner not found".to_string(),
                true,
            )?.with_details("Indicates that the tenant owner was not found.".to_string())),
            Self::MYC00017 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                17,
                "Guest already exists".to_string(),
                true,
            )?.with_details("Indicates that the guest already exists.".to_string())),
            Self::MYC00018 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                18,
                "Invalid user operation".to_string(),
                true,
            )?.with_details("Indicates that the user operation is invalid.".to_string())),
            Self::MYC00019 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                19,
                "Insufficient privileges".to_string(),
                true,
            )?.with_details("Indicates that the user has insufficient privileges.".to_string())),
            Self::MYC00020 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                20,
                "Possible security issue".to_string(),
                true,
            )?.with_details("The informed scope is not valid.".to_string())),
            Self::MYC00021 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                21,
                "Totp Already Enabled".to_string(),
                true,
            )?.with_details("Indicates that the user already has TOTP enabled.".to_string())),
            Self::MYC00022 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                22,
                "Totp Disabled".to_string(),
                true,
            )?.with_details("Indicates that the user does not have TOTP enabled.".to_string())),
            Self::MYC00023 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                23,
                "Totp Token invalid".to_string(),
                true,
            )?.with_details("Indicates that the TOTP token is invalid.".to_string())),
            Self::MYC00030 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                30,
                "Connection string is missing the HMAC key version (KVR).".to_string(),
                true,
            )?.with_details("Dispatched when a connection string parses but does not carry a KVR bean; the signature cannot be located without a key version.".to_string())),
            Self::MYC00031 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                31,
                "Connection string references an unknown HMAC key version.".to_string(),
                true,
            )?.with_details("Dispatched when the KVR bean points to a version that is not listed in the configured HMAC key set (key retired or never provisioned).".to_string())),
            Self::MYC00032 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                32,
                "Connection string signature mismatch.".to_string(),
                true,
            )?.with_details("Dispatched when HMAC verification fails: the stored SIG does not match the recomputed signature under the version-selected HMAC key.".to_string())),
            Self::MYC00033 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                33,
                "Scoped connection string not allowed on this surface.".to_string(),
                true,
            )?.with_details("Dispatched when a connection string carrying a scope (SCP bean, e.g. a notification string) is presented to a routed, REST or RPC surface that accepts only general connection strings.".to_string())),
            Self::MYC00034 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                34,
                "Connection string lacks the notification scope.".to_string(),
                true,
            )?.with_details("Dispatched when a general connection string, or one without the notify:email scope, is presented to the notification send endpoint.".to_string())),
            Self::MYC00035 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                35,
                "Invalid notification connection string request.".to_string(),
                true,
            )?.with_details("Dispatched when the requested expiration is not positive or exceeds the configured maximum, or when the service recipient policy is tenantMembers and no tenant was informed.".to_string())),
            Self::MYC00036 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                36,
                "Service notifications not enabled.".to_string(),
                true,
            )?.with_details("Dispatched when the target service has no notifications block, or it was disabled after the connection string was issued.".to_string())),
            Self::MYC00037 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                37,
                "Notification issuer not allowed.".to_string(),
                true,
            )?.with_details("Dispatched when the issuer lacks the service issuerRoles, or the tenant is not listed in the service issuerTenants, at issuance or at send time.".to_string())),
            Self::MYC00038 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                38,
                "Invalid notification content.".to_string(),
                true,
            )?.with_details("Dispatched when the template is not declared or not found, a variable is missing or invalid, or the recipient count is out of range.".to_string())),
            Self::MYC00039 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                39,
                "Notification recipient not allowed.".to_string(),
                true,
            )?.with_details("Dispatched when a recipient violates the service recipient policy.".to_string())),
            Self::MYC00040 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                40,
                "Notification quota exceeded.".to_string(),
                true,
            )?.with_details("Dispatched when the service exceeded its hourly notification quota.".to_string())),
            Self::MYC00041 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                41,
                "Downstream profile signing could not be prepared.".to_string(),
                true,
            )?.with_details("Dispatched at boot when an Ed25519 profile signing key cannot be derived from a configured connection-string HMAC secret (`core.accountLifeCycle.hmacSecrets`), or when a derived key fails its self-test. The gateway refuses to start.".to_string())),
            Self::MYC00042 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                42,
                "Downstream profile signature could not be issued.".to_string(),
                true,
            )?.with_details("Dispatched when the gateway fails to produce the `x-mycelium-profile-signature` header for a request. The request is not forwarded to the downstream service.".to_string())),
            Self::MYC00043 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                43,
                "Invalid downstream profile signature verification configuration.".to_string(),
                true,
            )?.with_details("Dispatched by a Rust downstream service (`GatewayProfileData`) when `MYCELIUM_JWKS_URL`, `MYCELIUM_JWKS_ALLOW_INSECURE_HTTP`, `MYC_PROFILE_SIGNATURE_TOLERANCE_SECONDS` or `MYC_PROFILE_SIGNATURE_AUDIENCE` is invalid, when the audience is missing while `MYCELIUM_JWKS_URL` is set, or when the gateway profile JWKS is unsafe or malformed. Requests fail closed instead of skipping verification.".to_string())),
            Self::MYC00044 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                44,
                "TOTP is required for this account.".to_string(),
                true,
            )?.with_details("Dispatched when a user whose account type is listed in `[auth.totp] requiredFor` tries to disable TOTP, or tries to log in through Telegram (which has no TOTP step). The account must keep a verified TOTP; a staff member can reset it instead.".to_string())),
            Self::MYC00045 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                45,
                "Invalid guest flag.".to_string(),
                true,
            )?.with_details("Dispatched when a permit or deny flag sent for a guest of a subscription account does not match `^[a-z0-9][a-z0-9._:-]{0,63}$` (lowercase letters, digits, `.`, `_`, `:`, `-`; starting with a letter or digit; at most 64 characters). The message names the first invalid flag; nothing is stored.".to_string())),
            Self::MYC00046 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                46,
                "Rate limit exceeded.".to_string(),
                true,
            )?.with_details("Dispatched by the gateway router when a caller exceeds a route, service, default, max or perClientIp rate limit. Returned with HTTP 429 and a `Retry-After` header (seconds, rounded up, never 0) plus the `RateLimit*` headers when `api.rateLimit.headers` is `draft`.".to_string())),
            Self::MYC00047 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                47,
                "Rate limit backend unavailable.".to_string(),
                true,
            )?.with_details("Dispatched when `api.rateLimit.failureMode` is `closed` and the rate limit storage cannot answer in time. The request is not forwarded. Returned with HTTP 503.".to_string())),
            Self::MYC00048 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                48,
                "Invalid guest flags change.".to_string(),
                true,
            )?.with_details("Dispatched when a guest flag update mixes the replacing lists (`permitFlags`, `denyFlags`) with the partial lists (`addPermitFlags`, `removePermitFlags`, `addDenyFlags`, `removeDenyFlags`), names the same flag in the add and the remove list of one kind, sends more than 256 items in one list, or sends a flag to remove that is empty or longer than 256 characters. Nothing is read or stored.".to_string())),
            Self::MYC00049 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                49,
                "Guest flags changed since they were read.".to_string(),
                true,
            )?.with_details("Dispatched when a guest flag update sends `ifMatch` (or, on REST, an `If-Match` header) that differs from the `flagsEtag` of the guest's current permit and deny lists: the lists changed since the caller read them. The comparison runs under the same row lock as the write, and nothing is written. Read the flags again and retry. Returned with HTTP 412 (JSON-RPC 409).".to_string())),
            Self::MYC00050 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                50,
                "Telegram identity already linked.".to_string(),
                true,
            )?.with_details("Dispatched when a Telegram identity link is refused because the account already has a Telegram identity, or because the Telegram id is already linked to another account. Nothing is written. Returned with HTTP 409 (JSON-RPC 409).".to_string())),
            Self::MYC00051 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                51,
                "Telegram identity not linked.".to_string(),
                true,
            )?.with_details("Dispatched when a Telegram identity unlink is requested for an account that has no Telegram identity. Nothing is changed. Returned with HTTP 404 (JSON-RPC -32602).".to_string())),
            Self::MYC00052 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                52,
                "Secret token must be a literal value.".to_string(),
                true,
            )?.with_details("Dispatched when a webhook secret sent through the API has an environment or Vault reference as its token instead of a literal value. Nothing is stored. A stored webhook secret with such a token is refused at dispatch: that webhook is not called. Returned with HTTP 400 (JSON-RPC -32602).".to_string())),
            Self::MYC00053 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                53,
                "Address already on this account.".to_string(),
                true,
            )?.with_details("Dispatched when a user asks to add an email address that is already one of the addresses of their own account. No code is sent. Returned with HTTP 409 (JSON-RPC 409).".to_string())),
            Self::MYC00054 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                54,
                "Account address limit reached.".to_string(),
                true,
            )?.with_details("Dispatched when a user asks to add an email address to an account that already has the maximum number of addresses (10, the principal included). No code is sent. Returned with HTTP 409 (JSON-RPC 409).".to_string())),
            Self::MYC00055 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                55,
                "Invalid account email code.".to_string(),
                true,
            )?.with_details("Dispatched when confirming an address addition with a code that is wrong, expired, already used or out of attempts, or when the address is not available. Nothing is added. Returned with HTTP 400 (JSON-RPC -32602).".to_string())),
            Self::MYC00056 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                56,
                "The principal address cannot be removed.".to_string(),
                true,
            )?.with_details("Dispatched when a user asks to remove the principal address of their account. Make another address the principal first. Returned with HTTP 409 (JSON-RPC 409).".to_string())),
            Self::MYC00057 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                57,
                "The address of the current session cannot be removed.".to_string(),
                true,
            )?.with_details("Dispatched when a user asks to remove the address they signed in with. Sign in with another address of the account first. Returned with HTTP 409 (JSON-RPC 409).".to_string())),
            Self::MYC00058 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                58,
                "The address owns a tenant.".to_string(),
                true,
            )?.with_details("Dispatched when a user asks to remove an address of their account that owns a tenant. Transfer the tenant ownership first. Returned with HTTP 409 (JSON-RPC 409).".to_string())),
            Self::MYC00059 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                59,
                "Too many address verification codes requested.".to_string(),
                true,
            )?.with_details("Dispatched when a code for the same account and address was requested less than 60 seconds ago, 5 wrong codes were already entered against the unexpired codes of that account and address, the account already has 5 unexpired codes, or the address already has, over every account, 20 unexpired codes or 20 wrong codes entered against its unexpired codes. Replaced codes count until they expire. No code is sent; retry later. Returned with HTTP 429 (JSON-RPC 429).".to_string())),
            Self::MYC00062 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                62,
                "Request body is not valid JSON.".to_string(),
                true,
            )?.with_details("Dispatched by a `jsonRpc` route when the body cannot be parsed. Returned with HTTP 400 (JSON-RPC -32700).".to_string())),
            Self::MYC00063 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                63,
                "Invalid JSON-RPC request.".to_string(),
                true,
            )?.with_details("Dispatched by a `jsonRpc` route when the body is not an accepted envelope, is too large or too slow, or has the wrong content type or encoding. Returned with HTTP 400, 408, 413 or 415 (JSON-RPC -32600).".to_string())),
            Self::MYC00064 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                64,
                "JSON-RPC method not found.".to_string(),
                true,
            )?.with_details("Dispatched by a `jsonRpc` route when no rule matches the method. Returned with HTTP 404 (JSON-RPC -32601).".to_string())),
            Self::MYC00065 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                65,
                "Authentication required.".to_string(),
                true,
            )?.with_details("Dispatched by a `jsonRpc` route when the method needs a valid login. Returned with HTTP 401 (JSON-RPC -32001).".to_string())),
            Self::MYC00066 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                66,
                "Permission denied.".to_string(),
                true,
            )?.with_details("Dispatched by a `jsonRpc` route when the caller may not call the method. Returned with HTTP 403 (JSON-RPC -32003).".to_string())),
            Self::MYC00067 => Ok(ErrorCode::new_external_error(
                "MYC".to_string(),
                67,
                "Rejected with the batch.".to_string(),
                true,
            )?.with_details("Dispatched by a `jsonRpc` route for a call that was not forwarded because another call of its batch was refused (JSON-RPC -32005).".to_string())),
            Self::MYC00068 => Ok(ErrorCode::new_internal_error(
                "MYC".to_string(),
                68,
                "Internal error.".to_string(),
                true,
            )?.with_details("Dispatched by a `jsonRpc` route when the gateway fails or the service is unreachable. Returned with HTTP 500 or 502 (JSON-RPC -32603).".to_string())),
        }
    }

    /// Get the error code options.
    ///
    /// This method will check if all entries in the enum are in the correct.
    /// Case yes, it will return a hashmap with the native enums codes as keys
    /// and the error code as values.
    ///
    /// This method should be used during the initialization of the application.
    ///
    pub fn to_error_codes(
    ) -> Result<HashMap<NativeErrorCodes, ErrorCode>, MappedErrors> {
        Self::self_validate()?;

        let mut error_code_sources =
            HashMap::<NativeErrorCodes, ErrorCode>::new();

        for item in Self::iter() {
            let mut error_code = item.as_doc()?;

            if let Some(details) = error_code.details.to_owned() {
                error_code = error_code.with_details(details.to_string());
            }

            error_code_sources.insert(item.to_owned(), error_code.to_owned());
        }

        Ok(error_code_sources)
    }

    /// Create a vector with all the error code options.
    fn to_vec() -> Vec<Self> {
        all::<NativeErrorCodes>().collect::<Vec<_>>()
    }

    /// Validate the format of the enum
    ///
    /// This method will panic if the enum format is invalid. This is done to
    /// ensure that the enum is always in the correct format. This is a private
    /// method that is only used internally during tests.
    fn self_validate() -> Result<Regex, MappedErrors> {
        let pattern = Self::get_self_validation_pattern();
        let error_codes = Self::to_vec();

        for error_code in error_codes {
            let error_item = &error_code.to_string();

            if !pattern.is_match(error_item) {
                return execution_err(
                    "Invalid native error code enum format.".to_string(),
                )
                .as_error();
            }
        }

        Ok(pattern)
    }

    /// Get the regex pattern for the enum format validation.
    fn get_self_validation_pattern() -> Regex {
        Regex::new(r"^([A-Z]{2,4})([0-9]+)$").unwrap()
    }
}

impl Display for NativeErrorCodes {
    fn fmt(&self, f: &mut Formatter) -> FmtResult {
        write!(f, "{:?}", self)
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_validate_native_error_code_enum_format() {
        let pattern = NativeErrorCodes::get_self_validation_pattern();

        let error_codes = NativeErrorCodes::to_vec();

        for error_code in error_codes {
            let error_item = &error_code.to_string();

            assert!(pattern.is_match(error_item));
        }
    }

    #[test]
    fn should_fail_to_validate_native_error_code_enum_format() {
        let pattern = NativeErrorCodes::get_self_validation_pattern();

        let error_codes = NativeErrorCodes::to_vec();

        for error_code in error_codes {
            let error_item = &error_code.to_string();

            assert!(pattern.is_match(error_item));
        }
    }

    #[test]
    fn should_get_native_error_code_parts() {
        let error_code = NativeErrorCodes::MYC00001;
        let (prefix, code) = error_code.parts();

        assert_eq!(prefix, "MYC");
        assert_eq!(code, 1);
    }

    #[test]
    fn should_fail_to_get_native_error_code_parts() {
        let error_code = NativeErrorCodes::MYC00001;
        let (prefix, code) = error_code.parts();

        assert_eq!(prefix, "MYC");
        assert_ne!(code, 2);
    }

    #[test]
    fn test_self_validate() {
        let pattern = NativeErrorCodes::self_validate().unwrap();

        let error_codes = NativeErrorCodes::to_vec();

        for error_code in error_codes {
            let error_item = &error_code.to_string();

            assert!(pattern.is_match(error_item));
        }
    }
}

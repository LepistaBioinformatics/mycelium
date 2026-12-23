use schemars::JsonSchema;
use serde::Deserialize;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Accounts (create default account, update own account name, delete my account)
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateDefaultAccountParams {
    #[schemars(description = "Account name")]
    pub name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOwnAccountNameParams {
    #[schemars(
        description = "Account ID (must match the authenticated user's account)"
    )]
    pub account_id: Uuid,
    #[schemars(description = "New account name")]
    pub name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteMyAccountParams {
    #[schemars(
        description = "Account ID (must match the authenticated user's account)"
    )]
    pub account_id: Uuid,
}

// ---------------------------------------------------------------------------
// Guests (accept invitation)
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AcceptInvitationParams {
    #[schemars(description = "Account ID the user is invited to")]
    pub account_id: Uuid,
    #[schemars(description = "Guest role unique name")]
    pub guest_role_name: String,
    #[schemars(description = "Permission to grant: 0 = Read, 1 = Write")]
    pub permission: i32,
}

// ---------------------------------------------------------------------------
// Meta (account metadata: create, update, delete)
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateAccountMetaParams {
    #[schemars(
        description = "Meta key (e.g. phone_number, telegram_user, locale, custom:key)"
    )]
    pub key: String,
    #[schemars(description = "Meta value")]
    pub value: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccountMetaParams {
    #[schemars(description = "Meta key")]
    pub key: String,
    #[schemars(description = "Meta value")]
    pub value: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAccountMetaParams {
    #[schemars(description = "Meta key")]
    pub key: String,
}

// ---------------------------------------------------------------------------
// Profile (fetch my profile)
// ---------------------------------------------------------------------------

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FetchMyProfileParams {
    #[schemars(
        description = "If true (default), expand licensed resources and tenants ownership as URL strings"
    )]
    pub with_url: Option<bool>,
}

// ---------------------------------------------------------------------------
// Tenants (fetch tenant public info)
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FetchTenantPublicInfoParams {
    #[schemars(description = "Tenant ID")]
    pub tenant_id: Uuid,
}

// ---------------------------------------------------------------------------
// Tokens (create connection string, list my connection strings)
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleParam {
    pub name: String,
    #[schemars(description = "0 = Read, 1 = Write")]
    pub permission: Option<i32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateConnectionStringParams {
    #[schemars(description = "Token name")]
    pub name: String,
    #[schemars(description = "Expiration time in seconds")]
    pub expiration: i64,
    #[schemars(description = "Optional tenant ID to scope the token")]
    pub tenant_id: Option<Uuid>,
    #[schemars(description = "Optional service account ID to scope the token")]
    pub service_account_id: Option<Uuid>,
    #[schemars(description = "Optional roles to scope the token")]
    pub roles: Option<Vec<RoleParam>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateNotificationConnectionStringParams {
    #[schemars(description = "Token name")]
    pub name: String,
    #[schemars(
        description = "Expiration time in seconds. Must be positive and not above the instance maxConnectionStringTtlInDays"
    )]
    #[schemars(range(min = 1))]
    pub expiration: i64,
    #[schemars(
        description = "Tenant the string is bound to. Required when the service recipientPolicy is tenantMembers"
    )]
    pub tenant_id: Option<Uuid>,
    #[schemars(
        description = "senderTag of the service allowed to send emails with this string"
    )]
    pub sender_tag: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevokeConnectionStringParams {
    #[schemars(description = "Token ID to revoke (set expiration to now)")]
    pub token_id: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteConnectionStringParams {
    #[schemars(description = "Token ID to permanently delete")]
    pub token_id: u32,
}

// ---------------------------------------------------------------------------
// Users (create default user, token activation, TOTP)
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateDefaultUserParams {
    pub email: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TotpStartActivationParams {
    #[schemars(description = "If true, return QR code URL")]
    pub qr_code: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TotpFinishActivationParams {
    pub token: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TotpDisableParams {
    pub token: String,
}

/// The caller's own login events; there is no user parameter
#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListLoginActivityParams {
    #[schemars(description = "Page number, starting at 1 (default 1)")]
    #[schemars(range(min = 1))]
    pub page: Option<i32>,

    #[schemars(description = "Events per page (default 10, at most 100)")]
    #[schemars(range(min = 0))]
    pub page_size: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_params_parse_from_camel_case() {
        let tenant_id = Uuid::new_v4();
        let params: CreateNotificationConnectionStringParams =
            serde_json::from_value(serde_json::json!({
                "name": "token",
                "expiration": 3600,
                "tenantId": tenant_id,
                "senderTag": "service-01",
            }))
            .unwrap();

        assert_eq!(params.name, "token");
        assert_eq!(params.expiration, 3600);
        assert_eq!(params.tenant_id, Some(tenant_id));
        assert_eq!(params.sender_tag, "service-01");
    }

    #[test]
    fn notification_params_reject_general_token_fields() {
        let result = serde_json::from_value::<
            CreateNotificationConnectionStringParams,
        >(serde_json::json!({
            "name": "token",
            "expiration": 3600,
            "senderTag": "service-01",
            "roles": [{ "name": "admin" }],
        }));

        assert!(result.is_err());
    }

    #[test]
    fn login_activity_params_parse_page_and_page_size() {
        let params: ListLoginActivityParams =
            serde_json::from_value(serde_json::json!({
                "page": 2,
                "pageSize": 25,
            }))
            .unwrap();

        assert_eq!(params.page, Some(2));
        assert_eq!(params.page_size, Some(25));
    }

    #[test]
    fn login_activity_params_reject_a_user_parameter() {
        for field in ["userId", "email"] {
            let result = serde_json::from_value::<ListLoginActivityParams>(
                serde_json::json!({ field: "user-01@example.com" }),
            );

            assert!(result.is_err(), "{field}");
        }
    }
}

// ---------------------------------------------------------------------------
// Telegram
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LinkTelegramParams {
    #[schemars(description = "Tenant whose Telegram bot signed the initData")]
    pub tenant_id: Uuid,
    #[schemars(description = "Raw Telegram Mini App initData string")]
    pub init_data: String,
}

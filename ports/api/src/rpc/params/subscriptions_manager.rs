use myc_core::domain::dtos::email::Email;
use mycelium_base::utils::errors::MappedErrors;
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::HashMap;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Accounts
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateSubscriptionAccountParams {
    #[schemars(description = "Tenant ID")]
    pub tenant_id: Uuid,
    #[schemars(description = "Account name")]
    pub name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoleAssociatedAccountParams {
    #[schemars(description = "Tenant ID")]
    pub tenant_id: Uuid,
    pub account_name: String,
    pub role_name: String,
    pub role_description: String,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListAccountsByTypeParams {
    #[schemars(
        description = "Optional tenant ID (required for Subscription, TenantManager, RoleAssociated)"
    )]
    pub tenant_id: Option<Uuid>,
    pub term: Option<String>,
    pub tag_value: Option<String>,
    #[schemars(
        description = "Account type: Staff, Manager, User, Subscription, TenantManager, ActorAssociated, RoleAssociated"
    )]
    pub account_type: Option<String>,
    pub is_owner_active: Option<bool>,
    #[schemars(
        description = "Status: unverified, verified, inactive, archived, deleted"
    )]
    pub status: Option<String>,
    #[schemars(
        description = "Actor for ActorAssociated: gatewayManager, guestsManager, systemManager"
    )]
    pub actor: Option<String>,
    #[schemars(description = "For RoleAssociated")]
    pub role_name: Option<String>,
    pub read_role_id: Option<Uuid>,
    pub write_role_id: Option<Uuid>,
    pub page_size: Option<i32>,
    pub skip: Option<i32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GetAccountDetailsParams {
    pub tenant_id: Option<Uuid>,
    pub account_id: Uuid,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccountNameAndFlagsParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub name: Option<String>,
    pub is_active: Option<bool>,
    pub is_checked: Option<bool>,
    pub is_archived: Option<bool>,
    pub is_system_account: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PropagateSubscriptionAccountParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
}

// ---------------------------------------------------------------------------
// Guests
// ---------------------------------------------------------------------------

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListLicensedAccountsOfEmailParams {
    pub tenant_id: Uuid,
    pub email: String,
    #[schemars(
        description = "Optional roles filter (array of { name, permission? })"
    )]
    pub roles: Option<Vec<RoleParam>>,
    pub was_verified: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleParam {
    pub name: String,
    #[schemars(description = "0 = Read, 1 = Write")]
    pub permission: Option<i32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestUserToSubscriptionAccountParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub role_id: Uuid,
    pub email: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFlagsFromSubscriptionAccountParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub role_id: Uuid,
    #[schemars(
        description = "Email of the guest to update; required when several guests share the role on the account"
    )]
    pub email: Option<String>,
    pub permit_flags: Option<Vec<String>>,
    pub deny_flags: Option<Vec<String>>,
}

impl UpdateFlagsFromSubscriptionAccountParams {
    /// The guest email, parsed when given
    pub fn guest_email(&self) -> Result<Option<Email>, MappedErrors> {
        self.email.to_owned().map(Email::from_string).transpose()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevokeUserGuestToSubscriptionAccountParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub role_id: Uuid,
    pub email: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListGuestOnSubscriptionAccountParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub page_size: Option<i32>,
    pub skip: Option<i32>,
}

// ---------------------------------------------------------------------------
// Guest roles
// ---------------------------------------------------------------------------

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionsManagerListGuestRolesParams {
    pub tenant_id: Option<Uuid>,
    pub name: Option<String>,
    pub slug: Option<String>,
    pub system: Option<bool>,
    pub page_size: Option<i32>,
    pub skip: Option<i32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionsManagerFetchGuestRoleDetailsParams {
    pub tenant_id: Option<Uuid>,
    pub id: Uuid,
}

// ---------------------------------------------------------------------------
// Tags
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegisterTagParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub value: String,
    pub meta: Option<HashMap<String, String>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTagParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub tag_id: Uuid,
    pub value: String,
    pub meta: Option<HashMap<String, String>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteTagParams {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub tag_id: Uuid,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update_flags_params(
        email: Option<&str>,
    ) -> UpdateFlagsFromSubscriptionAccountParams {
        let mut value = serde_json::json!({
            "tenantId": Uuid::new_v4(),
            "accountId": Uuid::new_v4(),
            "roleId": Uuid::new_v4(),
            "permitFlags": ["feature-01"],
        });

        if let Some(email) = email {
            value["email"] = serde_json::json!(email);
        }

        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn update_flags_params_parse_without_email() {
        let params = update_flags_params(None);

        assert!(params.email.is_none());
        assert!(params.guest_email().unwrap().is_none());
        assert_eq!(params.permit_flags, Some(vec!["feature-01".to_string()]));
        assert!(params.deny_flags.is_none());
    }

    #[test]
    fn update_flags_params_parse_with_email() {
        let params = update_flags_params(Some("guest-01@example.com"));

        let email = params.guest_email().unwrap().unwrap();
        assert_eq!(email.email(), "guest-01@example.com");
    }

    #[test]
    fn update_flags_params_refuse_an_invalid_email() {
        let params = update_flags_params(Some("not-an-email"));

        assert!(params.guest_email().is_err());
    }
}

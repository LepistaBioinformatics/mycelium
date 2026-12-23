use myc_core::domain::dtos::{
    email::Email,
    guest_flags_change_request::{
        GuestFlagsChangeRequest, RequestedGuestFlags,
    },
};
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
    #[schemars(range(min = 0))]
    pub page_size: Option<i32>,
    #[schemars(range(min = 0))]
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
    #[schemars(
        description = "Permit flags replacing the current ones; cannot be combined with the partial lists"
    )]
    pub permit_flags: Option<Vec<String>>,
    #[schemars(
        description = "Deny flags replacing the current ones; cannot be combined with the partial lists"
    )]
    pub deny_flags: Option<Vec<String>>,
    #[schemars(
        description = "Permit flags to add to the current ones",
        length(max = 256)
    )]
    pub add_permit_flags: Option<Vec<String>>,
    #[schemars(
        description = "Permit flags to remove from the current ones; absent flags are ignored",
        length(max = 256)
    )]
    pub remove_permit_flags: Option<Vec<String>>,
    #[schemars(
        description = "Deny flags to add to the current ones",
        length(max = 256)
    )]
    pub add_deny_flags: Option<Vec<String>>,
    #[schemars(
        description = "Deny flags to remove from the current ones; absent flags are ignored",
        length(max = 256)
    )]
    pub remove_deny_flags: Option<Vec<String>>,
    #[schemars(
        description = "The flagsEtag read with the guest (from listGuestOnSubscriptionAccount or a previous update); the change applies only while the guest's current lists still have it, otherwise it is refused with MYC00049 and nothing is written. Optional, with either form"
    )]
    pub if_match: Option<String>,
}

impl UpdateFlagsFromSubscriptionAccountParams {
    /// The guest email, parsed when given
    pub fn guest_email(&self) -> Result<Option<Email>, MappedErrors> {
        self.email.to_owned().map(Email::from_string).transpose()
    }

    /// The replacing and partial lists, as sent
    pub fn flags_change_request(&self) -> GuestFlagsChangeRequest {
        GuestFlagsChangeRequest {
            replace: RequestedGuestFlags {
                permit: self.permit_flags.to_owned(),
                deny: self.deny_flags.to_owned(),
            },
            add: RequestedGuestFlags {
                permit: self.add_permit_flags.to_owned(),
                deny: self.add_deny_flags.to_owned(),
            },
            remove: RequestedGuestFlags {
                permit: self.remove_permit_flags.to_owned(),
                deny: self.remove_deny_flags.to_owned(),
            },
            if_match: self.if_match.to_owned(),
        }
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
    #[schemars(range(min = 0))]
    pub page_size: Option<i32>,
    #[schemars(range(min = 0))]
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
    #[schemars(range(min = 0))]
    pub page_size: Option<i32>,
    #[schemars(range(min = 0))]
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

    fn update_flags_params_of(
        flags: serde_json::Value,
    ) -> UpdateFlagsFromSubscriptionAccountParams {
        let mut value = serde_json::json!({
            "tenantId": Uuid::new_v4(),
            "accountId": Uuid::new_v4(),
            "roleId": Uuid::new_v4(),
        });

        for (key, list) in flags.as_object().unwrap() {
            value[key] = list.to_owned();
        }

        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn update_flags_params_parse_the_partial_lists() {
        let params = update_flags_params_of(serde_json::json!({
            "addPermitFlags": ["feature-01"],
            "removePermitFlags": ["feature-02"],
            "addDenyFlags": ["feature-03"],
            "removeDenyFlags": ["feature-04"],
        }));

        let request = params.flags_change_request();

        assert!(request.is_partial());
        assert_eq!(request.replace, RequestedGuestFlags::default());
        assert_eq!(request.add.permit, Some(vec!["feature-01".to_string()]));
        assert_eq!(request.remove.permit, Some(vec!["feature-02".to_string()]));
        assert_eq!(request.add.deny, Some(vec!["feature-03".to_string()]));
        assert_eq!(request.remove.deny, Some(vec!["feature-04".to_string()]));
    }

    #[test]
    fn update_flags_params_keep_absent_and_empty_lists_apart() {
        let params = update_flags_params_of(serde_json::json!({
            "addPermitFlags": [],
        }));

        let request = params.flags_change_request();

        assert_eq!(request.add.permit, Some(vec![]));
        assert!(request.add.deny.is_none());
        assert!(request.remove.permit.is_none());
        assert!(request.remove.deny.is_none());
        assert!(request.is_partial());
    }

    #[test]
    fn update_flags_params_build_a_replacing_request() {
        let params = update_flags_params(None);

        let request = params.flags_change_request();

        assert!(!request.is_partial());
        assert_eq!(
            request,
            GuestFlagsChangeRequest::replacing(
                Some(vec!["feature-01".to_string()]),
                None
            )
        );
    }

    #[test]
    fn update_flags_params_carry_if_match() {
        let params = update_flags_params_of(serde_json::json!({
            "permitFlags": ["feature-01"],
            "ifMatch": "etag-01",
        }));

        let request = params.flags_change_request();

        assert_eq!(request.if_match, Some("etag-01".to_string()));
        assert!(!request.is_partial());
    }

    #[test]
    fn update_flags_params_without_if_match_have_no_precondition() {
        let request = update_flags_params(None).flags_change_request();

        assert!(request.if_match.is_none());
    }
}

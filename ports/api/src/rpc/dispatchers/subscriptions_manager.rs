//! Dispatcher JSON-RPC para o escopo subscriptionsManager (accounts, guests, guestRoles, tags).

use super::super::{
    errors::{invalid_params, mapped_errors_to_jsonrpc_error, params_required},
    method_names,
    params::{
        CreateRoleAssociatedAccountParams, CreateSubscriptionAccountParams,
        DeleteTagParams, GetAccountDetailsParams,
        GuestUserToSubscriptionAccountParams, ListAccountsByTypeParams,
        ListGuestOnSubscriptionAccountParams,
        ListLicensedAccountsOfEmailParams, PropagateSubscriptionAccountParams,
        RegisterTagParams, RevokeUserGuestToSubscriptionAccountParams,
        SubscriptionsManagerFetchGuestRoleDetailsParams,
        SubscriptionsManagerListGuestRolesParams,
        UpdateAccountNameAndFlagsParams,
        UpdateFlagsFromSubscriptionAccountParams, UpdateTagParams,
    },
    response_kind::{
        delete_response_kind_to_result, fetch_many_response_kind_to_result,
        fetch_response_kind_to_result, get_or_create_response_kind_to_result,
        updating_response_kind_to_result,
    },
    types::{self, JsonRpcError},
};
use crate::affected_profiles::AffectedProfiles;
use crate::dtos::MyceliumProfileData;
use crate::profile_cache::ProfileCacheEviction;

use crate::models::active_backend_modules::SqlAppModule;
use actix_web::web;
use myc_core::{
    domain::{
        actors::SystemActor,
        dtos::{
            account::VerboseStatus, account_type::AccountType, email::Email,
            guest_role::Permission,
            guest_user_on_account_with_flags_etag::GuestUserOnAccountWithFlagsEtag,
            security_group::PermissionedRole, tag::Tag,
        },
    },
    models::AccountLifeCycle,
    use_cases::role_scoped::subscriptions_manager::{
        account::{
            create_role_associated_account, create_subscription_account,
            get_account_details, list_accounts_by_type,
            propagate_existing_subscription_account,
            update_account_name_and_flags,
        },
        guest::{
            guest_user_to_subscription_account,
            list_guest_on_subscription_account,
            list_licensed_accounts_of_email,
            revoke_user_guest_to_subscription_account,
            update_flags_from_subscription_account,
        },
        guest_role::{fetch_guest_role_details, list_guest_roles},
        tag::{delete_tag, register_tag, update_tag},
    },
};
use shaku::HasComponent;
use std::str::FromStr;
use uuid::Uuid;

fn parse_actor(s: &str) -> Result<SystemActor, JsonRpcError> {
    let kebab = match s {
        "gatewayManager" => "gateway-manager",
        "guestsManager" => "guests-manager",
        "systemManager" => "system-manager",
        other => other,
    };
    SystemActor::from_str(kebab)
        .map_err(|_| invalid_params(format!("Unknown actor: {}", s)))
}

fn parse_account_type_from_params(
    p: &ListAccountsByTypeParams,
) -> Result<Option<AccountType>, JsonRpcError> {
    let s = match &p.account_type {
        None => return Ok(None),
        Some(x) => x.as_str(),
    };
    let tenant_id = p.tenant_id;
    let actor_str = p.actor.as_deref();
    let role_name = p.role_name.as_deref().unwrap_or("").to_string();
    let read_role_id = p.read_role_id.unwrap_or(Uuid::nil());
    let write_role_id = p.write_role_id.unwrap_or(Uuid::nil());

    let account_type = match s {
        "Staff" | "staff" => AccountType::Staff,
        "Manager" | "manager" => AccountType::Manager,
        "User" | "user" => AccountType::User,
        "Subscription" | "subscription" => {
            let tid = tenant_id.ok_or_else(|| {
                invalid_params("tenant_id required for Subscription")
            })?;
            AccountType::Subscription { tenant_id: tid }
        }
        "TenantManager" | "tenantManager" | "tenant_manager" => {
            let tid = tenant_id.ok_or_else(|| {
                invalid_params("tenant_id required for TenantManager")
            })?;
            AccountType::TenantManager { tenant_id: tid }
        }
        "ActorAssociated" | "actorAssociated" | "actor_associated" => {
            let actor = actor_str.ok_or_else(|| {
                invalid_params("actor required for ActorAssociated")
            })?;
            AccountType::ActorAssociated {
                actor: parse_actor(actor)?,
            }
        }
        "RoleAssociated" | "roleAssociated" | "role_associated" => {
            let tid = tenant_id.ok_or_else(|| {
                invalid_params("tenant_id required for RoleAssociated")
            })?;
            AccountType::RoleAssociated {
                tenant_id: tid,
                role_name,
                read_role_id,
                write_role_id,
            }
        }
        _ => {
            return Err(invalid_params(format!("Unknown account_type: {}", s)))
        }
    };
    Ok(Some(account_type))
}

fn status_to_flags(
    status: Option<&String>,
) -> Result<
    (Option<bool>, Option<bool>, Option<bool>, Option<bool>),
    JsonRpcError,
> {
    let s = match status {
        None => return Ok((None, None, None, None)),
        Some(x) => x.as_str(),
    };
    let v = VerboseStatus::from_str(s).map_err(|_| {
        invalid_params(format!(
            "status must be one of: unverified, verified, inactive, archived, deleted"
        ))
    })?;
    let f = v.to_flags().map_err(mapped_errors_to_jsonrpc_error)?;
    Ok((f.is_active, f.is_checked, f.is_archived, f.is_deleted))
}

fn role_params_to_permissioned_roles(
    roles: Option<Vec<super::super::params::subscriptions_manager::RoleParam>>,
) -> Option<Vec<PermissionedRole>> {
    roles.map(|v| {
        v.into_iter()
            .map(|r| PermissionedRole {
                name: r.name,
                permission: r.permission.map(Permission::from_i32),
            })
            .collect()
    })
}

pub async fn dispatch_subscriptions_manager(
    profile: &MyceliumProfileData,
    app_module: &web::Data<SqlAppModule>,
    eviction: Option<&ProfileCacheEviction>,
    life_cycle_settings: Option<&web::Data<AccountLifeCycle>>,
    method: &str,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, JsonRpcError> {
    match method {
        method_names::SUBSCRIPTIONS_MANAGER_ACCOUNTS_CREATE_SUBSCRIPTION_ACCOUNT => {
            let p: CreateSubscriptionAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let account = create_subscription_account(
                profile.to_profile(),
                p.tenant_id,
                p.name,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            serde_json::to_value(account).map_err(|e| JsonRpcError {
                code: types::codes::INTERNAL_ERROR,
                message: e.to_string(),
                data: None,
            })
        }
        method_names::SUBSCRIPTIONS_MANAGER_ACCOUNTS_CREATE_ROLE_ASSOCIATED_ACCOUNT => {
            let p: CreateRoleAssociatedAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = create_role_associated_account(
                profile.to_profile(),
                p.tenant_id,
                p.account_name,
                p.role_name,
                p.role_description,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            get_or_create_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_ACCOUNTS_LIST => {
            let p: ListAccountsByTypeParams = params
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| invalid_params(e.to_string()))?
                .unwrap_or_default();
            let account_type = parse_account_type_from_params(&p)?;
            let (is_active, is_checked, is_archived, is_deleted) =
                status_to_flags(p.status.as_ref())?;
            let result = list_accounts_by_type(
                profile.to_profile(),
                p.tenant_id,
                p.term,
                p.is_owner_active,
                is_active,
                is_checked,
                is_archived,
                is_deleted,
                account_type,
                p.tag_value,
                p.page_size,
                p.skip,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            fetch_many_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_ACCOUNTS_GET => {
            let p: GetAccountDetailsParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = get_account_details(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            fetch_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_ACCOUNTS_UPDATE_NAME_AND_FLAGS => {
            let p: UpdateAccountNameAndFlagsParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected =
                AffectedProfiles::of_account(app_module.get_ref(), p.account_id)
                    .await;
            let result = update_account_name_and_flags(
                profile.to_profile(),
                p.account_id,
                p.tenant_id,
                p.name,
                p.is_active,
                p.is_checked,
                p.is_archived,
                p.is_system_account,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            updating_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_ACCOUNTS_PROPAGATE_SUBSCRIPTION_ACCOUNT => {
            let p: PropagateSubscriptionAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let account = propagate_existing_subscription_account(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            serde_json::to_value(account).map_err(|e| JsonRpcError {
                code: types::codes::INTERNAL_ERROR,
                message: e.to_string(),
                data: None,
            })
        }
        method_names::SUBSCRIPTIONS_MANAGER_GUESTS_LIST_LICENSED_ACCOUNTS_OF_EMAIL => {
            let p: ListLicensedAccountsOfEmailParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let email =
                Email::from_string(p.email.clone()).map_err(|e| invalid_params(e.to_string()))?;
            let roles = role_params_to_permissioned_roles(p.roles);
            let result = list_licensed_accounts_of_email(
                profile.to_profile(),
                p.tenant_id,
                email,
                roles,
                p.was_verified,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            fetch_many_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_GUESTS_GUEST_USER_TO_SUBSCRIPTION_ACCOUNT => {
            let life_cycle = life_cycle_settings
                .ok_or_else(|| invalid_params("Life cycle config required"))?
                .get_ref();
            let p: GuestUserToSubscriptionAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let email =
                Email::from_string(p.email.clone()).map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_guest(p.email.clone());
            let result = guest_user_to_subscription_account(
                profile.to_profile(),
                p.tenant_id,
                email,
                p.role_id,
                p.account_id,
                life_cycle.to_owned(),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            get_or_create_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_GUESTS_UPDATE_FLAGS_FROM_SUBSCRIPTION_ACCOUNT => {
            let p: UpdateFlagsFromSubscriptionAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let guest_email =
                p.guest_email().map_err(|e| invalid_params(e.to_string()))?;
            let flags_change_request = p.flags_change_request();
            let update = update_flags_from_subscription_account(
                profile.to_profile(),
                p.tenant_id,
                p.role_id,
                p.account_id,
                guest_email,
                flags_change_request,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            if update.changed {
                let affected =
                    AffectedProfiles::of_guest_flags(update.guest_email.clone());
                affected.evict_if_registered(eviction).await;
                affected
                    .queue_federated_revocation(app_module.get_ref())
                    .await;
            }
            serde_json::to_value(GuestUserOnAccountWithFlagsEtag::from(
                update.guest,
            ))
            .map_err(|e| JsonRpcError {
                code: types::codes::INTERNAL_ERROR,
                message: e.to_string(),
                data: None,
            })
        }
        method_names::SUBSCRIPTIONS_MANAGER_GUESTS_REVOKE_USER_GUEST_TO_SUBSCRIPTION_ACCOUNT => {
            let p: RevokeUserGuestToSubscriptionAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_guest(p.email.clone());
            let result = revoke_user_guest_to_subscription_account(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                p.role_id,
                p.email,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            affected.queue_federated_revocation(app_module.get_ref()).await;
            delete_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_GUESTS_LIST_GUEST_ON_SUBSCRIPTION_ACCOUNT => {
            let p: ListGuestOnSubscriptionAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = list_guest_on_subscription_account(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                p.page_size,
                p.skip,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            fetch_many_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_GUEST_ROLES_LIST => {
            let p: SubscriptionsManagerListGuestRolesParams = params
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| invalid_params(e.to_string()))?
                .unwrap_or_default();
            let result = list_guest_roles(
                profile.to_profile(),
                p.tenant_id,
                p.name,
                p.slug,
                p.system,
                p.page_size,
                p.skip,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            fetch_many_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_GUEST_ROLES_GET => {
            let p: SubscriptionsManagerFetchGuestRoleDetailsParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = fetch_guest_role_details(
                profile.to_profile(),
                p.tenant_id,
                p.id,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            fetch_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_TAGS_CREATE => {
            let p: RegisterTagParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let meta = p.meta.unwrap_or_default();
            let result = register_tag(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                p.value,
                meta,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            get_or_create_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_TAGS_UPDATE => {
            let p: UpdateTagParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let tag = Tag {
                id: p.tag_id,
                value: p.value,
                meta: p.meta,
            };
            let result = update_tag(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                tag,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            updating_response_kind_to_result(result)
        }
        method_names::SUBSCRIPTIONS_MANAGER_TAGS_DELETE => {
            let p: DeleteTagParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = delete_tag(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                p.tag_id,
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            delete_response_kind_to_result(result)
        }
        _ => Err(JsonRpcError {
            code: types::codes::METHOD_NOT_FOUND,
            message: format!("Method not found: {}", method),
            data: None,
        }),
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::guest_flags_audit_test_doubles::{
        sql_module, StoredGuest,
    };
    use super::*;

    use myc_core::domain::dtos::{
        guest_flags_change::GuestFlags,
        guest_flags_etag::GuestFlagsEtag,
        profile::{LicensedResource, LicensedResources, Profile},
        resource_audit_log::{
            ResourceAuditEventKind, ResourceAuditResourceType,
        },
    };
    use serde_json::json;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn subscriptions_manager(
        stored: &StoredGuest,
        actor_id: Uuid,
    ) -> MyceliumProfileData {
        MyceliumProfileData::from_profile(Profile::new(
            vec![],
            actor_id,
            true,
            false,
            false,
            true,
            true,
            true,
            false,
            false,
            None,
            Some(LicensedResources::Records(vec![LicensedResource {
                acc_id: stored.account_id,
                tenant_id: stored.tenant_id,
                role_id: Uuid::new_v4(),
                acc_name: "Subscription Account".to_string(),
                sys_acc: true,
                role: SystemActor::SubscriptionsManager.str().to_string(),
                perm: Permission::Write,
                verified: true,
                permit_flags: None,
                deny_flags: None,
            }])),
            None,
        ))
    }

    async fn update_flags(
        stored: &StoredGuest,
        actor_id: Uuid,
        role_id: Uuid,
        change: serde_json::Value,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let mut params = json!({
            "tenantId": stored.tenant_id,
            "accountId": stored.account_id,
            "roleId": role_id,
            "email": "guest-01@example.com",
        });
        params
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().to_owned());

        dispatch_subscriptions_manager(
            &subscriptions_manager(stored, actor_id),
            &web::Data::new(sql_module(stored.clone())),
            None,
            None,
            method_names::SUBSCRIPTIONS_MANAGER_GUESTS_UPDATE_FLAGS_FROM_SUBSCRIPTION_ACCOUNT,
            Some(params),
        )
        .await
    }

    #[tokio::test]
    async fn a_flag_change_records_one_audit_event_with_the_diff() {
        let stored = StoredGuest::with_flags(GuestFlags {
            permit: strings(&["feature-01"]),
            deny: strings(&["feature-02"]),
        });
        let actor_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        update_flags(
            &stored,
            actor_id,
            role_id,
            json!({
                "addPermitFlags": ["feature-03"],
                "removeDenyFlags": ["feature-02"],
            }),
        )
        .await
        .unwrap();

        let events = stored.audit_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].resource_type, ResourceAuditResourceType::Account);
        assert_eq!(events[0].resource_id, stored.account_id);
        assert_eq!(events[0].tenant_id, Some(stored.tenant_id));
        assert_eq!(events[0].event, ResourceAuditEventKind::Updated);
        assert_eq!(events[0].performed_by.id, Some(actor_id));
        assert_eq!(
            events[0].metadata,
            json!({
                "action": "update_guest_flags",
                "guestUserId": stored.guest_user_id,
                "guestRoleId": role_id,
                "added": { "permit": ["feature-03"], "deny": [] },
                "removed": { "permit": [], "deny": ["feature-02"] },
            })
        );
    }

    #[tokio::test]
    async fn a_no_op_flag_update_records_no_audit_event() {
        let stored = StoredGuest::with_flags(GuestFlags {
            permit: strings(&["feature-01"]),
            deny: vec![],
        });

        update_flags(
            &stored,
            Uuid::new_v4(),
            Uuid::new_v4(),
            json!({ "addPermitFlags": ["feature-01"] }),
        )
        .await
        .unwrap();

        assert!(stored.audit_events().is_empty());
    }

    #[tokio::test]
    async fn the_update_result_carries_the_etag_of_the_new_lists() {
        let stored = StoredGuest::with_flags(GuestFlags::default());

        let result = update_flags(
            &stored,
            Uuid::new_v4(),
            Uuid::new_v4(),
            json!({ "permitFlags": ["feature-01"] }),
        )
        .await
        .unwrap();

        let expected = GuestFlagsEtag::of(&GuestFlags {
            permit: strings(&["feature-01"]),
            deny: vec![],
        });
        assert_eq!(result["permitFlags"], json!(["feature-01"]));
        assert_eq!(result["guestUserId"], json!(stored.guest_user_id));
        assert_eq!(result["flagsEtag"], json!(expected.as_str()));
    }

    #[tokio::test]
    async fn a_stale_if_match_is_a_conflict_and_records_nothing() {
        let stored = StoredGuest::with_flags(GuestFlags {
            permit: strings(&["feature-01"]),
            deny: vec![],
        });

        let error = update_flags(
            &stored,
            Uuid::new_v4(),
            Uuid::new_v4(),
            json!({ "permitFlags": ["feature-02"], "ifMatch": "stale" }),
        )
        .await
        .unwrap_err();

        assert_eq!(error.code, 409);
        assert_eq!(error.data, Some(json!({ "code": "MYC00049" })));
        assert!(stored.audit_events().is_empty());
    }

    #[tokio::test]
    async fn a_matching_if_match_applies_the_change() {
        let current = GuestFlags {
            permit: strings(&["feature-01"]),
            deny: vec![],
        };
        let stored = StoredGuest::with_flags(current.clone());

        let result = update_flags(
            &stored,
            Uuid::new_v4(),
            Uuid::new_v4(),
            json!({
                "permitFlags": ["feature-02"],
                "ifMatch": GuestFlagsEtag::of(&current).as_str(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(result["permitFlags"], json!(["feature-02"]));
        assert_eq!(stored.audit_events().len(), 1);
    }
}

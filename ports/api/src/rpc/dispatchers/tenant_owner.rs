use super::super::{
    errors::{invalid_params, mapped_errors_to_jsonrpc_error, params_required},
    method_names,
    params::{
        CreateManagementAccountParams, CreateTenantMetaParams,
        DeleteTenantManagerAccountParams, DeleteTenantMetaParams,
        GuestTenantOwnerParams, RevokeTenantOwnerParams,
        SetTelegramConfigParams, UpdateTenantArchivingStatusParams,
        UpdateTenantNameAndDescriptionParams, UpdateTenantTrashingStatusParams,
        UpdateTenantVerifyingStatusParams,
    },
    response_kind::{
        create_response_kind_to_result, delete_response_kind_to_result,
        get_or_create_response_kind_to_result,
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
        dtos::{email::Email, tenant::TenantMetaKey},
        entities::TenantRegistration,
    },
    models::AccountLifeCycle,
    use_cases::gateway::telegram::set_telegram_config,
    use_cases::role_scoped::tenant_owner::{
        create_management_account, create_tenant_meta,
        delete_tenant_manager_account, delete_tenant_meta, guest_tenant_owner,
        revoke_tenant_owner, update_tenant_archiving_status,
        update_tenant_name_and_description, update_tenant_trashing_status,
        update_tenant_verifying_status,
    },
};
use shaku::HasComponent;
use std::str::FromStr;

pub async fn dispatch_tenant_owner(
    profile: &MyceliumProfileData,
    app_module: &web::Data<SqlAppModule>,
    eviction: Option<&ProfileCacheEviction>,
    life_cycle_settings: Option<&web::Data<AccountLifeCycle>>,
    method: &str,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, JsonRpcError> {
    match method {
        method_names::TENANT_OWNER_ACCOUNTS_CREATE_MANAGEMENT_ACCOUNT => {
            let p: CreateManagementAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = create_management_account(
                profile.to_profile(),
                p.tenant_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            get_or_create_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_ACCOUNTS_DELETE_TENANT_MANAGER_ACCOUNT => {
            let p: DeleteTenantManagerAccountParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = delete_tenant_manager_account(
                profile.to_profile(),
                p.tenant_id,
                p.account_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            affected
                .queue_federated_revocation(app_module.get_ref())
                .await;
            delete_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_META_CREATE => {
            let p: CreateTenantMetaParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let key = TenantMetaKey::from_str(&p.key)
                .map_err(|e| invalid_params(e))?;
            let result = create_tenant_meta(
                profile.to_profile(),
                p.tenant_id,
                key,
                p.value,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            create_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_META_DELETE => {
            let p: DeleteTenantMetaParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let key = TenantMetaKey::from_str(&p.key)
                .map_err(|e| invalid_params(e))?;
            let result = delete_tenant_meta(
                profile.to_profile(),
                p.tenant_id,
                key,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            delete_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_OWNER_GUEST => {
            let p: GuestTenantOwnerParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_tenant_owner(p.email.clone());
            let email = Email::from_string(p.email.clone())
                .map_err(|e| invalid_params(e.to_string()))?;
            let result = guest_tenant_owner(
                profile.to_profile(),
                email,
                p.tenant_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            create_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_OWNER_REVOKE => {
            let p: RevokeTenantOwnerParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_tenant_owner(p.email.clone());
            let email = Email::from_string(p.email.clone())
                .map_err(|e| invalid_params(e.to_string()))?;
            let result = revoke_tenant_owner(
                profile.to_profile(),
                email,
                p.tenant_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            delete_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_TELEGRAM_SET_CONFIG => {
            let life_cycle = life_cycle_settings
                .ok_or_else(|| invalid_params("Life cycle config required"))?
                .get_ref();
            let p: SetTelegramConfigParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            set_telegram_config(
                profile.to_profile(),
                p.tenant_id,
                p.bot_token,
                p.webhook_secret,
                life_cycle.clone(),
                Box::new(&*app_module.resolve_ref() as &dyn TenantRegistration),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            Ok(serde_json::Value::Null)
        }
        method_names::TENANT_OWNER_TENANT_UPDATE_AND_DESCRIPTION => {
            let p: UpdateTenantNameAndDescriptionParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_tenant_owners(
                app_module.get_ref(),
                p.tenant_id,
            )
            .await;
            let result = update_tenant_name_and_description(
                profile.to_profile(),
                p.tenant_id,
                p.name,
                p.description,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            updating_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_TENANT_UPDATE_ARCHIVING_STATUS => {
            let p: UpdateTenantArchivingStatusParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = update_tenant_archiving_status(
                profile.to_profile(),
                p.tenant_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            updating_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_TENANT_UPDATE_TRASHING_STATUS => {
            let p: UpdateTenantTrashingStatusParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = update_tenant_trashing_status(
                profile.to_profile(),
                p.tenant_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            updating_response_kind_to_result(result)
        }
        method_names::TENANT_OWNER_TENANT_UPDATE_VERIFYING_STATUS => {
            let p: UpdateTenantVerifyingStatusParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let result = update_tenant_verifying_status(
                profile.to_profile(),
                p.tenant_id,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            updating_response_kind_to_result(result)
        }
        _ => Err(JsonRpcError {
            code: types::codes::METHOD_NOT_FOUND,
            message: format!("Method not found: {}", method),
            data: None,
        }),
    }
}

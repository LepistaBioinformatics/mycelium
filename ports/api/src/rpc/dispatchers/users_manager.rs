use super::super::{
    errors::{invalid_params, mapped_errors_to_jsonrpc_error, params_required},
    method_names,
    params::UserManagerAccountIdParams,
    response_kind::updating_response_kind_to_result,
    types::{self, JsonRpcError},
};
use crate::{
    affected_profiles::AffectedProfiles, dtos::MyceliumProfileData,
    profile_cache::ProfileCacheEviction,
};

use crate::models::active_backend_modules::SqlAppModule;
use actix_web::web;
use myc_core::use_cases::role_scoped::users_manager::account::{
    change_account_activation_status, change_account_approval_status,
    change_account_archival_status,
};
use shaku::HasComponent;

pub async fn dispatch_users_manager(
    profile: &MyceliumProfileData,
    app_module: &web::Data<SqlAppModule>,
    eviction: Option<&ProfileCacheEviction>,
    method: &str,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, JsonRpcError> {
    match method {
        method_names::USER_MANAGER_ACCOUNT_APPROVE => {
            let p: UserManagerAccountIdParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = change_account_approval_status(
                profile.to_profile(),
                p.account_id,
                true,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            updating_response_kind_to_result(result)
        }
        method_names::USER_MANAGER_ACCOUNT_DISAPPROVE => {
            let p: UserManagerAccountIdParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = change_account_approval_status(
                profile.to_profile(),
                p.account_id,
                false,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            affected
                .queue_federated_revocation(app_module.get_ref())
                .await;
            updating_response_kind_to_result(result)
        }
        method_names::USER_MANAGER_ACCOUNT_ACTIVATE => {
            let p: UserManagerAccountIdParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = change_account_activation_status(
                profile.to_profile(),
                p.account_id,
                true,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            updating_response_kind_to_result(result)
        }
        method_names::USER_MANAGER_ACCOUNT_DEACTIVATE => {
            let p: UserManagerAccountIdParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = change_account_activation_status(
                profile.to_profile(),
                p.account_id,
                false,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            affected
                .queue_federated_revocation(app_module.get_ref())
                .await;
            updating_response_kind_to_result(result)
        }
        method_names::USER_MANAGER_ACCOUNT_ARCHIVE => {
            let p: UserManagerAccountIdParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = change_account_archival_status(
                profile.to_profile(),
                p.account_id,
                true,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            affected
                .queue_federated_revocation(app_module.get_ref())
                .await;
            updating_response_kind_to_result(result)
        }
        method_names::USER_MANAGER_ACCOUNT_UNARCHIVE => {
            let p: UserManagerAccountIdParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = change_account_archival_status(
                profile.to_profile(),
                p.account_id,
                false,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            updating_response_kind_to_result(result)
        }
        _ => Err(JsonRpcError {
            code: types::codes::METHOD_NOT_FOUND,
            message: format!("Method not found: {}", method),
            data: None,
        }),
    }
}

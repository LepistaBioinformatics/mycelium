use super::super::{
    errors::{invalid_params, mapped_errors_to_jsonrpc_error, params_required},
    method_names,
    params::{
        DowngradeAccountPrivilegesParams, ResetUserTotpParams,
        UpgradeAccountPrivilegesParams,
    },
    response_kind::updating_response_kind_to_result,
    types::{self, JsonRpcError},
};
use super::switch_license_verification::{
    get_license_verification, switch_license_verification,
};
use crate::affected_profiles::AffectedProfiles;
use crate::dtos::MyceliumProfileData;
use crate::profile_cache::ProfileCacheEviction;

use crate::models::active_backend_modules::SqlAppModule;
use actix_web::{web, HttpRequest};
use myc_core::{
    domain::dtos::{account_type::AccountType, email::Email},
    models::AccountLifeCycle,
    use_cases::super_users::staff::{
        account::{downgrade_account_privileges, upgrade_account_privileges},
        user::reset_user_totp,
    },
};
use shaku::HasComponent;

fn parse_upgrade_target(s: &str) -> Result<AccountType, JsonRpcError> {
    match s {
        "Staff" | "staff" => Ok(AccountType::Staff),
        "Manager" | "manager" => Ok(AccountType::Manager),
        _ => Err(invalid_params(
            "to must be Staff or Manager for upgrade".to_string(),
        )),
    }
}

fn parse_downgrade_target(s: &str) -> Result<AccountType, JsonRpcError> {
    match s {
        "Manager" | "manager" => Ok(AccountType::Manager),
        "User" | "user" => Ok(AccountType::User),
        _ => Err(invalid_params(
            "to must be Manager or User for downgrade".to_string(),
        )),
    }
}

pub async fn dispatch_staff(
    profile: &MyceliumProfileData,
    app_module: &web::Data<SqlAppModule>,
    eviction: Option<&ProfileCacheEviction>,
    life_cycle_settings: Option<&web::Data<AccountLifeCycle>>,
    req: Option<&HttpRequest>,
    method: &str,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, JsonRpcError> {
    match method {
        method_names::STAFF_ACCOUNTS_UPGRADE_PRIVILEGES => {
            let p: UpgradeAccountPrivilegesParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let target = parse_upgrade_target(&p.to)?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = upgrade_account_privileges(
                profile.to_profile(),
                p.account_id,
                target,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            updating_response_kind_to_result(result)
        }
        method_names::STAFF_ACCOUNTS_DOWNGRADE_PRIVILEGES => {
            let p: DowngradeAccountPrivilegesParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let target = parse_downgrade_target(&p.to)?;
            let affected = AffectedProfiles::of_account(
                app_module.get_ref(),
                p.account_id,
            )
            .await;
            let result = downgrade_account_privileges(
                profile.to_profile(),
                p.account_id,
                target,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            updating_response_kind_to_result(result)
        }
        method_names::STAFF_USERS_RESET_TOTP => {
            let life_cycle = life_cycle_settings
                .ok_or_else(|| invalid_params("Life cycle config required"))?
                .get_ref();
            let p: ResetUserTotpParams =
                serde_json::from_value(params.ok_or_else(params_required)?)
                    .map_err(|e| invalid_params(e.to_string()))?;
            let email = Email::from_string(p.email)
                .map_err(|e| invalid_params(e.to_string()))?;
            reset_user_totp(
                profile.to_profile(),
                email,
                life_cycle.to_owned(),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            Ok(serde_json::json!({ "reset": true }))
        }
        method_names::STAFF_INSTANCE_GET_LICENSE_VERIFICATION => {
            get_license_verification(profile.to_profile(), app_module).await
        }
        method_names::STAFF_INSTANCE_SET_LICENSE_VERIFICATION => {
            switch_license_verification(
                profile.to_profile(),
                app_module,
                req,
                params,
            )
            .await
        }
        _ => Err(JsonRpcError {
            code: types::codes::METHOD_NOT_FOUND,
            message: format!("Method not found: {}", method),
            data: None,
        }),
    }
}

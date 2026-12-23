use super::super::{
    errors::{invalid_params, mapped_errors_to_jsonrpc_error, params_required},
    params::SetLicenseVerificationParams,
    types::{self, JsonRpcError},
};
use crate::{
    license_verification_policy::registered_policy,
    models::active_backend_modules::SqlAppModule,
};

use actix_web::{web, HttpRequest};
use myc_core::{
    domain::dtos::instance_settings::LicenseVerificationSetting,
    use_cases::super_users::staff::instance::{
        read_license_verification, set_license_verification,
    },
};
use myc_http_tools::Profile;
use shaku::HasComponent;

/// `staff.instance.getLicenseVerification`: the stored policy (GLA-16)
#[tracing::instrument(name = "get_license_verification", skip_all)]
pub(super) async fn get_license_verification(
    profile: Profile,
    app_module: &web::Data<SqlAppModule>,
) -> Result<serde_json::Value, JsonRpcError> {
    let setting =
        read_license_verification(profile, Box::new(app_module.resolve_ref()))
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;

    to_value(setting)
}

/// `staff.instance.setLicenseVerification`: store the policy, then apply it
/// to this process at once; other pods follow within the cache TTL (GLA-16)
#[tracing::instrument(name = "switch_license_verification", skip_all)]
pub(super) async fn switch_license_verification(
    profile: Profile,
    app_module: &web::Data<SqlAppModule>,
    req: Option<&HttpRequest>,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, JsonRpcError> {
    let params: SetLicenseVerificationParams =
        serde_json::from_value(params.ok_or_else(params_required)?)
            .map_err(|e| invalid_params(e.to_string()))?;

    let setting = set_license_verification(
        profile,
        params.require_verified_licenses,
        Box::new(app_module.resolve_ref()),
    )
    .await
    .map_err(mapped_errors_to_jsonrpc_error)?;

    if let Some(policy) = req.and_then(registered_policy) {
        policy.refresh_with(setting.require_verified_licenses).await;
    }

    to_value(setting)
}

fn to_value(
    setting: LicenseVerificationSetting,
) -> Result<serde_json::Value, JsonRpcError> {
    serde_json::to_value(setting).map_err(|e| JsonRpcError {
        code: types::codes::INTERNAL_ERROR,
        message: e.to_string(),
        data: None,
    })
}

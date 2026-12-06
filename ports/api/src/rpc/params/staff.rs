use schemars::JsonSchema;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeAccountPrivilegesParams {
    pub account_id: Uuid,
    #[schemars(description = "Target type: Staff or Manager")]
    pub to: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DowngradeAccountPrivilegesParams {
    pub account_id: Uuid,
    #[schemars(description = "Target type: Manager or User")]
    pub to: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResetUserTotpParams {
    #[schemars(description = "Email of the user whose TOTP is reset")]
    pub email: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetLicenseVerificationParams {
    #[schemars(
        description = "true: pending invitations grant nothing; false: they \
                       still grant access"
    )]
    pub require_verified_licenses: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_verification_params_parse_from_camel_case() {
        let params: SetLicenseVerificationParams =
            serde_json::from_value(serde_json::json!({
                "requireVerifiedLicenses": true,
            }))
            .unwrap();

        assert!(params.require_verified_licenses);
    }

    #[test]
    fn license_verification_params_require_a_boolean() {
        for params in [
            serde_json::json!({}),
            serde_json::json!({ "requireVerifiedLicenses": "true" }),
            serde_json::json!({ "require_verified_licenses": true }),
        ] {
            assert!(serde_json::from_value::<SetLicenseVerificationParams>(
                params
            )
            .is_err());
        }
    }
}

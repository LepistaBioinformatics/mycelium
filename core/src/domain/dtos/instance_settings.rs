// ? ---------------------------------------------------------------------------
// ? InstanceSetting
//
// One row of the generalized `instance_settings` key-value store. Each row
// is a single named configuration entry, keyed by an application-defined
// string constant; `value`'s shape is defined and validated entirely by the
// use-case layer that owns that key -- never by this DTO or the persistence
// layer. This is what lets the same table back arbitrary future
// instance-wide settings, not just the staff bootstrap flag below.
// ? ---------------------------------------------------------------------------

use crate::domain::dtos::written_by::WrittenBy;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Key of the staff-bootstrap claim entry. Row *presence* under this key is
/// itself the "already claimed" signal -- absence means bootstrap is still
/// pending. No `status` field is stored anywhere; there is nothing to drift
/// out of sync with row existence. Who claimed it and when are already
/// carried by `created_by`/`created` below -- no separate payload needed.
pub const STAFF_BOOTSTRAP_KEY: &str = "staff_bootstrap";

/// Key of the federation instance id, a UUID v4 minted once and never changed
pub const FEDERATION_INSTANCE_ID_KEY: &str = "federation.instance_id";

/// Key of the runtime federation switch; no row means disabled
pub const FEDERATION_ENABLED_KEY: &str = "federation.enabled";

/// Key of the role catalog access mode (declared peers, public or off)
pub const FEDERATION_ROLE_CATALOG_KEY: &str = "federation.roleCatalog";

/// Key of the instance-wide federation policy
pub const FEDERATION_POLICY_KEY: &str = "federation.policy";

/// Key of the license verification policy: JSON `true` means pending
/// invitations grant nothing; no row, or any other value, means they still do
/// (GLA-15)
pub const LICENSE_VERIFICATION_KEY: &str = "account.requireVerifiedLicenses";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSetting {
    pub key: String,
    pub value: serde_json::Value,
    pub created_by: Option<WrittenBy>,
    pub updated_by: Option<WrittenBy>,
    pub created: DateTime<Local>,
    pub updated: Option<DateTime<Local>>,
}

/// The stored license verification policy and who last changed it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseVerificationSetting {
    pub require_verified_licenses: bool,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<DateTime<Local>>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<WrittenBy>,
}

impl LicenseVerificationSetting {
    /// Nothing stored: pending invitations still grant access (D1)
    pub fn default_off() -> Self {
        Self {
            require_verified_licenses: false,
            updated: None,
            updated_by: None,
        }
    }

    /// Only JSON `true` turns the policy on; a value that is not a JSON
    /// boolean is logged and means off. A row written once records its
    /// writer as creator, so creation stands in for a missing update.
    pub fn from_stored(setting: InstanceSetting) -> Self {
        if !setting.value.is_boolean() {
            tracing::warn!(
                key = %setting.key,
                value = %setting.value,
                "stored value is not a boolean; the license verification \
                 policy is off"
            );
        }

        Self {
            require_verified_licenses: setting.value == true,
            updated: setting.updated.or(Some(setting.created)),
            updated_by: setting.updated_by.or(setting.created_by),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use uuid::Uuid;

    #[test]
    fn instance_setting_round_trips_through_json() {
        let setting = InstanceSetting {
            key: STAFF_BOOTSTRAP_KEY.to_string(),
            value: serde_json::json!({}),
            created_by: Some(WrittenBy::new_from_user_with_email(
                Uuid::new_v4(),
                "staff@example.com",
            )),
            updated_by: None,
            created: Local::now(),
            updated: None,
        };

        let json = serde_json::to_string(&setting).unwrap();
        let parsed: InstanceSetting = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.key, STAFF_BOOTSTRAP_KEY);
        assert!(parsed.created_by.is_some());
    }

    #[test]
    fn only_json_true_turns_license_verification_on() {
        let stored = |value: serde_json::Value| InstanceSetting {
            key: LICENSE_VERIFICATION_KEY.to_string(),
            value,
            created_by: None,
            updated_by: None,
            created: Local::now(),
            updated: None,
        };
        let on = |value| {
            LicenseVerificationSetting::from_stored(stored(value))
                .require_verified_licenses
        };

        assert!(on(serde_json::json!(true)));
        assert!(!on(serde_json::json!(false)));
        assert!(!on(serde_json::json!("true")));
        assert!(!on(serde_json::json!(1)));
        assert!(!on(serde_json::json!(null)));
    }
}

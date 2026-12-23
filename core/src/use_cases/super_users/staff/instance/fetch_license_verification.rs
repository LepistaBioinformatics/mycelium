use crate::domain::{
    dtos::instance_settings::{
        LicenseVerificationSetting, LICENSE_VERIFICATION_KEY,
    },
    entities::InstanceSettingsFetching,
};

use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};

/// The stored license verification policy, with no caller check
///
/// For the gateway's own policy reader; operators go through
/// `read_license_verification`. No row, or any value other than JSON `true`,
/// is off (D1).
///
#[tracing::instrument(name = "fetch_license_verification", skip_all)]
pub async fn fetch_license_verification(
    instance_settings_fetching_repo: Box<&dyn InstanceSettingsFetching>,
) -> Result<LicenseVerificationSetting, MappedErrors> {
    match instance_settings_fetching_repo
        .get(LICENSE_VERIFICATION_KEY.to_string())
        .await?
    {
        FetchResponseKind::Found(setting) => {
            Ok(LicenseVerificationSetting::from_stored(setting))
        }
        FetchResponseKind::NotFound(_) => {
            Ok(LicenseVerificationSetting::default_off())
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::domain::dtos::{
        instance_settings::InstanceSetting, written_by::WrittenBy,
    };

    use async_trait::async_trait;
    use chrono::Local;
    use uuid::Uuid;

    pub(in super::super) struct Stored(pub Option<InstanceSetting>);

    #[async_trait]
    impl InstanceSettingsFetching for Stored {
        async fn get(
            &self,
            key: String,
        ) -> Result<FetchResponseKind<InstanceSetting, ()>, MappedErrors>
        {
            assert_eq!(key, LICENSE_VERIFICATION_KEY);

            Ok(match &self.0 {
                None => FetchResponseKind::NotFound(None),
                Some(setting) => FetchResponseKind::Found(setting.clone()),
            })
        }
    }

    pub(in super::super) fn stored(
        value: serde_json::Value,
    ) -> InstanceSetting {
        InstanceSetting {
            key: LICENSE_VERIFICATION_KEY.to_string(),
            value,
            created_by: Some(WrittenBy::new_from_account(Uuid::new_v4())),
            updated_by: None,
            created: Local::now(),
            updated: None,
        }
    }

    async fn fetch(
        stored: Option<InstanceSetting>,
    ) -> LicenseVerificationSetting {
        let repo = Stored(stored);

        fetch_license_verification(Box::new(
            &repo as &dyn InstanceSettingsFetching,
        ))
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn off_without_a_row() {
        assert_eq!(
            fetch(None).await,
            LicenseVerificationSetting::default_off()
        );
    }

    #[tokio::test]
    async fn on_only_for_json_true() {
        assert!(
            fetch(Some(stored(serde_json::json!(true))))
                .await
                .require_verified_licenses
        );
        assert!(
            !fetch(Some(stored(serde_json::json!(false))))
                .await
                .require_verified_licenses
        );
        assert!(
            !fetch(Some(stored(serde_json::json!("true"))))
                .await
                .require_verified_licenses
        );
    }

    #[tokio::test]
    async fn a_row_never_updated_reports_its_creator() {
        let setting = stored(serde_json::json!(true));
        let expected_by = setting.created_by.clone();
        let expected_at = setting.created;

        let fetched = fetch(Some(setting)).await;

        assert_eq!(fetched.updated_by, expected_by);
        assert_eq!(fetched.updated, Some(expected_at));
    }
}

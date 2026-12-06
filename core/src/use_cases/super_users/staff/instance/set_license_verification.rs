use crate::domain::{
    dtos::{
        instance_settings::{
            LicenseVerificationSetting, LICENSE_VERIFICATION_KEY,
        },
        native_error_codes::NativeErrorCodes,
        profile::Profile,
        written_by::WrittenBy,
    },
    entities::InstanceSettingsUpdating,
};

use mycelium_base::{
    entities::UpdatingResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// Require accepted invitations, or stop requiring them, at runtime
///
/// Staff only (GLA-16). The writer is recorded as `updatedBy` (or as creator
/// on the first write).
///
#[tracing::instrument(
    name = "set_license_verification",
    fields(profile_id = %profile.acc_id),
    skip_all
)]
pub async fn set_license_verification(
    profile: Profile,
    require_verified_licenses: bool,
    instance_settings_updating_repo: Box<&dyn InstanceSettingsUpdating>,
) -> Result<LicenseVerificationSetting, MappedErrors> {
    if !profile.is_staff {
        return use_case_err(
            "Only staff users change the license verification policy",
        )
        .with_exp_true()
        .with_code(NativeErrorCodes::MYC00019)
        .as_error();
    }

    match instance_settings_updating_repo
        .set(
            LICENSE_VERIFICATION_KEY.to_string(),
            serde_json::json!(require_verified_licenses),
            Some(WrittenBy::new_from_account(profile.acc_id)),
        )
        .await?
    {
        UpdatingResponseKind::Updated(setting) => {
            Ok(LicenseVerificationSetting::from_stored(setting))
        }
        UpdatingResponseKind::NotUpdated(_, reason) => {
            use_case_err(reason).as_error()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::instance_settings::InstanceSetting;

    use async_trait::async_trait;
    use chrono::Local;
    use mycelium_base::entities::FetchManyResponseKind;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        written: Mutex<Vec<(String, serde_json::Value, Option<WrittenBy>)>>,
    }

    #[async_trait]
    impl InstanceSettingsUpdating for Recorder {
        async fn set(
            &self,
            key: String,
            value: serde_json::Value,
            updated_by: Option<WrittenBy>,
        ) -> Result<UpdatingResponseKind<InstanceSetting>, MappedErrors>
        {
            self.written.lock().unwrap().push((
                key.clone(),
                value.clone(),
                updated_by.clone(),
            ));

            Ok(UpdatingResponseKind::Updated(InstanceSetting {
                key,
                value,
                created_by: None,
                updated_by,
                created: Local::now(),
                updated: Some(Local::now()),
            }))
        }

        async fn list(
            &self,
        ) -> Result<FetchManyResponseKind<InstanceSetting>, MappedErrors>
        {
            unreachable!()
        }
    }

    fn caller(is_staff: bool) -> Profile {
        let mut profile = Profile::default();
        profile.is_staff = is_staff;
        profile
    }

    async fn set(
        profile: Profile,
        require: bool,
        repo: &Recorder,
    ) -> Result<LicenseVerificationSetting, MappedErrors> {
        set_license_verification(
            profile,
            require,
            Box::new(repo as &dyn InstanceSettingsUpdating),
        )
        .await
    }

    #[tokio::test]
    async fn staff_stores_the_policy_with_its_writer() {
        let repo = Recorder::default();
        let staff = caller(true);
        let writer = WrittenBy::new_from_account(staff.acc_id);

        let setting = set(staff, true, &repo).await.unwrap();

        assert!(setting.require_verified_licenses);
        assert_eq!(setting.updated_by, Some(writer.clone()));
        assert_eq!(
            *repo.written.lock().unwrap(),
            [(
                LICENSE_VERIFICATION_KEY.to_string(),
                serde_json::json!(true),
                Some(writer)
            )]
        );
    }

    #[tokio::test]
    async fn staff_can_turn_it_off() {
        let repo = Recorder::default();

        let setting = set(caller(true), false, &repo).await.unwrap();

        assert!(!setting.require_verified_licenses);
    }

    #[tokio::test]
    async fn non_staff_is_refused_and_nothing_is_written() {
        let repo = Recorder::default();
        let mut manager = caller(false);
        manager.is_manager = true;

        let error = set(manager, true, &repo).await.unwrap_err();

        assert!(error.is_in(vec![NativeErrorCodes::MYC00019]));
        assert!(repo.written.lock().unwrap().is_empty());
    }
}

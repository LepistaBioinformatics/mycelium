use super::fetch_license_verification;
use crate::domain::{
    dtos::{
        instance_settings::LicenseVerificationSetting,
        native_error_codes::NativeErrorCodes, profile::Profile,
    },
    entities::InstanceSettingsFetching,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Whether pending invitations grant access, and who last changed it
///
/// Staff only (GLA-16). No row, or any value other than JSON `true`, is off.
///
#[tracing::instrument(
    name = "read_license_verification",
    fields(profile_id = %profile.acc_id),
    skip_all
)]
pub async fn read_license_verification(
    profile: Profile,
    instance_settings_fetching_repo: Box<&dyn InstanceSettingsFetching>,
) -> Result<LicenseVerificationSetting, MappedErrors> {
    if !profile.is_staff {
        return use_case_err(
            "Only staff users read the license verification policy",
        )
        .with_exp_true()
        .with_code(NativeErrorCodes::MYC00019)
        .as_error();
    }

    fetch_license_verification(instance_settings_fetching_repo).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::super_users::staff::instance::fetch_license_verification::tests::{
        stored, Stored,
    };

    fn caller(is_staff: bool) -> Profile {
        let mut profile = Profile::default();
        profile.is_staff = is_staff;
        profile
    }

    async fn read(
        profile: Profile,
        repo: &Stored,
    ) -> Result<LicenseVerificationSetting, MappedErrors> {
        read_license_verification(
            profile,
            Box::new(repo as &dyn InstanceSettingsFetching),
        )
        .await
    }

    #[tokio::test]
    async fn staff_reads_the_stored_policy() {
        let repo = Stored(Some(stored(serde_json::json!(true))));

        let setting = read(caller(true), &repo).await.unwrap();

        assert!(setting.require_verified_licenses);
        assert!(setting.updated_by.is_some());
    }

    #[tokio::test]
    async fn a_missing_row_reads_as_off() {
        let setting = read(caller(true), &Stored(None)).await.unwrap();

        assert_eq!(setting, LicenseVerificationSetting::default_off());
    }

    #[tokio::test]
    async fn non_staff_is_refused() {
        let mut manager = caller(false);
        manager.is_manager = true;

        let error = read(manager, &Stored(None)).await.unwrap_err();

        assert!(error.is_in(vec![NativeErrorCodes::MYC00019]));
    }
}

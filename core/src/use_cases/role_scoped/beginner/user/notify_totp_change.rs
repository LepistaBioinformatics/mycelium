use crate::{
    domain::{
        dtos::{email::Email, native_error_codes::NativeErrorCodes},
        entities::{LocalMessageWrite, TenantFetching},
    },
    models::AccountLifeCycle,
    use_cases::support::dispatch_notification,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Email the user about a TOTP change (`template` is the email template).
pub(crate) async fn notify_totp_change(
    template: &str,
    email: Email,
    life_cycle_settings: AccountLifeCycle,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
) -> Result<(), MappedErrors> {
    dispatch_notification(
        vec![],
        template,
        life_cycle_settings,
        email,
        None,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
    .map(|_| ())
    .map_err(|err| {
        use_case_err(format!("Unable to send email: {err}"))
            .with_code(NativeErrorCodes::MYC00010)
    })
}

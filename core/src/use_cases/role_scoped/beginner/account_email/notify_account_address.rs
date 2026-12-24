use crate::{
    domain::{
        dtos::email::Email,
        entities::{LocalMessageWrite, TenantFetching},
    },
    models::AccountLifeCycle,
    use_cases::support::dispatch_notification,
};

/// Email a notice about the account's addresses to one of them
///
/// The change it reports is already stored, so a failure to send is logged
/// and does not fail the caller's operation.
pub(super) async fn notify_account_address(
    recipient: Email,
    template: &str,
    parameters: Vec<(&str, String)>,
    life_cycle_settings: AccountLifeCycle,
    message_sending_repo: &dyn LocalMessageWrite,
    tenant_fetching_repo: &dyn TenantFetching,
) {
    if let Err(err) = dispatch_notification(
        parameters,
        template,
        life_cycle_settings,
        recipient,
        None,
        Box::new(message_sending_repo),
        Box::new(tenant_fetching_repo),
    )
    .await
    {
        tracing::warn!("Unable to notify the account address: {err}");
    }
}

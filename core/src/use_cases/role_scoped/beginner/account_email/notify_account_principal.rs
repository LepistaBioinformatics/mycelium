use crate::{
    domain::{
        dtos::user::User,
        entities::{LocalMessageWrite, TenantFetching},
    },
    models::AccountLifeCycle,
    use_cases::support::dispatch_notification,
};

/// Email a notice about the account's addresses to its principal address
///
/// The change it reports is already stored, so a failure to send is logged
/// and does not fail the caller's operation.
pub(super) async fn notify_account_principal(
    users: &[User],
    template: &str,
    parameters: Vec<(&str, String)>,
    life_cycle_settings: AccountLifeCycle,
    message_sending_repo: &dyn LocalMessageWrite,
    tenant_fetching_repo: &dyn TenantFetching,
) {
    let Some(principal) = users.iter().find(|user| user.is_principal()) else {
        tracing::warn!("The account has no principal address to notify");
        return;
    };

    if let Err(err) = dispatch_notification(
        parameters,
        template,
        life_cycle_settings,
        principal.email.to_owned(),
        None,
        Box::new(message_sending_repo),
        Box::new(tenant_fetching_repo),
    )
    .await
    {
        tracing::warn!("Unable to notify the principal address: {err}");
    }
}

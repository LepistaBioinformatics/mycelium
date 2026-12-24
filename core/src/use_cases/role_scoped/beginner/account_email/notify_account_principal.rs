use super::notify_account_address::notify_account_address;
use crate::{
    domain::{
        dtos::user::User,
        entities::{LocalMessageWrite, TenantFetching},
    },
    models::AccountLifeCycle,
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

    notify_account_address(
        principal.email.to_owned(),
        template,
        parameters,
        life_cycle_settings,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await;
}

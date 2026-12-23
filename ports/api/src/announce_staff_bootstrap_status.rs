use crate::{
    models::active_backend_modules::SqlAppModule, settings::ADMIN_API_SCOPE,
};

use myc_core::{
    domain::entities::InstanceSettingsFetching, models::AccountLifeCycle,
    use_cases::super_users::staff::bootstrap::staff_bootstrap_is_pending,
};
use shaku::HasComponent;
use tracing::info;

/// Checks whether the staff bootstrap is still pending and, if the feature
/// is enabled (`staff_bootstrap_secret` configured), logs a reminder with
/// the claim URL -- never the secret itself, since the operator already
/// holds it from their own config.
///
/// Non-fatal by design: any failure (e.g. the migration hasn't been applied
/// yet -- see feature staff-bootstrap design.md SB-R12) is logged and
/// swallowed. This backs an optional, opt-in feature and must never abort
/// boot the way missing Postgres/Redis/SMTP does.
pub(crate) async fn announce_staff_bootstrap_status(
    sql_module: &SqlAppModule,
    account_life_cycle: &AccountLifeCycle,
) {
    let is_pending = match staff_bootstrap_is_pending(Box::new(
        sql_module.resolve_ref() as &dyn InstanceSettingsFetching,
    ))
    .await
    {
        Ok(is_pending) => is_pending,
        Err(err) => {
            tracing::error!(
                %err,
                "staff bootstrap unavailable this boot (instance_settings \
                 table missing or unreachable) -- gateway continues without it"
            );
            return;
        }
    };

    if !is_pending {
        return;
    }

    let Some(secret_resolver) =
        account_life_cycle.staff_bootstrap_secret.as_ref()
    else {
        return;
    };

    if secret_resolver.async_get_or_error().await.is_err() {
        tracing::error!(
            "staff_bootstrap_secret is configured but failed to resolve"
        );
        return;
    }

    let claim_url = match account_life_cycle.domain_url.clone() {
        Some(resolver) => resolver.async_get_or_error().await.ok().map(|url| {
            format!(
                "{}/{}/instance/bootstrap",
                url.trim_end_matches('/'),
                ADMIN_API_SCOPE,
            )
        }),
        None => None,
    };

    match claim_url {
        Some(url) => info!(
            claim_url = %url,
            "staff bootstrap pending -- visit this URL with your configured \
             bootstrap secret to claim the initial staff account"
        ),
        None => info!(
            "staff bootstrap pending -- configure `domainUrl` to see the \
             full claim URL logged here"
        ),
    }
}

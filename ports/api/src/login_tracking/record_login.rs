use crate::models::active_backend_modules::SqlAppModule;

use myc_core::{
    domain::{
        dtos::{
            login_tracking::{LoginChannel, LoginClientContext},
            user::User,
        },
        entities::LoginLocationResolving,
    },
    models::{AccountLifeCycle, LoginTrackingConfig},
    use_cases::role_scoped::beginner::login_tracking::register_login,
};
use shaku::HasComponent;
use tracing::warn;

/// Record a successful login, best-effort: a failure is logged and never
/// fails the login. `user` is the address that signed in; the login is
/// recorded on its account's second factor holder.
#[tracing::instrument(name = "record_login", skip_all)]
pub(crate) async fn record_login(
    user: &User,
    context: LoginClientContext,
    channel: LoginChannel,
    config: &LoginTrackingConfig,
    life_cycle_settings: &AccountLifeCycle,
    location_resolving: &dyn LoginLocationResolving,
    sql_app_module: &SqlAppModule,
) {
    if let Err(err) = register_login(
        user,
        context,
        channel,
        config,
        life_cycle_settings.to_owned(),
        Box::new(location_resolving),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        warn!("Login not recorded: {err}");
    }
}

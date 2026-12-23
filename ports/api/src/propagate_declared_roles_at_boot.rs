use crate::initialize_modules::BackendModules;

use myc_core::{
    domain::entities::{GuestRoleRegistration, ServiceRead},
    use_cases::gateway::guest_roles::propagate_declared_roles_to_storage_engine,
};
use shaku::HasComponent;
use tracing::{Instrument, Span};

/// Copy the roles declared by the configured services into the SQL database,
/// failing the boot when the copy fails
///
/// The roles propagation was defined as part of the solution for issue #127:
/// - https://github.com/LepistaBioinformatics/mycelium/issues/127
///
pub(crate) async fn propagate_declared_roles_at_boot(
    modules: &BackendModules,
    span: &Span,
) -> std::io::Result<()> {
    propagate_declared_roles_to_storage_engine(
        Box::new(modules.mem_module.resolve_ref() as &dyn ServiceRead),
        Box::new(
            modules.sql_module.resolve_ref() as &dyn GuestRoleRegistration
        ),
    )
    .instrument(span.to_owned())
    .await
    .map_err(|err| {
        tracing::error!(
            "Error propagating declared roles to the SQL database: {err}"
        );

        std::io::Error::new(std::io::ErrorKind::Other, err)
    })
}

use crate::models::active_backend_modules::{KVAppModule, SqlAppModule};

#[cfg(feature = "full")]
use myc_adapters_shared_lib::models::SharedAppModule;
use myc_mem_db::repositories::MemDbAppModule;
#[cfg(any(feature = "standalone", feature = "postgres-only"))]
use myc_notifier::repositories::LocalNotifierAppModule;
#[cfg(feature = "full")]
use myc_notifier::repositories::NotifierAppModule;
use std::sync::Arc;

/// The shaku modules wired at boot for the selected persistence backend
///
/// Full mode delivers email through the Redis-backed notifier and also
/// carries the `SharedAppModule`; postgres-only and standalone deliver
/// through the local transport and have no Redis client to share.
///
#[derive(Clone)]
pub(crate) struct BackendModules {
    pub(crate) sql_module: Arc<SqlAppModule>,

    #[cfg(feature = "full")]
    pub(crate) notifier_module: Arc<NotifierAppModule>,

    #[cfg(any(feature = "standalone", feature = "postgres-only"))]
    pub(crate) notifier_module: Arc<LocalNotifierAppModule>,

    pub(crate) kv_module: Arc<KVAppModule>,
    pub(crate) mem_module: Arc<MemDbAppModule>,

    #[cfg(feature = "full")]
    pub(crate) shared_module: Arc<SharedAppModule>,
}

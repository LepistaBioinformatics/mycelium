use shaku::module;

use crate::config::PgKvPoolProviderImpl;

mod kv_artifact_read;
mod kv_artifact_write;
mod rate_limit_consume;

pub(crate) use kv_artifact_read::*;
pub(crate) use kv_artifact_write::*;
pub use rate_limit_consume::*;

module! {
    pub KVAppModule {
        components = [
            PgKvPoolProviderImpl,
            KVArtifactReadRepository,
            KVArtifactWriteRepository,
        ],
        providers = []
    }
}

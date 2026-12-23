mod build_artifact_connection;
mod build_rate_limit_connection;
mod decode_consume_reply;
mod kv_artifact_read;
mod kv_artifact_write;
mod rate_limit_consume;

pub use build_rate_limit_connection::*;
pub use rate_limit_consume::*;

pub(crate) use kv_artifact_read::*;
pub(crate) use kv_artifact_write::*;

use myc_adapters_shared_lib::models::SharedClientImpl;
use shaku::module;

module! {
    pub KVAppModule {
        components = [
            SharedClientImpl,
            KVArtifactReadRepository,
            KVArtifactWriteRepository,
        ],
        providers = []
    }
}

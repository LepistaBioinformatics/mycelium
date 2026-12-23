//! OpenRPC discovery for JSON-RPC endpoint.
//!
//! Generates an OpenRPC 1.2.x spec describing all methods at `_adm/rpc`.
//! Served at GET `_adm/rpc/openrpc.json` and via the JSON-RPC method `rpc.discover`.
//! Server URLs come from config ([api] openrpcDevUrl / openrpcProdUrl) or env
//! (MYCELIUM_OPENRPC_DEV_URL / MYCELIUM_OPENRPC_PROD_URL).
//! Param schemas are generated from DTOs via schemars, and their integer
//! formats are rewritten to the OpenAPI `int32`/`int64` formats.
//!
//! Result schemas are written by hand in [methods](methods). Many are opaque
//! on purpose (`type: object` with an empty `properties` map): the result
//! types live in `myc-core`, which does not depend on schemars, so they have
//! no JSON Schema here. The empty `properties` map is inserted by
//! [schema::ensure_schema_safe_for_openrpc_generator] for the
//! open-rpc-generator titleizer and must stay. Clients read the result fields
//! from the OpenAPI schema of the REST mirror. A result is typed only where
//! its shape is fixed in this crate (e.g. the paginated envelope) or a
//! JsonSchema type already exists in ports.
//!
//! Layout:
//! - [config](config): OpenRpcSpecConfig, server URLs from ApiConfig/env
//! - [schema](schema): param_schema_value for JSON Schema from types
//! - [methods](methods): method descriptors by scope (discovery, managers, beginners)
//! - [spec](spec): assembly of full OpenRPC document
//! - [handler](handler): GET handler for openrpc.json

pub(crate) mod config;
pub(crate) mod methods;
pub(crate) mod schema;
pub(crate) mod spec;

#[cfg(all(test, not(feature = "federation")))]
mod snapshot_tests;

pub use config::OpenRpcSpecConfig;
pub use spec::generate_openrpc_spec;

//! Wires the shaku modules of the persistence backend selected at build time
//! (`full` / `postgres-only` / `standalone`). Exactly one mode file compiles.

mod backend_modules;
mod build_mem_db_module;
#[cfg(feature = "full")]
mod full;
#[cfg(feature = "postgres-only")]
mod postgres_only;
#[cfg(feature = "standalone")]
mod standalone;

pub(crate) use backend_modules::BackendModules;
#[cfg(feature = "full")]
pub(crate) use full::initialize_modules;
#[cfg(feature = "postgres-only")]
pub(crate) use postgres_only::initialize_modules;
#[cfg(feature = "standalone")]
pub(crate) use standalone::initialize_modules;

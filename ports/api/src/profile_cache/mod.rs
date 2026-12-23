//! The per-request profile cache and its per-user eviction (PCE)
//!
//! Each user owns a generation counter. A cached profile stores the
//! generation observed before it was read from the database, and is used
//! only while that generation is still current. Evicting a user's profiles
//! bumps the counter, so every cached entry of that user turns stale at once,
//! with no key scan. `profileTtl` stays the upper bound for changes made
//! outside the gateway.
//!
//! Which API operations evict is listed, and tested, in
//! `eviction_classification`; a new mutation must be classified there.

mod cached_profile_payload;
#[cfg(test)]
mod eviction_classification;
mod profile_cache_eviction;
mod profile_cache_keys;
mod profile_cache_metrics;
mod profile_eviction_reason;
mod read_cached_profile;
mod warm_profile_cache_connection;
mod write_cached_profile;

pub(crate) use profile_cache_eviction::*;
pub(crate) use profile_cache_keys::*;
pub(crate) use profile_cache_metrics::*;
pub(crate) use profile_eviction_reason::*;
pub(crate) use read_cached_profile::*;
pub(crate) use warm_profile_cache_connection::*;
pub(crate) use write_cached_profile::*;

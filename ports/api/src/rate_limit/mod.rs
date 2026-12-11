//! Rate limiting at the gateway: boot preparation, the resilient store, the
//! per-request limiter and the response headers.
//!
//! Disabled unless `[api.rateLimit]` or a `rateLimit` entry declares a limit;
//! a disabled gateway builds no store, no pool and no sweeper.

#![cfg_attr(not(feature = "rate-limit"), allow(dead_code, unused_imports))]

mod applied_rate_limit;
mod build_rate_limit_store;
mod circuit_breaker;
mod deny_cache_verdicts;
mod format_rate_limit_headers;
mod mask_client_ip;
mod mcp_loopback_proof;
mod prepare_rate_limiter;
#[cfg(test)]
pub(crate) mod rate_limit_fixtures;
mod rate_limit_gate;
mod rate_limit_log_field;
pub(crate) mod rate_limit_metrics;
mod rate_limit_refusal;
mod rate_limiter;
pub(crate) mod resilient_rate_limit_store;
mod resolve_rate_limit_client_ip;
mod resolve_rate_limit_subject;
mod warn_policy_clamps;

pub(crate) use applied_rate_limit::*;
pub(crate) use build_rate_limit_store::*;
pub(crate) use mcp_loopback_proof::*;
pub(crate) use prepare_rate_limiter::*;
pub(crate) use rate_limit_gate::*;
pub(crate) use rate_limit_log_field::*;
pub(crate) use rate_limit_refusal::*;
pub(crate) use rate_limiter::*;
pub(crate) use resolve_rate_limit_client_ip::*;
pub(crate) use resolve_rate_limit_subject::*;

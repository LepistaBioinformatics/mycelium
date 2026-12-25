//! The pure steps of the JSON-RPC method policy: read the envelope, find the
//! rule of each call, resolve the identity need and decide.

mod decide_json_rpc_calls;
mod match_json_rpc_rules;
mod parse_json_rpc_envelope;
mod profile_holds_any_role;
mod resolve_identity_need;
mod restrict_roles_to_connection_string;
mod skim_json_value;
mod structured_params;
mod validate_json_rpc_routes;

pub use decide_json_rpc_calls::decide_json_rpc_calls;
pub use match_json_rpc_rules::match_json_rpc_rules;
pub use parse_json_rpc_envelope::parse_json_rpc_envelope;
pub use resolve_identity_need::resolve_identity_need;
pub use restrict_roles_to_connection_string::restrict_roles_to_connection_string;
pub use validate_json_rpc_routes::validate_json_rpc_routes;

#[cfg(test)]
mod json_rpc_performance_tests;
#[cfg(test)]
mod json_rpc_property_tests;

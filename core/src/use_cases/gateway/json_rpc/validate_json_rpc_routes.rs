//! Boot checks of `jsonRpc` routes that need more than one field.

use crate::domain::dtos::{
    http::HttpMethod, json_rpc::json_rpc_policy::JsonRpcPolicy,
    rate_limit::global_rate_limits::GlobalRateLimits, route::Route,
    security_group::SecurityGroup, service::Service,
};
use crate::use_cases::gateway::rate_limit::resolve_applicable_limits::resolve_applicable_limits;

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Reports every problem of every route at once, one per line.
pub fn validate_json_rpc_routes(
    services: &[Service],
    limits: &GlobalRateLimits,
) -> Result<(), MappedErrors> {
    let problems: Vec<String> = services
        .iter()
        .flat_map(|service| {
            service
                .routes
                .iter()
                .flat_map(move |route| problems_of(service, route, limits))
        })
        .collect();

    match problems.is_empty() {
        true => Ok(()),
        false => use_case_err(format!(
            "Invalid jsonRpc routes:\n{}",
            problems.join("\n")
        ))
        .as_error(),
    }
}

fn problems_of(
    service: &Service,
    route: &Route,
    limits: &GlobalRateLimits,
) -> Vec<String> {
    let Some(policy) = &route.json_rpc else {
        return Vec::new();
    };
    let place = format!("- service '{}', route '{}'", service.name, route.path);
    let route_problems = shape_problems(route, policy)
        .into_iter()
        .chain(burst_problems(service, route, policy, limits))
        .map(|problem| format!("{place}: {problem}"));
    let rule_problems = rules_without_roles(route, policy)
        .map(|rule| format!("{place}, {rule}"));

    route_problems.chain(rule_problems).collect()
}

fn shape_problems(route: &Route, policy: &JsonRpcPolicy) -> Vec<String> {
    let mut problems = Vec::new();
    if route.methods != [HttpMethod::Post] {
        problems.push("`methods` must be exactly [\"POST\"]".to_string());
    }
    if route.identity_source.is_some() {
        problems.push(
            "`jsonRpc` cannot be combined with `identitySource`".to_string(),
        );
    }
    if policy.methods.as_slice().is_empty() {
        problems.push("`jsonRpc.methods` needs at least one rule".to_string());
    }
    problems
}

/// Own or inherited: an empty role list would let anyone with a license in.
fn rules_without_roles<'a>(
    route: &'a Route,
    policy: &'a JsonRpcPolicy,
) -> impl Iterator<Item = String> + 'a {
    policy
        .methods
        .as_slice()
        .iter()
        .filter(|rule| {
            matches!(
                rule.group.as_ref().unwrap_or(&route.security_group),
                SecurityGroup::ProtectedByRoles(roles) if roles.is_empty()
            )
        })
        .map(|rule| {
            format!(
                "rule '{}': `protectedByRoles` needs at least one role",
                rule.pattern
            )
        })
}

/// A full batch has to fit every limit, shadow ones included: they may be
/// enforced later.
fn burst_problems(
    service: &Service,
    route: &Route,
    policy: &JsonRpcPolicy,
    limits: &GlobalRateLimits,
) -> Vec<String> {
    let size = policy.max_batch_size.value();

    resolve_applicable_limits(route.rate_limit, service.rate_limit, limits)
        .iter()
        .filter(|limit| size > limit.policy.burst.value())
        .map(|limit| {
            format!(
                "`maxBatchSize` ({size}) is above the {} rate limit burst \
                 ({}); lower `maxBatchSize` or raise `burst`",
                limit.scope.label(),
                limit.policy.burst.value()
            )
        })
        .collect()
}

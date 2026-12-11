use crate::domain::dtos::rate_limit::{
    applicable_limit::ApplicableLimit, applicable_limits::ApplicableLimits,
    global_rate_limits::GlobalRateLimits, limit_scope::LimitScope,
    rate_limit_policy::RateLimitPolicy, route_rate_limit::RouteRateLimit,
};

/// Limits that apply to a route request: route and service budgets, both
/// clamped by `max`. Without a route or service limit, `default` (then `max`)
/// is the service budget.
pub fn resolve_applicable_limits(
    route_limit: Option<RouteRateLimit>,
    service_limit: Option<RateLimitPolicy>,
    globals: &GlobalRateLimits,
) -> ApplicableLimits {
    let route = route_layer(route_limit, globals.max);
    let service = service_layer(route_limit, service_limit, globals);

    ApplicableLimits::new(route.into_iter().chain(service).collect())
}

/// The `perClientIp` barrier, clamped by `max`.
pub fn resolve_client_ip_limit(globals: &GlobalRateLimits) -> ApplicableLimits {
    let limit = globals.per_client_ip.map(|policy| ApplicableLimit {
        scope: LimitScope::ClientIp,
        policy: clamp_to_ceiling(policy, globals.max),
    });

    ApplicableLimits::new(limit.into_iter().collect())
}

fn clamp_to_ceiling(
    policy: RateLimitPolicy,
    ceiling: Option<RateLimitPolicy>,
) -> RateLimitPolicy {
    ceiling.map_or(policy, |max| policy.clamped_to(&max).0)
}

fn route_layer(
    route_limit: Option<RouteRateLimit>,
    ceiling: Option<RateLimitPolicy>,
) -> Option<ApplicableLimit> {
    match route_limit {
        Some(RouteRateLimit::Limited(policy)) => Some(ApplicableLimit {
            scope: LimitScope::Route,
            policy: clamp_to_ceiling(policy, ceiling),
        }),
        Some(RouteRateLimit::Unlimited) => ceiling.map(|max| ApplicableLimit {
            scope: LimitScope::Route,
            policy: max,
        }),
        None => None,
    }
}

fn service_layer(
    route_limit: Option<RouteRateLimit>,
    service_limit: Option<RateLimitPolicy>,
    globals: &GlobalRateLimits,
) -> Option<ApplicableLimit> {
    match route_limit {
        Some(RouteRateLimit::Unlimited) => None,
        _ => service_limit
            .or(globals.default)
            .map(|policy| clamp_to_ceiling(policy, globals.max))
            .or(globals.max)
            .map(|policy| ApplicableLimit {
                scope: LimitScope::Service,
                policy,
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(requests: u32, period_secs: u32) -> RateLimitPolicy {
        RateLimitPolicy::try_from(
            crate::domain::dtos::rate_limit::rate_limit_policy::RateLimitPolicyConfig {
                requests,
                period_secs,
                burst: None,
                shadow: false,
            },
        )
        .unwrap()
    }

    fn scopes(limits: &ApplicableLimits) -> Vec<LimitScope> {
        limits.iter().map(|limit| limit.scope).collect()
    }

    #[test]
    fn route_and_service_both_apply() {
        let globals = GlobalRateLimits::default();
        let limits = resolve_applicable_limits(
            Some(RouteRateLimit::Limited(policy(100, 60))),
            Some(policy(500, 60)),
            &globals,
        );

        assert_eq!(
            scopes(&limits),
            vec![LimitScope::Route, LimitScope::Service]
        );
    }

    #[test]
    fn unlimited_route_leaves_the_service_budget() {
        let globals = GlobalRateLimits {
            max: Some(policy(1000, 60)),
            ..Default::default()
        };
        let limits = resolve_applicable_limits(
            Some(RouteRateLimit::Unlimited),
            Some(policy(300, 60)),
            &globals,
        );

        assert_eq!(scopes(&limits), vec![LimitScope::Route]);
    }

    #[test]
    fn default_budget_applies_to_services_without_limit() {
        let globals = GlobalRateLimits {
            default: Some(policy(300, 60)),
            ..Default::default()
        };
        let limits = resolve_applicable_limits(None, None, &globals);

        assert_eq!(scopes(&limits), vec![LimitScope::Service]);
        assert_eq!(limits.iter().next().unwrap().policy, policy(300, 60));
    }

    #[test]
    fn max_alone_is_the_service_budget() {
        let globals = GlobalRateLimits {
            max: Some(policy(1000, 60)),
            ..Default::default()
        };
        let limits = resolve_applicable_limits(None, None, &globals);

        assert_eq!(scopes(&limits), vec![LimitScope::Service]);
    }

    #[test]
    fn nothing_configured_means_nothing_applies() {
        let limits =
            resolve_applicable_limits(None, None, &GlobalRateLimits::default());

        assert!(limits.is_empty());
    }

    #[test]
    fn max_lowers_a_faster_route_policy() {
        let globals = GlobalRateLimits {
            max: Some(policy(60, 60)),
            ..Default::default()
        };
        let limits = resolve_applicable_limits(
            Some(RouteRateLimit::Limited(policy(100, 60))),
            None,
            &globals,
        );
        let route = limits.iter().next().unwrap();

        assert_eq!(route.policy, policy(60, 60));
    }

    #[test]
    fn five_routes_under_a_service_budget_each_get_two_locks() {
        let globals = GlobalRateLimits::default();
        for _ in 0..5 {
            let limits = resolve_applicable_limits(
                Some(RouteRateLimit::Limited(policy(100, 60))),
                Some(policy(300, 60)),
                &globals,
            );
            assert_eq!(
                scopes(&limits),
                vec![LimitScope::Route, LimitScope::Service]
            );
        }
    }
}

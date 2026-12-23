use crate::domain::dtos::{
    rate_limit::{
        global_rate_limits::GlobalRateLimits, limit_scope::LimitScope,
        policy_clamp_notice::PolicyClampNotice,
        rate_limit_policy::RateLimitPolicy, route_rate_limit::RouteRateLimit,
    },
    service::Service,
};

/// Lists every declared policy that `max` lowers, for the boot warnings.
pub fn list_policy_clamps(
    services: &[Service],
    globals: &GlobalRateLimits,
) -> Vec<PolicyClampNotice> {
    let Some(ceiling) = globals.max else {
        return vec![];
    };
    let global_notices = [
        (globals.default, LimitScope::Service),
        (globals.per_client_ip, LimitScope::ClientIp),
    ]
    .into_iter()
    .filter(|(policy, _)| is_lowered(*policy, ceiling))
    .map(|(_, scope)| notice(scope, None, None));

    let service_notices = services
        .iter()
        .flat_map(|service| service_notices(service, ceiling));

    global_notices.chain(service_notices).collect()
}

fn is_lowered(
    policy: Option<RateLimitPolicy>,
    ceiling: RateLimitPolicy,
) -> bool {
    policy.is_some_and(|policy| policy.clamped_to(&ceiling).1)
}

fn notice(
    scope: LimitScope,
    service: Option<String>,
    route_path: Option<String>,
) -> PolicyClampNotice {
    PolicyClampNotice {
        scope,
        service,
        route_path,
    }
}

fn service_notices(
    service: &Service,
    ceiling: RateLimitPolicy,
) -> Vec<PolicyClampNotice> {
    let service_notice = is_lowered(service.rate_limit, ceiling)
        .then(|| notice(LimitScope::Service, Some(service.name.clone()), None));
    let route_notices =
        service
            .routes
            .iter()
            .filter_map(|route| match route.rate_limit {
                Some(RouteRateLimit::Limited(policy)) => {
                    is_lowered(Some(policy), ceiling).then(|| {
                        notice(
                            LimitScope::Route,
                            Some(service.name.clone()),
                            Some(route.path.clone()),
                        )
                    })
                }
                _ => None,
            });

    service_notice.into_iter().chain(route_notices).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::rate_limit::rate_limit_policy::RateLimitPolicyConfig;
    use crate::domain::dtos::{
        health_check_info::HealthStatus,
        http::Protocol,
        route::Route,
        service::{Service, ServiceHost},
    };
    use uuid::Uuid;

    fn policy(requests: u32, period_secs: u32) -> RateLimitPolicy {
        RateLimitPolicy::try_from(RateLimitPolicyConfig {
            requests,
            period_secs,
            burst: None,
            shadow: false,
        })
        .unwrap()
    }

    fn service(
        name: &str,
        rate_limit: Option<RateLimitPolicy>,
        routes: Vec<Route>,
    ) -> Service {
        Service {
            id: Uuid::nil(),
            name: name.into(),
            host: ServiceHost::Host("localhost:1".into()),
            protocol: Protocol::Http,
            routes,
            health_status: HealthStatus::Unknown,
            health_check_path: "/h".into(),
            rate_limit,
            discoverable: None,
            service_type: None,
            is_context_api: None,
            capabilities: None,
            description: None,
            openapi_path: None,
            secrets: None,
            allowed_sources: None,
            proxy_address: None,
            notifications: None,
        }
    }

    #[test]
    fn nothing_is_listed_without_a_ceiling() {
        let globals = GlobalRateLimits {
            default: Some(policy(1, 60)),
            ..Default::default()
        };

        assert!(list_policy_clamps(
            &[service("svc", Some(policy(999, 1)), vec![])],
            &globals
        )
        .is_empty());
    }

    #[test]
    fn lowered_global_and_service_policies_are_listed() {
        let globals = GlobalRateLimits {
            max: Some(policy(100, 60)),
            default: Some(policy(1000, 60)),
            per_client_ip: Some(policy(1000, 60)),
        };
        let notices = list_policy_clamps(
            &[service("svc", Some(policy(500, 60)), vec![])],
            &globals,
        );

        let scopes: Vec<LimitScope> =
            notices.iter().map(|notice| notice.scope).collect();
        assert_eq!(
            scopes,
            vec![
                LimitScope::Service,
                LimitScope::ClientIp,
                LimitScope::Service
            ]
        );
        assert_eq!(notices[2].service.as_deref(), Some("svc"));
    }
}

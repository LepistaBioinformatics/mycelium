use super::{
    limit_scope::LimitScope, rate_limit_key_context::RateLimitKeyContext,
    rate_limit_policy::RateLimitPolicy,
};

/// Backend key of one limit. The `{tag}` is a Redis Cluster hash tag, so all
/// keys of one decision share a slot.
///
/// ```text
/// {prefix}:{<tag>}:route:{service}:{route_fp}:v{version}:{policy_fp}
/// {prefix}:{<tag>}:service:{service}:v{version}:{policy_fp}
/// {prefix}:{<tag>}:client_ip:v{version}:{policy_fp}
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitKey(String);

impl RateLimitKey {
    pub fn build(
        context: &RateLimitKeyContext,
        scope: LimitScope,
        policy: &RateLimitPolicy,
    ) -> Self {
        let prefix = context.prefix.value();
        let tag = context.subject_tag.value();
        let version = context.key_version;
        let policy_fingerprint = policy.fingerprint();
        let service = &context.service_name;

        Self(match scope {
            LimitScope::ClientIp => format!(
                "{prefix}:{{{tag}}}:client_ip:v{version}:{policy_fingerprint}"
            ),
            LimitScope::Service => format!(
                "{prefix}:{{{tag}}}:service:{service}:v{version}:{policy_fingerprint}"
            ),
            LimitScope::Route => format!(
                "{prefix}:{{{tag}}}:route:{service}:{route}:v{version}:{policy_fingerprint}",
                route = context.route.as_ref().map_or("none", |fp| fp.value()),
            ),
        })
    }

    pub fn value(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::http::HttpMethod;
    use crate::domain::dtos::rate_limit::{
        rate_limit_key_prefix::RateLimitKeyPrefix,
        rate_limit_policy::RateLimitPolicyConfig,
        rate_limit_subject::RateLimitSubject,
        route_fingerprint::RouteFingerprint,
        subject_hashing_key::SubjectHashingKey, subject_tag::SubjectTag,
    };
    use uuid::Uuid;

    fn policy(requests: u32) -> RateLimitPolicy {
        RateLimitPolicy::try_from(RateLimitPolicyConfig {
            requests,
            period_secs: 60,
            burst: None,
            shadow: false,
        })
        .unwrap()
    }

    fn context(
        subject: &RateLimitSubject,
        service: &str,
    ) -> RateLimitKeyContext {
        RateLimitKeyContext {
            prefix: RateLimitKeyPrefix::default(),
            subject_tag: SubjectTag::compute(
                &SubjectHashingKey::new(1, [2; 32]),
                subject,
            )
            .unwrap(),
            key_version: 1,
            service_name: service.into(),
            route: Some(RouteFingerprint::new(
                service,
                "/x",
                &[HttpMethod::Get],
            )),
        }
    }

    #[test]
    fn key_never_carries_identities() {
        let email = "ana@example.com";
        let ip = "203.0.113.7";
        let account = Uuid::from_u128(77);
        let keys = [
            RateLimitKey::build(
                &context(&RateLimitSubject::email(email), "svc"),
                LimitScope::Route,
                &policy(10),
            ),
            RateLimitKey::build(
                &context(
                    &RateLimitSubject::ClientIp(ip.parse().unwrap()),
                    "svc",
                ),
                LimitScope::ClientIp,
                &policy(10),
            ),
            RateLimitKey::build(
                &context(&RateLimitSubject::Account(account), "svc"),
                LimitScope::Service,
                &policy(10),
            ),
        ];

        for key in &keys {
            assert!(!key.value().contains(email));
            assert!(!key.value().contains(ip));
            assert!(!key.value().contains(&account.to_string()));
        }
    }

    #[test]
    fn key_uses_the_service_name_and_changes_with_the_policy() {
        let subject = RateLimitSubject::Account(Uuid::from_u128(1));
        let first = RateLimitKey::build(
            &context(&subject, "billing"),
            LimitScope::Service,
            &policy(10),
        );
        let other_service = RateLimitKey::build(
            &context(&subject, "search"),
            LimitScope::Service,
            &policy(10),
        );
        let other_policy = RateLimitKey::build(
            &context(&subject, "billing"),
            LimitScope::Service,
            &policy(20),
        );

        assert!(first.value().contains(":service:billing:"));
        assert_ne!(first, other_service);
        assert_ne!(first, other_policy);
    }

    #[test]
    fn every_key_of_one_decision_shares_the_tag() {
        let subject = RateLimitSubject::Account(Uuid::from_u128(5));
        let ctx = context(&subject, "svc");
        let route = RateLimitKey::build(&ctx, LimitScope::Route, &policy(10));
        let service =
            RateLimitKey::build(&ctx, LimitScope::Service, &policy(10));

        let tag_of = |key: &RateLimitKey| {
            key.value().split('}').next().unwrap().to_string()
        };
        assert_eq!(tag_of(&route), tag_of(&service));
    }
}

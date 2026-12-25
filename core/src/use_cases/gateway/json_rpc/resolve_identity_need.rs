use crate::domain::dtos::{
    json_rpc::{
        identity_need::IdentityNeed, json_rpc_policy::JsonRpcPolicy,
        matched_json_rpc_rule::MatchedJsonRpcRule,
        profile_filter::ProfileFilter,
    },
    security_group::SecurityGroup,
};

/// Folds the rules of all calls into the one identity to resolve.
pub fn resolve_identity_need(
    matched: &[Option<MatchedJsonRpcRule>],
    policy: &JsonRpcPolicy,
    route_group: &SecurityGroup,
    has_connection_string: bool,
) -> IdentityNeed {
    matched
        .iter()
        .map(|rule| match rule {
            Some(rule) => need_of(rule.group),
            None => need_of_unknown_method(
                every_rule_is_public(policy, route_group),
                has_connection_string,
            ),
        })
        .fold(IdentityNeed::Nothing, IdentityNeed::and)
}

fn need_of(group: &SecurityGroup) -> IdentityNeed {
    match group {
        SecurityGroup::Public => IdentityNeed::Nothing,
        SecurityGroup::Authenticated => IdentityNeed::Login,
        SecurityGroup::Protected => {
            IdentityNeed::Profile(ProfileFilter::Everything)
        }
        SecurityGroup::ProtectedByRoles(roles) => {
            IdentityNeed::Profile(ProfileFilter::roles(roles))
        }
    }
}

/// An unknown method is only revealed after a login, unless the route has
/// nothing to hide. A connection string cannot satisfy a plain login, so it
/// is resolved into a profile.
fn need_of_unknown_method(
    all_public: bool,
    has_connection_string: bool,
) -> IdentityNeed {
    match (all_public, has_connection_string) {
        (true, _) => IdentityNeed::Nothing,
        (false, false) => IdentityNeed::Login,
        (false, true) => IdentityNeed::Profile(ProfileFilter::Everything),
    }
}

fn every_rule_is_public(
    policy: &JsonRpcPolicy,
    route_group: &SecurityGroup,
) -> bool {
    policy.methods.as_slice().iter().all(|rule| {
        matches!(
            rule.group.as_ref().unwrap_or(route_group),
            SecurityGroup::Public
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{
        guest_role::Permission,
        json_rpc::{
            json_rpc_call::JsonRpcCall, json_rpc_envelope::JsonRpcEnvelope,
            json_rpc_method_name::JsonRpcMethodName,
        },
        security_group::PermissionedRole,
    };
    use crate::use_cases::gateway::json_rpc::match_json_rpc_rules;

    fn policy(rules: &str) -> JsonRpcPolicy {
        #[derive(serde::Deserialize)]
        struct Holder {
            policy: JsonRpcPolicy,
        }

        toml::from_str::<Holder>(&format!("policy = {{ methods = [{rules}] }}"))
            .unwrap()
            .policy
    }

    fn batch(methods: &[&str]) -> JsonRpcEnvelope {
        JsonRpcEnvelope::Batch(
            methods
                .iter()
                .map(|method| JsonRpcCall {
                    method: JsonRpcMethodName::try_from(method.to_string())
                        .unwrap(),
                    id: None,
                })
                .collect(),
        )
    }

    const RULES: &str = r#"
        { method = "open", group = "public" },
        { method = "login", group = "authenticated" },
        { method = "full", group = "protected" },
        { method = "read", group = { protectedByRoles = [{ slug = "b" }, { slug = "a" }] } },
        { method = "write", group = { protectedByRoles = [{ slug = "a", permission = "write" }, { slug = "a" }] } },
        { method = "inherited" }
    "#;

    fn need(
        rules: &str,
        route_group: SecurityGroup,
        methods: &[&str],
        connection_string: bool,
    ) -> IdentityNeed {
        let policy = policy(rules);
        let matched =
            match_json_rpc_rules(&batch(methods), &policy, &route_group);

        resolve_identity_need(
            &matched,
            &policy,
            &route_group,
            connection_string,
        )
    }

    fn of(methods: &[&str]) -> IdentityNeed {
        need(RULES, SecurityGroup::Public, methods, false)
    }

    fn role(name: &str, permission: Permission) -> PermissionedRole {
        PermissionedRole {
            name: name.into(),
            permission: Some(permission),
        }
    }

    #[test]
    fn the_strongest_need_wins() {
        use IdentityNeed::{Login, Nothing, Profile};

        assert_eq!(of(&["open", "inherited"]), Nothing);
        assert_eq!(of(&["open", "login"]), Login);
        assert_eq!(
            of(&["read", "full", "login"]),
            Profile(ProfileFilter::Everything)
        );
    }

    #[test]
    fn roles_are_a_sorted_union_without_repeats() {
        assert_eq!(
            of(&["write", "read", "login"]),
            IdentityNeed::Profile(ProfileFilter::Roles(vec![
                role("a", Permission::Read),
                role("a", Permission::Write),
                role("b", Permission::Read),
            ]))
        );
    }

    #[test]
    fn an_unknown_method_asks_for_a_login_unless_all_is_public() {
        let public = r#"{ method = "open" }"#;

        assert_eq!(
            need(public, SecurityGroup::Public, &["x"], true),
            IdentityNeed::Nothing
        );
        assert_eq!(
            need(public, SecurityGroup::Protected, &["x"], false),
            IdentityNeed::Login
        );
        assert_eq!(of(&["x"]), IdentityNeed::Login);
        assert_eq!(
            need(RULES, SecurityGroup::Public, &["x"], true),
            IdentityNeed::Profile(ProfileFilter::Everything)
        );
    }
}

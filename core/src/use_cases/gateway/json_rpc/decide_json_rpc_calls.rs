//! The only place that says whether a call passes.

use super::{
    profile_holds_any_role::profile_holds_any_role,
    restrict_roles_to_connection_string::restrict_roles_to_connection_string,
};
use crate::domain::dtos::{
    json_rpc::{
        caller_identity::CallerIdentity,
        json_rpc_call_decision::JsonRpcCallDecision,
        matched_json_rpc_rule::MatchedJsonRpcRule,
    },
    security_group::{PermissionedRole, SecurityGroup},
};

/// One decision per call, each against its own rule and never against the
/// merged roles of the request.
pub fn decide_json_rpc_calls(
    matched: &[Option<MatchedJsonRpcRule>],
    identity: CallerIdentity,
) -> Vec<JsonRpcCallDecision> {
    matched
        .iter()
        .map(|rule| match rule {
            Some(rule) => decide(rule.group, identity),
            None => JsonRpcCallDecision::MethodNotFound,
        })
        .collect()
}

fn decide(
    group: &SecurityGroup,
    identity: CallerIdentity,
) -> JsonRpcCallDecision {
    use CallerIdentity::{
        Anonymous, ConnectionStringProfile, Email, TokenProfile,
    };
    use JsonRpcCallDecision::{Allowed, AuthenticationRequired};

    match (group, identity) {
        (SecurityGroup::Public, _) => Allowed,
        (SecurityGroup::Authenticated, Email | TokenProfile(_)) => Allowed,
        // Refused alone today, so a batch must not give more.
        (
            SecurityGroup::Authenticated,
            Anonymous | ConnectionStringProfile { .. },
        ) => AuthenticationRequired,
        (
            SecurityGroup::Protected,
            TokenProfile(_) | ConnectionStringProfile { .. },
        ) => Allowed,
        (SecurityGroup::Protected, Anonymous | Email) => AuthenticationRequired,
        (SecurityGroup::ProtectedByRoles(_), Anonymous | Email) => {
            AuthenticationRequired
        }
        (SecurityGroup::ProtectedByRoles(roles), TokenProfile(profile)) => {
            allowed_if(profile_holds_any_role(profile, roles))
        }
        (
            SecurityGroup::ProtectedByRoles(roles),
            ConnectionStringProfile { profile, scope },
        ) => allowed_if(holds_within_scope(profile, roles, scope)),
    }
}

/// An empty intersection is a denial, for staff too.
fn holds_within_scope(
    profile: &crate::domain::dtos::profile::Profile,
    roles: &[PermissionedRole],
    scope: Option<&[PermissionedRole]>,
) -> bool {
    let reachable = restrict_roles_to_connection_string(roles, scope);

    !reachable.is_empty() && profile_holds_any_role(profile, &reachable)
}

fn allowed_if(holds: bool) -> JsonRpcCallDecision {
    match holds {
        true => JsonRpcCallDecision::Allowed,
        false => JsonRpcCallDecision::PermissionDenied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{
        guest_role::Permission,
        json_rpc::json_rpc_method_pattern::JsonRpcMethodPattern,
        profile::{LicensedResource, LicensedResources, Profile},
    };
    use JsonRpcCallDecision::{
        Allowed, AuthenticationRequired, MethodNotFound, PermissionDenied,
    };

    fn license(role: &str, perm: Permission) -> LicensedResource {
        LicensedResource {
            acc_id: uuid::Uuid::new_v4(),
            sys_acc: false,
            tenant_id: uuid::Uuid::new_v4(),
            acc_name: "account".into(),
            role: role.into(),
            role_id: uuid::Uuid::new_v4(),
            perm,
            verified: true,
            permit_flags: None,
            deny_flags: None,
        }
    }

    fn profile(licenses: Vec<LicensedResource>) -> Profile {
        let mut profile = Profile::default();
        profile.licensed_resources = Some(LicensedResources::Records(licenses));
        profile
    }

    fn roles(name: &str, permission: Permission) -> SecurityGroup {
        SecurityGroup::ProtectedByRoles(vec![PermissionedRole {
            name: name.into(),
            permission: Some(permission),
        }])
    }

    fn decide_one(
        group: &SecurityGroup,
        identity: CallerIdentity,
    ) -> JsonRpcCallDecision {
        let pattern = JsonRpcMethodPattern::Any;

        decide_json_rpc_calls(
            &[Some(MatchedJsonRpcRule {
                pattern: &pattern,
                group,
            })],
            identity,
        )[0]
    }

    #[test]
    fn every_group_against_every_identity() {
        let holder = profile(vec![license("admin", Permission::Read)]);
        let by_roles = roles("admin", Permission::Read);
        let identities = [
            CallerIdentity::Anonymous,
            CallerIdentity::Email,
            CallerIdentity::TokenProfile(&holder),
            CallerIdentity::ConnectionStringProfile {
                profile: &holder,
                scope: None,
            },
        ];
        let no = AuthenticationRequired;
        let table = [
            (SecurityGroup::Public, [Allowed; 4]),
            (SecurityGroup::Authenticated, [no, Allowed, Allowed, no]),
            (SecurityGroup::Protected, [no, no, Allowed, Allowed]),
            (by_roles, [no, no, Allowed, Allowed]),
        ];

        for (group, expected) in table {
            for (identity, expected) in identities.iter().zip(expected) {
                assert_eq!(
                    decide_one(&group, *identity),
                    expected,
                    "{group:?} {identity:?}"
                );
            }
        }
    }

    #[test]
    fn a_method_without_rule_is_not_found_for_anyone() {
        let mut staff = Profile::default();
        staff.is_staff = true;

        for identity in [
            CallerIdentity::Anonymous,
            CallerIdentity::Email,
            CallerIdentity::TokenProfile(&staff),
        ] {
            assert_eq!(
                decide_json_rpc_calls(&[None], identity),
                vec![MethodNotFound]
            );
        }
    }

    /// The union of the two rules would pass; the second call alone does not.
    #[test]
    fn a_call_never_rides_on_the_roles_of_another() {
        let reader = profile(vec![license("reader", Permission::Read)]);
        let pattern = JsonRpcMethodPattern::Any;
        let (read, admin) = (
            roles("reader", Permission::Read),
            roles("admin", Permission::Read),
        );
        let matched = [&read, &admin].map(|group| {
            Some(MatchedJsonRpcRule {
                pattern: &pattern,
                group,
            })
        });

        assert_eq!(
            decide_json_rpc_calls(
                &matched,
                CallerIdentity::TokenProfile(&reader)
            ),
            vec![Allowed, PermissionDenied]
        );
    }

    #[test]
    fn a_scoped_connection_string_stays_scoped() {
        let owner = profile(vec![
            license("reader", Permission::Read),
            license("admin", Permission::Read),
        ]);
        let mut staff = owner.clone();
        staff.is_staff = true;
        let scope = [PermissionedRole {
            name: "reader".into(),
            permission: Some(Permission::Read),
        }];
        let admin = roles("admin", Permission::Read);

        for holder in [&owner, &staff] {
            let scoped = CallerIdentity::ConnectionStringProfile {
                profile: holder,
                scope: Some(&scope),
            };
            assert_eq!(decide_one(&admin, scoped), PermissionDenied);
        }
        let free = CallerIdentity::ConnectionStringProfile {
            profile: &owner,
            scope: None,
        };
        assert_eq!(decide_one(&admin, free), Allowed);
    }

    #[test]
    fn permission_and_acceptance_are_respected() {
        let reader = profile(vec![license("a", Permission::Read)]);
        let writer = profile(vec![license("a", Permission::Write)]);
        let pending = profile(vec![LicensedResource {
            verified: false,
            ..license("a", Permission::Write)
        }])
        .requiring_accepted_licenses();
        let decide_for = |permission, holder| {
            decide_one(
                &roles("a", permission),
                CallerIdentity::TokenProfile(holder),
            )
        };

        assert_eq!(decide_for(Permission::Write, &reader), PermissionDenied);
        assert_eq!(decide_for(Permission::Read, &writer), Allowed);
        assert_eq!(decide_for(Permission::Read, &pending), PermissionDenied);
    }
}

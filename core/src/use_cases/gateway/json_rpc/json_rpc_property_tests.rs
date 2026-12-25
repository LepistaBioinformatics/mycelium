//! Properties that must hold for any input.

use super::{
    decide_json_rpc_calls, match_json_rpc_rules, parse_json_rpc_envelope,
};
use crate::domain::dtos::{
    guest_role::Permission,
    json_rpc::{
        caller_identity::CallerIdentity,
        json_rpc_call::JsonRpcCall,
        json_rpc_call_decision::JsonRpcCallDecision,
        json_rpc_envelope::JsonRpcEnvelope,
        json_rpc_method_name::JsonRpcMethodName,
        json_rpc_method_pattern::{JsonRpcMethodPattern, SEPARATORS},
        json_rpc_method_rule::JsonRpcMethodRule,
        json_rpc_method_rules::JsonRpcMethodRules,
        json_rpc_policy::JsonRpcPolicy,
        max_batch_size::MaxBatchSize,
    },
    profile::{LicensedResource, LicensedResources, Profile},
    rate_limit::gcra_parameters::GcraParameters,
    security_group::{PermissionedRole, SecurityGroup},
};

use proptest::prelude::*;
use serde_json::{json, Value};
use std::sync::Arc;

const ROLES: [&str; 3] = ["reader", "writer", "admin"];

/// An accepted envelope says what `serde_json::Value` says about the body.
fn assert_agrees_with_value(body: &[u8]) {
    let Ok(envelope) = parse_json_rpc_envelope(body, MaxBatchSize::default())
    else {
        return;
    };
    let value: Value = serde_json::from_slice(body).unwrap();
    let items = match &value {
        Value::Array(items) => items.iter().collect(),
        single => vec![single],
    };

    assert_eq!(envelope.calls().len(), items.len());
    for (call, item) in envelope.calls().iter().zip(items) {
        assert_eq!(item["method"], json!(call.method.as_str()));
        assert_eq!(
            item.get("id").cloned(),
            call.id.as_ref().map(|id| serde_json::to_value(id).unwrap())
        );
    }
}

fn name() -> impl Strategy<Value = String> {
    "[ab]{1,2}([._/][ab]{0,2}){0,3}"
}

fn pattern() -> impl Strategy<Value = String> {
    prop_oneof![
        name(),
        "[ab]{1,2}([._/][ab]{1,2}){0,2}[._/]\\*",
        Just("*".to_string()),
    ]
}

fn group() -> impl Strategy<Value = SecurityGroup> {
    prop_oneof![
        Just(SecurityGroup::Public),
        Just(SecurityGroup::Authenticated),
        Just(SecurityGroup::Protected),
        (0..3usize, any::<bool>()).prop_map(|(role, write)| {
            SecurityGroup::ProtectedByRoles(vec![PermissionedRole {
                name: ROLES[role].into(),
                permission: Some(permission(write)),
            }])
        }),
    ]
}

fn permission(write: bool) -> Permission {
    match write {
        true => Permission::Write,
        false => Permission::Read,
    }
}

fn rules() -> impl Strategy<Value = Vec<JsonRpcMethodRule>> {
    prop::collection::btree_map(pattern(), group(), 1..8).prop_map(|map| {
        map.into_iter()
            .map(|(pattern, group)| JsonRpcMethodRule {
                pattern: JsonRpcMethodPattern::try_from(pattern).unwrap(),
                group: Some(group),
            })
            .collect()
    })
}

fn policy(rules: Vec<JsonRpcMethodRule>) -> JsonRpcPolicy {
    JsonRpcPolicy {
        max_body_bytes: Default::default(),
        max_batch_size: Default::default(),
        methods: Arc::new(JsonRpcMethodRules::try_from(rules).unwrap()),
    }
}

fn batch(names: &[String]) -> JsonRpcEnvelope {
    JsonRpcEnvelope::Batch(
        names
            .iter()
            .map(|name| JsonRpcCall {
                method: JsonRpcMethodName::try_from(name.clone()).unwrap(),
                id: None,
            })
            .collect(),
    )
}

fn profile() -> impl Strategy<Value = Profile> {
    prop::collection::vec((0..3usize, any::<bool>()), 0..3).prop_map(
        |licenses| {
            let mut profile = Profile::default();
            profile.licensed_resources = Some(LicensedResources::Records(
                licenses
                    .into_iter()
                    .map(|(role, write)| LicensedResource {
                        acc_id: Default::default(),
                        sys_acc: false,
                        tenant_id: Default::default(),
                        acc_name: "a".into(),
                        role: ROLES[role].into(),
                        role_id: Default::default(),
                        perm: permission(write),
                        verified: true,
                        permit_flags: None,
                        deny_flags: None,
                    })
                    .collect(),
            ));
            profile
        },
    )
}

/// Every rule tried one by one: exact, then the longest prefix, then `*`.
fn naive_rule<'a>(
    rules: &'a [JsonRpcMethodRule],
    name: &str,
) -> Option<&'a JsonRpcMethodRule> {
    let exact = rules.iter().find(|rule| {
        matches!(&rule.pattern,
            JsonRpcMethodPattern::Exact(exact) if exact.as_str() == name)
    });
    let prefix = rules
        .iter()
        .filter_map(|rule| match &rule.pattern {
            JsonRpcMethodPattern::Prefix(prefix)
                if name.len() > prefix.len() && name.starts_with(prefix) =>
            {
                assert!(prefix.ends_with(SEPARATORS));
                Some((prefix.len(), rule))
            }
            _ => None,
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, rule)| rule);

    exact.or(prefix).or_else(|| {
        rules
            .iter()
            .find(|rule| rule.pattern == JsonRpcMethodPattern::Any)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn the_reader_never_panics(body in prop::collection::vec(any::<u8>(), 0..256)) {
        assert_agrees_with_value(&body);
    }

    #[test]
    fn one_changed_byte_is_refused_or_still_agrees(
        position in any::<prop::sample::Index>(),
        byte in any::<u8>(),
        action in 0..3u8,
    ) {
        let mut body = br#"[{"jsonrpc":"2.0","method":"user.get","id":1,"params":{"a":[1]}},{"jsonrpc":"2.0","method":"a"}]"#.to_vec();
        let at = position.index(body.len());
        match action {
            0 => body[at] = byte,
            1 => { body.remove(at); }
            _ => body.insert(at, byte),
        }

        assert_agrees_with_value(&body);
    }

    #[test]
    fn lookup_matches_a_naive_search(rules in rules(), name in name()) {
        let compiled = JsonRpcMethodRules::try_from(rules.clone()).unwrap();
        let method = JsonRpcMethodName::try_from(name.clone()).unwrap();

        prop_assert_eq!(compiled.rule_for(&method), naive_rule(&rules, &name));
    }

    #[test]
    fn writing_order_changes_no_decision(
        rules in rules(),
        names in prop::collection::vec(name(), 1..5),
        holder in profile(),
    ) {
        let mut reversed = rules.clone();
        reversed.reverse();
        let identity = CallerIdentity::TokenProfile(&holder);
        let envelope = batch(&names);
        let decisions = |rules| {
            let policy = policy(rules);
            let matched = match_json_rpc_rules(
                &envelope, &policy, &SecurityGroup::Protected,
            );
            decide_json_rpc_calls(&matched, identity)
        };

        prop_assert_eq!(decisions(rules), decisions(reversed));
    }

    #[test]
    fn an_allowed_batch_means_every_call_passes_alone(
        rules in rules(),
        names in prop::collection::vec(name(), 1..5),
        holder in profile(),
    ) {
        let policy = policy(rules);
        let identity = CallerIdentity::TokenProfile(&holder);
        let decide = |names: &[String]| {
            let envelope = batch(names);
            let matched = match_json_rpc_rules(
                &envelope, &policy, &SecurityGroup::Protected,
            );
            decide_json_rpc_calls(&matched, identity)
        };
        let allowed = |decisions: &[JsonRpcCallDecision]| {
            decisions.iter().all(|d| *d == JsonRpcCallDecision::Allowed)
        };

        if allowed(&decide(&names)) {
            for name in &names {
                let method =
                    JsonRpcMethodName::try_from(name.clone()).unwrap();
                prop_assert!(policy.methods.rule_for(&method).is_some());
                prop_assert!(allowed(&decide(std::slice::from_ref(name))));
            }
        }
    }

    #[test]
    fn a_weight_equals_that_many_single_requests(
        interval in 1..1_000u64,
        burst in 1..50u64,
        weight in 1..60u64,
        spent in 0..60u64,
    ) {
        let single = GcraParameters {
            interval_us: interval,
            tolerance_us: interval * burst,
            cost_us: interval,
        };
        let heavy = GcraParameters {
            cost_us: interval * weight,
            ..single
        };
        let now = 1_000_000;
        let before = (0..spent).fold(None, |tat, _| {
            Some(single.evaluate(now, tat).new_tat_us)
        });

        let mut tat = before;
        let mut all_passed = true;
        let mut last = None;
        for _ in 0..weight {
            let step = single.evaluate(now, tat);
            all_passed &= step.allowed;
            tat = Some(step.new_tat_us);
            last = Some(step);
        }
        let step = heavy.evaluate(now, before);

        prop_assert_eq!(step.allowed, all_passed);
        if all_passed {
            prop_assert_eq!(Some(step.remaining), last.map(|s| s.remaining));
            prop_assert_eq!(Some(step.new_tat_us), tat);
        }
        if weight > burst {
            prop_assert!(!step.allowed);
        }
    }
}

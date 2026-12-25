use super::{
    json_rpc_method_name::JsonRpcMethodName,
    json_rpc_method_pattern::JsonRpcMethodPattern,
    json_rpc_method_rule::JsonRpcMethodRule,
};

use std::collections::HashMap;

/// The rules of one route, compiled once for lookup.
///
/// The most specific rule wins (exact name, longest prefix, `*`), whatever
/// the order they were written in. Lookup cost depends on the length of the
/// name, not on the number of rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JsonRpcMethodRules {
    rules: Vec<JsonRpcMethodRule>,
    exact: HashMap<String, usize>,
    prefixes: HashMap<String, usize>,
    /// Distinct prefix lengths, longest first.
    prefix_lengths: Vec<usize>,
    any: Option<usize>,
}

impl JsonRpcMethodRules {
    /// The rules in the order they were written.
    pub fn as_slice(&self) -> &[JsonRpcMethodRule] {
        &self.rules
    }

    pub fn rule_for(
        &self,
        method: &JsonRpcMethodName,
    ) -> Option<&JsonRpcMethodRule> {
        let name = method.as_str();

        self.exact
            .get(name)
            .copied()
            .or_else(|| self.longest_prefix_of(name))
            .or(self.any)
            .map(|index| &self.rules[index])
    }

    /// Only the lengths the rules have are tried, so a name made of
    /// separators costs the same as any other.
    fn longest_prefix_of(&self, name: &str) -> Option<usize> {
        self.prefix_lengths
            .iter()
            .filter(|length| **length < name.len())
            .find_map(|length| self.prefixes.get(name.get(..*length)?).copied())
    }

    fn sorted_prefix_lengths(&self) -> Vec<usize> {
        let mut lengths =
            self.prefixes.keys().map(String::len).collect::<Vec<_>>();
        lengths.sort_unstable_by(|a, b| b.cmp(a));
        lengths.dedup();

        lengths
    }

    fn index(&mut self, rule: JsonRpcMethodRule) -> Result<(), String> {
        let position = self.rules.len();
        let previous = match &rule.pattern {
            JsonRpcMethodPattern::Exact(name) => {
                self.exact.insert(name.as_str().to_string(), position)
            }
            JsonRpcMethodPattern::Prefix(prefix) => {
                self.prefixes.insert(prefix.clone(), position)
            }
            JsonRpcMethodPattern::Any => self.any.replace(position),
        };
        if previous.is_some() {
            return Err(format!("repeated method pattern '{}'", rule.pattern));
        }
        self.rules.push(rule);

        Ok(())
    }
}

impl TryFrom<Vec<JsonRpcMethodRule>> for JsonRpcMethodRules {
    type Error = String;

    fn try_from(rules: Vec<JsonRpcMethodRule>) -> Result<Self, Self::Error> {
        let mut compiled = Self::default();
        for rule in rules {
            compiled.index(rule)?;
        }

        compiled.prefix_lengths = compiled.sorted_prefix_lengths();

        Ok(compiled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(pattern: &str) -> JsonRpcMethodRule {
        JsonRpcMethodRule {
            pattern: JsonRpcMethodPattern::try_from(pattern.to_string())
                .unwrap(),
            group: None,
        }
    }

    fn matched(rules: &JsonRpcMethodRules, name: &str) -> Option<String> {
        let name = JsonRpcMethodName::try_from(name.to_string()).unwrap();

        rules.rule_for(&name).map(|rule| rule.pattern.to_string())
    }

    #[test]
    fn the_most_specific_rule_wins_in_any_writing_order() {
        let mut patterns = ["*", "v2.*", "v2.user.*", "v2.user.get"];
        for _ in 0..patterns.len() {
            patterns.rotate_left(1);
            let rules = JsonRpcMethodRules::try_from(
                patterns.iter().map(|p| rule(p)).collect::<Vec<_>>(),
            )
            .unwrap();

            let found = |name| matched(&rules, name).unwrap();
            assert_eq!(found("v2.user.get"), "v2.user.get");
            assert_eq!(found("v2.user.add"), "v2.user.*");
            assert_eq!(found("v2.group.add"), "v2.*");
            assert_eq!(found("v1.user.get"), "*");
        }
    }

    #[test]
    fn a_prefix_needs_something_after_the_separator() {
        let rules = JsonRpcMethodRules::try_from(vec![rule("user.*")]).unwrap();

        for name in ["user", "user.", "userAdmin.delete"] {
            assert_eq!(matched(&rules, name), None, "{name}");
        }
        for name in ["user.a", "user.a.b", "user.."] {
            assert_eq!(matched(&rules, name).as_deref(), Some("user.*"));
        }
    }

    #[test]
    fn a_repeated_pattern_is_refused_and_named() {
        for pattern in ["user.get", "user.*", "*"] {
            let error = JsonRpcMethodRules::try_from(vec![
                rule(pattern),
                rule(pattern),
            ])
            .unwrap_err();

            assert!(error.contains(pattern), "{error}");
        }
    }
}

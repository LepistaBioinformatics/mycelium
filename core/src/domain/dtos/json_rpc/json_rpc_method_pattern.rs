use super::json_rpc_method_name::JsonRpcMethodName;

use std::fmt;

const WILDCARD: char = '*';

/// The characters that split a method name into segments.
pub const SEPARATORS: [char; 5] = ['.', '/', ':', '-', '_'];

/// What a rule matches: one exact name, every name under a prefix, or all.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum JsonRpcMethodPattern {
    Exact(JsonRpcMethodName),

    /// The text before the `*`, separator included: `user.` for `user.*`.
    Prefix(String),

    Any,
}

impl TryFrom<String> for JsonRpcMethodPattern {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let name = JsonRpcMethodName::try_from(value)?;
        if name.as_str() == "*" {
            return Ok(Self::Any);
        }
        let Some(prefix) = name.as_str().strip_suffix(WILDCARD) else {
            return match name.as_str().contains(WILDCARD) {
                true => Err(misplaced_wildcard(name.as_str())),
                false => Ok(Self::Exact(name)),
            };
        };
        if !prefix.ends_with(SEPARATORS) || prefix.contains(WILDCARD) {
            return Err(misplaced_wildcard(name.as_str()));
        }

        Ok(Self::Prefix(prefix.to_string()))
    }
}

fn misplaced_wildcard(pattern: &str) -> String {
    format!(
        "invalid pattern '{pattern}': `*` goes alone or at the end, right \
         after one of `.` `/` `:` `-` `_`"
    )
}

impl fmt::Display for JsonRpcMethodPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exact(name) => f.write_str(name.as_str()),
            Self::Prefix(prefix) => write!(f, "{prefix}*"),
            Self::Any => f.write_str("*"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(value: &str) -> Result<JsonRpcMethodPattern, String> {
        JsonRpcMethodPattern::try_from(value.to_string())
    }

    #[test]
    fn accepts_the_three_forms() {
        for pattern in [
            "user.create",
            "user.*",
            "v2.user.*",
            "tools/*",
            "eth_*",
            "a:b:*",
            "a-*",
            "*",
        ] {
            let parsed = parse(pattern).unwrap();

            assert_eq!(parsed.to_string(), pattern);
        }
    }

    #[test]
    fn refuses_a_wildcard_anywhere_else() {
        for pattern in ["user*", "*.get", "user.*.get", "**", "user.**"] {
            assert!(parse(pattern).is_err(), "{pattern}");
        }
    }
}

use serde::{Deserialize, Serialize};
use std::fmt::{self, Display};
use utoipa::ToSchema;

/// RFC 6838 `restricted-name-chars` besides letters and digits. A subset of
/// what lettre's parser accepts, so a type valid here never fails later in
/// the dispatcher.
const MIME_RESTRICTED_NAME_SYMBOLS: &[u8] = b"!#$&-^_.+";

/// Longest accepted `type` or `subtype` (RFC 6838).
const MAX_MIME_TOKEN_LENGTH: usize = 127;

/// A MIME type or a family of them: `type/subtype`, `type/*` or `*/*`
///
/// Stored lowercase, without parameters. Used by the service attachment
/// allow and deny lists.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, example = "application/pdf")]
pub struct MimeTypePattern(String);

impl MimeTypePattern {
    /// Build a pattern from a literal known to be valid (gateway defaults).
    pub(crate) fn from_trusted(pattern: &str) -> Self {
        Self(pattern.to_owned())
    }

    /// Whether `essence` (a lowercase concrete `type/subtype`) belongs to
    /// this pattern.
    pub fn matches(&self, essence: &str) -> bool {
        let Some((pattern_type, pattern_subtype)) = self.0.split_once('/')
        else {
            return false;
        };

        let Some((main_type, subtype)) = essence.split_once('/') else {
            return false;
        };

        (pattern_type == "*" || pattern_type == main_type)
            && (pattern_subtype == "*" || pattern_subtype == subtype)
    }
}

impl TryFrom<String> for MimeTypePattern {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let pattern = value.to_ascii_lowercase();

        if !is_valid_pattern(&pattern) {
            return Err(format!(
                "{value} is not a MIME type pattern (type/subtype, type/* \
                 or */*)"
            ));
        }

        Ok(Self(pattern))
    }
}

impl From<MimeTypePattern> for String {
    fn from(pattern: MimeTypePattern) -> Self {
        pattern.0
    }
}

impl Display for MimeTypePattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The lowercase essence of a concrete MIME type, or `None` when `value` is
/// not a bare `type/subtype` (parameters and wildcards are refused).
pub fn concrete_mime_type_essence(value: &str) -> Option<String> {
    let (main_type, subtype) = value.split_once('/')?;

    if !is_concrete_token(main_type) || !is_concrete_token(subtype) {
        return None;
    }

    Some(value.to_ascii_lowercase())
}

fn is_valid_pattern(pattern: &str) -> bool {
    match pattern.split_once('/') {
        Some(("*", "*")) => true,
        Some((main_type, "*")) => is_concrete_token(main_type),
        Some((main_type, subtype)) => {
            is_concrete_token(main_type) && is_concrete_token(subtype)
        }
        None => false,
    }
}

/// An RFC 6838 `restricted-name`: starts with a letter or digit.
fn is_concrete_token(token: &str) -> bool {
    token.len() <= MAX_MIME_TOKEN_LENGTH
        && token
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && token.bytes().all(is_restricted_name_byte)
}

fn is_restricted_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || MIME_RESTRICTED_NAME_SYMBOLS.contains(&byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(value: &str) -> MimeTypePattern {
        MimeTypePattern::try_from(value.to_string()).unwrap()
    }

    #[test]
    fn accepts_concrete_family_and_any_patterns() {
        assert_eq!(pattern("Application/PDF").to_string(), "application/pdf");
        assert_eq!(pattern("image/*").to_string(), "image/*");
        assert_eq!(pattern("*/*").to_string(), "*/*");
    }

    #[test]
    fn rejects_malformed_patterns() {
        for value in [
            "",
            "pdf",
            "*/pdf",
            "application/",
            "/pdf",
            "text/plain; charset=utf-8",
            "text/pl ain",
            "text/plain\r\nBcc: x@example.com",
            "a/b/c",
        ] {
            assert!(
                MimeTypePattern::try_from(value.to_string()).is_err(),
                "{value:?}"
            );
        }
    }

    #[test]
    fn matches_by_type_and_subtype() {
        assert!(pattern("application/pdf").matches("application/pdf"));
        assert!(!pattern("application/pdf").matches("application/zip"));
        assert!(pattern("image/*").matches("image/png"));
        assert!(!pattern("image/*").matches("text/png"));
        assert!(pattern("*/*").matches("text/html"));
    }

    #[test]
    fn concrete_essence_refuses_parameters_and_wildcards() {
        assert_eq!(
            concrete_mime_type_essence("Text/CSV").as_deref(),
            Some("text/csv")
        );

        for value in [
            "text/csv; charset=utf-8",
            "text/*",
            "*/*",
            "text",
            "text/csv\r\nX-Evil: 1",
            "text/{csv}",
            "text/.csv",
        ] {
            assert!(concrete_mime_type_essence(value).is_none(), "{value:?}");
        }
    }

    #[test]
    fn deserializes_through_validation() {
        let parsed: Result<MimeTypePattern, _> =
            serde_json::from_value(serde_json::json!("not a type"));

        assert!(parsed.is_err());
    }
}

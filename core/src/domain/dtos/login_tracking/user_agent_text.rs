use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const MAX_USER_AGENT_BYTES: usize = 512;

/// Raw `User-Agent` header, truncated to 512 bytes on a UTF-8 boundary
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(from = "String", into = "String")]
pub struct UserAgentText(String);

impl UserAgentText {
    pub fn new(value: &str) -> Self {
        Self(truncate_on_char_boundary(value, MAX_USER_AGENT_BYTES).to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for UserAgentText {
    fn from(value: String) -> Self {
        Self::new(&value)
    }
}

impl From<UserAgentText> for String {
    fn from(value: UserAgentText) -> Self {
        value.0
    }
}

fn truncate_on_char_boundary(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }

    let end = (0..=max_bytes)
        .rev()
        .find(|index| value.is_char_boundary(*index))
        .unwrap_or(0);

    &value[..end]
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_values_are_kept() {
        assert_eq!(UserAgentText::new("Mozilla/5.0").as_str(), "Mozilla/5.0");
    }

    #[test]
    fn long_values_are_truncated_to_512_bytes() {
        let value = "a".repeat(600);

        assert_eq!(UserAgentText::new(&value).as_str().len(), 512);
    }

    #[test]
    fn truncation_never_splits_a_character() {
        // `é` is 2 bytes: 511 ASCII bytes push it across the 512 limit.
        let value = format!("{}é tail", "a".repeat(511));

        let text = UserAgentText::new(&value);

        assert_eq!(text.as_str().len(), 511);
        assert!(text.as_str().chars().all(|character| character == 'a'));
    }

    #[test]
    fn deserialization_truncates_too() {
        let json = serde_json::to_string(&"b".repeat(700)).unwrap();

        let text: UserAgentText = serde_json::from_str(&json).unwrap();

        assert_eq!(text.as_str().len(), 512);
    }
}

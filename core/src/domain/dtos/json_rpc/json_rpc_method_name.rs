const MAX_LENGTH: usize = 256;

/// A method name, or the text of a rule pattern: printable ASCII (`0x21` to
/// `0x7E`), 1 to 256 characters.
///
/// Refusing everything else keeps look-alike and invisible characters from
/// reaching a service that could normalize them into another method.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JsonRpcMethodName(String);

impl JsonRpcMethodName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for JsonRpcMethodName {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty() || value.len() > MAX_LENGTH {
            return Err(format!(
                "a method name needs 1 to {MAX_LENGTH} characters"
            ));
        }
        if !value.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("a method name takes printable ASCII only".into());
        }

        Ok(Self(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(value: &str) -> Result<JsonRpcMethodName, String> {
        JsonRpcMethodName::try_from(value.to_string())
    }

    #[test]
    fn accepts_printable_ascii_up_to_the_limit() {
        for name in ["user.get", "tools/call", "eth_call", "a!~", "*"] {
            assert!(parse(name).is_ok(), "{name}");
        }
        assert!(parse(&"a".repeat(256)).is_ok());
    }

    #[test]
    fn refuses_empty_long_and_non_ascii_names() {
        let long = "a".repeat(257);
        for name in [
            "",
            long.as_str(),
            "user get",
            "usuário",
            "\u{0430}dmin",
            "admin\u{200b}",
            "admin\0",
        ] {
            assert!(parse(name).is_err(), "{name:?}");
        }
    }
}

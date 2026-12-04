use serde_json::Value;
use std::{env::var, fs::read_to_string, io};

/// Names the file that replaces the Redoc configuration built into the binary
const REDOC_CONFIG_FILE_ENV: &str = "UTOIPA_REDOC_CONFIG_FILE";

/// The configuration shipped with the gateway, compiled into the binary
const BUILT_IN_REDOC_CONFIG: &str = include_str!("redoc.config.json");

/// The Redoc configuration of the API documentation page
///
/// The file named by `UTOIPA_REDOC_CONFIG_FILE` when the variable is set,
/// otherwise the configuration built into the binary. The gateway used to
/// fall back to a path relative to the working directory, which only exists
/// inside the source tree: started anywhere else, every worker panicked.
/// A file that was asked for and cannot be read or parsed refuses the boot
/// with an error instead.
///
pub(crate) fn load_redoc_config() -> io::Result<Value> {
    let Ok(path) = var(REDOC_CONFIG_FILE_ENV) else {
        return parse_redoc_config(BUILT_IN_REDOC_CONFIG, "built-in");
    };

    let content = read_to_string(&path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("{REDOC_CONFIG_FILE_ENV} ({path}) cannot be read: {err}"),
        )
    })?;

    parse_redoc_config(&content, &path)
}

fn parse_redoc_config(content: &str, origin: &str) -> io::Result<Value> {
    serde_json::from_str(content).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Redoc configuration ({origin}) is not JSON: {err}"),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_configuration_is_valid() {
        let config = parse_redoc_config(BUILT_IN_REDOC_CONFIG, "built-in");

        assert!(config.unwrap().is_object());
    }

    #[test]
    fn an_unparseable_configuration_is_an_error_not_a_panic() {
        let error = parse_redoc_config("{ not json", "test").unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("test"));
    }
}

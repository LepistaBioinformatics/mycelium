//! A `jsonRpc` block that would be ignored stops the boot.
//!
//! Unknown keys are ignored by the loader, so a typo or a block in the wrong
//! place would leave the route open with no sign of it.

use mycelium_base::utils::errors::{creation_err, MappedErrors};
use toml::{Table, Value};

/// The spellings `Route` reads.
const ACCEPTED: [&str; 5] =
    ["jsonRpc", "jsonrpc", "jsonRPC", "json_rpc", "json-rpc"];
const LETTERS: &str = "jsonrpc";
const TYPO_DISTANCE: usize = 2;
const ROUTE_LISTS: [&str; 2] = ["path", "routes"];
const HOW_TO_WRITE: &str =
    "write `jsonRpc = { ... }` inline, inside [[<service>.path]]";

/// `content` is the configuration after the preprocessing.
pub(super) fn refuse_misplaced_json_rpc(
    content: &str,
) -> Result<(), MappedErrors> {
    let config: Table = toml::from_str(content).map_err(|err| {
        creation_err(format!("Could not parse config file: {err}"))
    })?;

    for (name, value) in &config {
        if name != "api" {
            check_outside_the_services(name, value)?;
        }
    }
    let Some(Value::Table(services)) =
        config.get("api").and_then(|api| api.get("services"))
    else {
        return Ok(());
    };
    for (name, entries) in services {
        for service in tables_of(entries) {
            check_service(name, service)?;
        }
    }

    Ok(())
}

/// Nothing here is a route: a table such as `[<service>.path.jsonRpc]` ends
/// the services section, and what follows it is not loaded.
fn check_outside_the_services(
    name: &str,
    value: &Value,
) -> Result<(), MappedErrors> {
    let is_block = resembles_json_rpc(name) && value.get("methods").is_some();
    let nested = find_nested(value);
    let Some(key) = is_block.then_some(name).or(nested) else {
        return Ok(());
    };

    refuse(format!("table '{name}': '{key}' would be ignored"))
}

fn check_service(name: &str, service: &Table) -> Result<(), MappedErrors> {
    if let Some(key) = service.keys().find(|key| resembles_json_rpc(key)) {
        return refuse(format!("service '{name}': '{key}' belongs to a route"));
    }

    let routes = ROUTE_LISTS
        .iter()
        .filter_map(|list| service.get(*list))
        .flat_map(tables_of);
    for route in routes {
        let misspelled = route.keys().find(|key| {
            resembles_json_rpc(key) && !ACCEPTED.contains(&key.as_str())
        });
        if let Some(key) = misspelled {
            let path = route.get("path").and_then(Value::as_str);
            return refuse(format!(
                "service '{name}', route '{}': unknown key '{key}'",
                path.unwrap_or("-")
            ));
        }
    }

    Ok(())
}

fn refuse(problem: String) -> Result<(), MappedErrors> {
    creation_err(format!("Invalid jsonRpc block: {problem}: {HOW_TO_WRITE}"))
        .as_error()
}

fn tables_of(value: &Value) -> impl Iterator<Item = &Table> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_table)
}

fn find_nested(value: &Value) -> Option<&str> {
    match value {
        Value::Table(table) => table.iter().find_map(|(key, value)| {
            resembles_json_rpc(key)
                .then_some(key.as_str())
                .or_else(|| find_nested(value))
        }),
        Value::Array(items) => items.iter().find_map(find_nested),
        _ => None,
    }
}

/// Any case and separator, a word added after it, or up to two wrong letters.
fn resembles_json_rpc(key: &str) -> bool {
    let letters = key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|letter| letter.to_ascii_lowercase())
        .collect::<String>();
    let extended = letters.starts_with('j')
        && ["rpc", "rcp"].iter().any(|part| letters.contains(part));

    extended || distance(&letters, LETTERS) <= TYPO_DISTANCE
}

/// Letters to add, remove or replace to turn `from` into `to`.
fn distance(from: &str, to: &str) -> usize {
    let mut previous = (0..=to.len()).collect::<Vec<_>>();
    for (row, left) in from.bytes().enumerate() {
        let mut current = vec![row + 1];
        for (column, right) in to.bytes().enumerate() {
            let replaced = previous[column] + usize::from(left != right);
            let changed = previous[column + 1].min(current[column]) + 1;
            current.push(replaced.min(changed));
        }
        previous = current;
    }

    previous[to.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = r#"{ methods = [{ method = "a" }] }"#;

    fn check(content: &str) -> Result<(), String> {
        refuse_misplaced_json_rpc(content).map_err(|err| err.to_string())
    }

    fn route_with(key: &str) -> String {
        format!(
            "[[api.services.svc]]\n[[api.services.svc.path]]\n\
             path = \"/rpc\"\n\"{key}\" = {BLOCK}\n"
        )
    }

    #[test]
    fn accepted_spellings_pass() {
        for key in ACCEPTED {
            assert_eq!(check(&route_with(key)), Ok(()), "{key}");
        }
    }

    #[test]
    fn other_spellings_are_refused_and_named() {
        for key in [
            "jsonRcp",
            "JsonRpc",
            "JSONRPC",
            "jsonRpcs",
            "json_RPC",
            "jsonRpcPolicy",
            "jsnRpc",
            "sonRpc",
            "jsonRp",
            "json.rpc",
        ] {
            let error = check(&route_with(key)).unwrap_err();

            for part in ["svc", "/rpc", key] {
                assert!(error.contains(part), "{key}: {error}");
            }
        }
    }

    #[test]
    fn a_block_outside_a_route_is_refused() {
        for content in [
            format!("[[api.services.svc]]\njsonRpc = {BLOCK}\n"),
            "[svc.path.jsonRpc]\nmethods = []\n".to_string(),
            "[svc.jsonRpc]\nmethods = []\n".to_string(),
            "[jsonRpc]\nmethods = []\n".to_string(),
            format!("[[late]]\n[[late.path]]\njsonRpc = {BLOCK}\n"),
        ] {
            assert!(check(&content).is_err(), "{content}");
        }
    }

    #[test]
    fn other_keys_and_names_are_left_alone() {
        for key in ["rateLimit", "grpc", "openrpcPath", "retry", "note"] {
            assert_eq!(check(&route_with(key)), Ok(()), "{key}");
        }
        for content in [
            "[[api.services.json-rpc-users]]\nhost = \"a\"\n",
            "[api]\nopenrpcDevUrl = \"a\"\n",
            "[json-rpc-users]\nhost = \"a\"\n",
        ] {
            assert_eq!(check(content), Ok(()), "{content}");
        }
    }
}

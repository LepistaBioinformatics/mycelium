//! Keeps `test/openrpc/schema.json` equal to the generated OpenRPC spec.
//!
//! The file is the spec from
//! `generate_openrpc_spec(&OpenRpcSpecConfig::default())` with the default
//! features (no `federation`, so this test is off in that build). The test
//! compares the two as parsed JSON after setting `info.version` to
//! `0.0.0-snapshot` on both sides, so a version bump does not touch the file.
//!
//! After changing a method, rewrite the file from the gateway root:
//!
//! ```bash
//! UPDATE_OPENRPC_SNAPSHOT=1 cargo test -p mycelium-api openrpc_snapshot
//! ```
//!
//! A rewrite fails the run on purpose, so a variable left exported can never
//! turn the check off; re-run without it to verify. It is refused under CI.

use super::{generate_openrpc_spec, OpenRpcSpecConfig};

use serde::Serialize;
use serde_json::{ser::PrettyFormatter, Serializer, Value};

const SNAPSHOT_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test/openrpc/schema.json"
);

const SNAPSHOT_VERSION: &str = "0.0.0-snapshot";

fn normalize(mut spec: Value) -> Value {
    spec.get_mut("info")
        .and_then(Value::as_object_mut)
        .expect("OpenRPC spec without an info object")
        .insert(
            "version".to_string(),
            Value::String(SNAPSHOT_VERSION.to_string()),
        );
    spec
}

fn to_pretty_json(value: &Value) -> String {
    let mut buf = Vec::new();
    let formatter = PrettyFormatter::with_indent(b"    ");
    let mut serializer = Serializer::with_formatter(&mut buf, formatter);
    value
        .serialize(&mut serializer)
        .expect("OpenRPC spec serializes to JSON");
    buf.push(b'\n');
    String::from_utf8(buf).expect("serialized JSON is UTF-8")
}

/// What differs, for the failure message (the whole spec is too long to
/// print): the methods added, removed or changed, then the other top-level
/// keys that differ, then a change in method order.
fn spec_diff(snapshot: &Value, generated: &Value) -> Vec<String> {
    let mut out = method_diff(snapshot, generated);

    let keys = |spec: &Value| -> Vec<String> {
        spec.as_object()
            .map(|object| object.keys().cloned().collect())
            .unwrap_or_default()
    };

    let mut all_keys = keys(snapshot);
    all_keys.extend(keys(generated));
    all_keys.sort();
    all_keys.dedup();

    for key in all_keys.iter().filter(|key| *key != "methods") {
        if snapshot.get(key) != generated.get(key) {
            out.push(format!("top-level key differs: {key}"));
        }
    }

    if out.is_empty() && snapshot["methods"] != generated["methods"] {
        out.push("method order differs".to_string());
    }

    out
}

/// Names of the methods that are missing, added or changed
fn method_diff(snapshot: &Value, generated: &Value) -> Vec<String> {
    let by_name = |spec: &Value| -> std::collections::BTreeMap<String, Value> {
        spec["methods"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| (m["name"].as_str().unwrap_or("").to_string(), m.clone()))
            .collect()
    };

    let old = by_name(snapshot);
    let new = by_name(generated);
    let mut out = Vec::new();

    for (name, method) in &new {
        match old.get(name) {
            None => out.push(format!("added: {name}")),
            Some(m) if m != method => out.push(format!("changed: {name}")),
            _ => {}
        }
    }

    for name in old.keys().filter(|name| !new.contains_key(*name)) {
        out.push(format!("removed: {name}"));
    }

    out
}

#[test]
fn openrpc_snapshot_matches_generated_spec() {
    let generated =
        normalize(generate_openrpc_spec(&OpenRpcSpecConfig::default()));

    if std::env::var("UPDATE_OPENRPC_SNAPSHOT").as_deref() == Ok("1") {
        assert!(
            std::env::var_os("CI").is_none(),
            "UPDATE_OPENRPC_SNAPSHOT is refused under CI"
        );
        std::fs::write(SNAPSHOT_PATH, to_pretty_json(&generated))
            .unwrap_or_else(|err| {
                panic!("cannot write {SNAPSHOT_PATH}: {err}")
            });
        panic!(
            "{SNAPSHOT_PATH} rewritten; re-run without \
             UPDATE_OPENRPC_SNAPSHOT to verify"
        );
    }

    let file = std::fs::read_to_string(SNAPSHOT_PATH)
        .unwrap_or_else(|err| panic!("cannot read {SNAPSHOT_PATH}: {err}"));
    let snapshot =
        normalize(serde_json::from_str(&file).unwrap_or_else(|err| {
            panic!("{SNAPSHOT_PATH} is not JSON: {err}")
        }));

    assert!(
        snapshot == generated,
        "test/openrpc/schema.json differs from the generated OpenRPC spec \
         ({:?}). Rewrite it with: UPDATE_OPENRPC_SNAPSHOT=1 cargo test -p \
         mycelium-api openrpc_snapshot",
        spec_diff(&snapshot, &generated)
    );
}

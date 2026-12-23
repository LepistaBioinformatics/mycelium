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

use super::{generate_openrpc_spec, OpenRpcSpecConfig};

use serde::Serialize;
use serde_json::{ser::PrettyFormatter, Serializer, Value};

const SNAPSHOT_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test/openrpc/schema.json"
);

const SNAPSHOT_VERSION: &str = "0.0.0-snapshot";

fn normalize(mut spec: Value) -> Value {
    spec["info"]["version"] = Value::String(SNAPSHOT_VERSION.to_string());
    spec
}

fn to_pretty_json(value: &Value) -> String {
    let mut buf = Vec::new();
    let formatter = PrettyFormatter::with_indent(b"    ");
    let mut serializer = Serializer::with_formatter(&mut buf, formatter);
    value.serialize(&mut serializer).unwrap();
    buf.push(b'\n');
    String::from_utf8(buf).unwrap()
}

/// Names of the methods that are missing, added or changed, for the failure
/// message (the whole spec is too long to print).
fn method_diff(snapshot: &Value, generated: &Value) -> Vec<String> {
    let by_name = |spec: &Value| -> Vec<(String, Value)> {
        spec["methods"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| (m["name"].as_str().unwrap_or("").to_string(), m.clone()))
            .collect()
    };

    let old = by_name(snapshot);
    let new = by_name(generated);
    let find = |list: &[(String, Value)], name: &str| {
        list.iter().find(|(n, _)| n == name).map(|(_, m)| m.clone())
    };

    let mut out = Vec::new();

    for (name, method) in &new {
        match find(&old, name) {
            None => out.push(format!("added: {name}")),
            Some(m) if &m != method => out.push(format!("changed: {name}")),
            _ => {}
        }
    }

    for (name, _) in &old {
        if find(&new, name).is_none() {
            out.push(format!("removed: {name}"));
        }
    }

    out
}

#[test]
fn openrpc_snapshot_matches_generated_spec() {
    let generated =
        normalize(generate_openrpc_spec(&OpenRpcSpecConfig::default()));

    if std::env::var("UPDATE_OPENRPC_SNAPSHOT").as_deref() == Ok("1") {
        std::fs::write(SNAPSHOT_PATH, to_pretty_json(&generated)).unwrap();
        return;
    }

    let file = std::fs::read_to_string(SNAPSHOT_PATH).unwrap();
    let snapshot = normalize(serde_json::from_str(&file).unwrap());

    assert!(
        snapshot == generated,
        "test/openrpc/schema.json differs from the generated OpenRPC spec \
         (methods: {:?}). Rewrite it with: UPDATE_OPENRPC_SNAPSHOT=1 cargo \
         test -p mycelium-api openrpc_snapshot",
        method_diff(&snapshot, &generated)
    );
}

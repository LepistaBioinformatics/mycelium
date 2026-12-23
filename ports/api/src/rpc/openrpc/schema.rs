use schemars::{generate::SchemaSettings, JsonSchema};
use std::borrow::Cow;

/// Recursively removes keys with `null` value from the schema. Tools like the
/// OpenRPC generator titleizer call `Object.entries()` on schema nodes and fail
/// when the value is `null`.
fn remove_null_values(value: &mut serde_json::Value) {
    if let Some(obj) = value.as_object_mut() {
        obj.retain(|_, v| {
            remove_null_values(v);
            !v.is_null()
        });
    } else if let Some(arr) = value.as_array_mut() {
        for v in arr.iter_mut() {
            remove_null_values(v);
        }
    }
}

/// Ensures every node that looks like a JSON Schema has the keys the
/// open-rpc-generator titleizer (@json-schema-tools/titleizer) expects:
/// - `properties` when it has `type` (avoids Object.entries(schema.properties)
///   on undefined);
/// - `items` when it has `type: "array"` (avoids Object.entries(schema.items)
///   on undefined).
fn ensure_schema_safe_for_titleizer(value: &mut serde_json::Value) {
    if let Some(obj) = value.as_object_mut() {
        if obj.contains_key("type") {
            if !obj.contains_key("properties") {
                obj.insert("properties".into(), serde_json::Map::new().into());
            }
            if obj.get("type").and_then(|t| t.as_str()) == Some("array")
                && !obj.contains_key("items")
            {
                let items =
                    serde_json::json!({ "type": "object", "properties": {} });
                obj.insert("items".into(), items);
            }
        }
        for v in obj.values_mut() {
            ensure_schema_safe_for_titleizer(v);
        }
    } else if let Some(arr) = value.as_array_mut() {
        for v in arr.iter_mut() {
            ensure_schema_safe_for_titleizer(v);
        }
    }
}

/// Rewrites the integer formats schemars emits for Rust integer types
/// (`uint32`, `uint`, `int8`, ...) to the two formats OpenAPI defines,
/// `int32` and `int64`. Unsigned formats also get `minimum: 0` unless schemars
/// already set a lower bound.
fn normalize_integer_formats(value: &mut serde_json::Value) {
    if let Some(obj) = value.as_object_mut() {
        normalize_integer_format(obj);
        for v in obj.values_mut() {
            normalize_integer_formats(v);
        }
        return;
    }

    if let Some(arr) = value.as_array_mut() {
        for v in arr.iter_mut() {
            normalize_integer_formats(v);
        }
    }
}

fn normalize_integer_format(
    obj: &mut serde_json::Map<String, serde_json::Value>,
) {
    let Some(format) = obj.get("format").and_then(|f| f.as_str()) else {
        return;
    };

    let (openapi_format, unsigned) = match format {
        "int8" | "int16" => ("int32", false),
        "int" => ("int64", false),
        "uint8" | "uint16" | "uint32" => ("int32", true),
        "uint" | "uint64" => ("int64", true),
        _ => return,
    };

    obj.insert("format".into(), openapi_format.into());

    if unsigned && !obj.contains_key("minimum") {
        obj.insert("minimum".into(), 0.into());
    }
}

pub(crate) fn ensure_schema_safe_for_openrpc_generator(
    spec: &mut serde_json::Value,
) {
    ensure_schema_safe_for_titleizer(spec);
}

/// Generates the param schema in OpenAPI 3.0 format: optional fields use `type:
/// "string"` + `nullable: true` instead of `type: ["string", "null"]`. Uses
/// `/$defs` for subschemas; the leading slash ensures `$ref` in RFC 6901 format
/// (e.g. `#/$defs/RoleParam` and not `#$defs/RoleParam`).
pub fn param_schema_value<T: JsonSchema>() -> serde_json::Value {
    let settings = SchemaSettings::openapi3().with(|s| {
        s.definitions_path = Cow::Borrowed("/$defs");
    });
    let generator = settings.into_generator();
    let root = generator.into_root_schema_for::<T>();
    let mut value = serde_json::to_value(&root)
        .expect("param schema must serialize to JSON");
    remove_null_values(&mut value);
    normalize_integer_formats(&mut value);
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[allow(dead_code)]
    #[derive(JsonSchema)]
    struct IntegerParams {
        small: u8,
        medium: u16,
        id: u32,
        big: u64,
        size: usize,
        offset: Option<usize>,
        signed: i32,
        signed_big: i64,
        signed_size: isize,
        tiny: i8,
        nested: Vec<IntegerItem>,
    }

    #[allow(dead_code)]
    #[derive(JsonSchema)]
    struct IntegerItem {
        id: u32,
    }

    fn collect_formats(value: &serde_json::Value, formats: &mut Vec<String>) {
        if let Some(obj) = value.as_object() {
            if let Some(format) = obj.get("format").and_then(|f| f.as_str()) {
                formats.push(format.to_string());
            }
            obj.values().for_each(|v| collect_formats(v, formats));
            return;
        }

        if let Some(arr) = value.as_array() {
            arr.iter().for_each(|v| collect_formats(v, formats));
        }
    }

    #[test]
    fn only_openapi_integer_formats_are_emitted() {
        let schema = param_schema_value::<IntegerParams>();
        let mut formats = Vec::new();
        collect_formats(&schema, &mut formats);

        assert!(!formats.is_empty());
        assert!(
            formats.iter().all(|f| f == "int32" || f == "int64"),
            "unexpected formats: {formats:?}"
        );
    }

    #[test]
    fn unsigned_integers_map_to_signed_formats_with_a_zero_minimum() {
        let schema = param_schema_value::<IntegerParams>();
        let properties = &schema["properties"];

        for (name, format) in [
            ("small", "int32"),
            ("medium", "int32"),
            ("id", "int32"),
            ("big", "int64"),
            ("size", "int64"),
            ("offset", "int64"),
        ] {
            assert_eq!(properties[name]["format"], format, "{name}");
            assert_eq!(properties[name]["minimum"], json!(0), "{name}");
        }

        assert_eq!(
            schema["$defs"]["IntegerItem"]["properties"]["id"]["format"],
            "int32"
        );
        assert_eq!(
            schema["$defs"]["IntegerItem"]["properties"]["id"]["minimum"],
            json!(0)
        );
    }

    #[test]
    fn signed_integers_get_no_zero_minimum() {
        let schema = param_schema_value::<IntegerParams>();
        let properties = &schema["properties"];

        for (name, format) in [
            ("signed", "int32"),
            ("signed_big", "int64"),
            ("signed_size", "int64"),
        ] {
            assert_eq!(properties[name]["format"], format, "{name}");
            assert!(properties[name].get("minimum").is_none(), "{name}");
        }

        assert_eq!(properties["tiny"]["format"], "int32");
        assert_eq!(properties["tiny"]["minimum"], json!(-128));
    }
}

//! The strict reader: a body that can be read in more than one way is
//! refused, so the gateway and the service always see the same method.

use super::structured_params::StructuredParams;
use crate::domain::dtos::json_rpc::{
    json_rpc_call::JsonRpcCall, json_rpc_envelope::JsonRpcEnvelope,
    json_rpc_envelope_error::JsonRpcEnvelopeError,
    json_rpc_method_name::JsonRpcMethodName,
    json_rpc_request_id::JsonRpcRequestId, max_batch_size::MaxBatchSize,
};

use serde::{
    de::{
        value::MapAccessDeserializer, DeserializeSeed, Error, MapAccess,
        SeqAccess, Visitor,
    },
    Deserialize, Deserializer,
};
use serde_json::error::Category;
use std::fmt;

pub fn parse_json_rpc_envelope(
    body: &[u8],
    max_batch_size: MaxBatchSize,
) -> Result<JsonRpcEnvelope, JsonRpcEnvelopeError> {
    let mut deserializer = serde_json::Deserializer::from_slice(body);
    let envelope = EnvelopeSeed(max_batch_size)
        .deserialize(&mut deserializer)
        .map_err(classify)?;
    deserializer.end().map_err(classify)?;

    Ok(envelope)
}

fn classify(error: serde_json::Error) -> JsonRpcEnvelopeError {
    match error.classify() {
        Category::Data => JsonRpcEnvelopeError::InvalidRequest,
        Category::Syntax | Category::Eof | Category::Io => {
            JsonRpcEnvelopeError::NotJson
        }
    }
}

struct EnvelopeSeed(MaxBatchSize);

impl<'de> DeserializeSeed<'de> for EnvelopeSeed {
    type Value = JsonRpcEnvelope;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for EnvelopeSeed {
    type Value = JsonRpcEnvelope;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON-RPC call or a batch of calls")
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        map: A,
    ) -> Result<Self::Value, A::Error> {
        CallVisitor.visit_map(map).map(JsonRpcEnvelope::Single)
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut calls = Vec::new();
        while calls.len() < self.0.value() as usize {
            let Some(call) = seq.next_element_seed(CallVisitor)? else {
                return batch_of(calls);
            };
            calls.push(call);
        }
        // The first item over the limit stops the read without being parsed.
        seq.next_element_seed(OverTheLimit)?;

        batch_of(calls)
    }
}

fn batch_of<E: Error>(calls: Vec<JsonRpcCall>) -> Result<JsonRpcEnvelope, E> {
    match calls.is_empty() {
        true => Err(E::custom("empty batch")),
        false => Ok(JsonRpcEnvelope::Batch(calls)),
    }
}

struct OverTheLimit;

impl<'de> DeserializeSeed<'de> for OverTheLimit {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(
        self,
        _: D,
    ) -> Result<Self::Value, D::Error> {
        Err(D::Error::custom("batch over the limit"))
    }
}

/// Only `visit_map`: a derived `Deserialize` would also take an array in place
/// of the object, so `["2.0", "user.delete", [], 1]` would pass as a call.
struct CallVisitor;

impl<'de> DeserializeSeed<'de> for CallVisitor {
    type Value = JsonRpcCall;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for CallVisitor {
    type Value = JsonRpcCall;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON-RPC call object")
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        map: A,
    ) -> Result<Self::Value, A::Error> {
        let members =
            CallMembers::deserialize(MapAccessDeserializer::new(map))?;

        members.into_call().map_err(A::Error::custom)
    }
}

/// The four members of the specification; repeated or unknown ones (such as
/// `METHOD`) are refused, even when the key is written with escapes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallMembers {
    jsonrpc: String,
    method: String,
    #[serde(default, deserialize_with = "present")]
    params: Option<StructuredParams>,
    #[serde(default, deserialize_with = "present")]
    id: Option<JsonRpcRequestId>,
}

impl CallMembers {
    fn into_call(self) -> Result<JsonRpcCall, String> {
        if self.jsonrpc != "2.0" {
            return Err("`jsonrpc` must be \"2.0\"".into());
        }
        let _checked_and_dropped = self.params;

        Ok(JsonRpcCall {
            method: JsonRpcMethodName::try_from(self.method)?,
            id: self.id,
        })
    }
}

/// Tells a missing member from `null`.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::JsonRpcEnvelopeError::{InvalidRequest, NotJson};
    use super::*;

    fn parse(body: &str) -> Result<JsonRpcEnvelope, JsonRpcEnvelopeError> {
        parse_json_rpc_envelope(body.as_bytes(), MaxBatchSize::default())
    }

    fn call_with(member: &str) -> String {
        format!(r#"{{"jsonrpc":"2.0","method":"a"{member}}}"#)
    }

    fn assert_all(bodies: &[String], expected: JsonRpcEnvelopeError) {
        for body in bodies {
            assert_eq!(parse(body), Err(expected), "{body}");
        }
    }

    #[test]
    fn reads_every_valid_shape() {
        for member in [
            "",
            r#","params":{"a":1,"a":2}"#,
            r#","params":[1.5,-2,true,null,"x"]"#,
            r#","id":"abc""#,
            r#","id":7"#,
            r#","id":-7"#,
            r#","id":18446744073709551615"#,
            r#","id":null"#,
        ] {
            assert!(parse(&call_with(member)).is_ok(), "{member}");
        }
    }

    #[test]
    fn a_missing_id_is_a_notification_and_null_is_not() {
        let id_of =
            |member| parse(&call_with(member)).unwrap().calls()[0].id.clone();

        assert_eq!(id_of(""), None);
        assert_eq!(id_of(r#","id":null"#), Some(JsonRpcRequestId::Null));
    }

    #[test]
    fn an_escaped_name_is_read_as_the_service_will_read_it() {
        let body = r#"{"jsonrpc":"2.0","method":"\u0061dmin"}"#;

        let envelope = parse(body).unwrap();

        assert_eq!(envelope.calls()[0].method.as_str(), "admin");
    }

    #[test]
    fn what_is_not_json_is_refused_as_such() {
        let deep = |levels: usize| {
            call_with(&format!(
                r#","params":{}{}"#,
                "[".repeat(levels),
                "]".repeat(levels)
            ))
        };

        assert!(parse(&deep(100)).is_ok());
        assert_all(
            &[
                String::new(),
                r#"{"jsonrpc":"2.0","method":"a""#.into(),
                call_with("") + "x",
                call_with("") + &call_with(""),
                format!("\u{feff}{}", call_with("")),
                call_with(r#","id":1e999"#),
                call_with(r#","params":["\ud800"]"#),
                call_with(r#","params":[1,]"#),
                deep(200),
                deep(100_000),
            ],
            NotJson,
        );
        assert_eq!(
            parse_json_rpc_envelope(
                b"{\"jsonrpc\":\"2.0\",\"method\":\"a\",\"id\":\"\xff\"}",
                MaxBatchSize::default()
            ),
            Err(NotJson)
        );
    }

    #[test]
    fn ambiguous_or_misshapen_calls_are_invalid() {
        assert_all(
            &[
                call_with(r#","method":"b""#),
                call_with(r#","\u006dethod":"b""#),
                call_with(r#","METHOD":"b""#),
                call_with(r#","extra":1"#),
                call_with(r#","id":1,"id":2"#),
                call_with(r#","params":null"#),
                call_with(r#","params":"x""#),
                call_with(r#","id":1.5"#),
                call_with(r#","id":-0"#),
                call_with(r#","id":99999999999999999999999"#),
                call_with(r#","id":{}"#),
                call_with(r#","id":true"#),
                r#"{"method":"a"}"#.into(),
                r#"{"jsonrpc":"1.0","method":"a"}"#.into(),
                r#"{"jsonrpc":"2.0"}"#.into(),
                r#"{"jsonrpc":"2.0","method":"usuário"}"#.into(),
                r#"{"jsonrpc":"2.0","method":"a\u200b"}"#.into(),
                format!(
                    r#"{{"jsonrpc":"2.0","method":"{}"}}"#,
                    "a".repeat(257)
                ),
                "1".into(),
                r#""a""#.into(),
            ],
            InvalidRequest,
        );
    }

    #[test]
    fn batches_are_non_empty_lists_of_objects_within_the_limit() {
        let batch =
            |size: usize| format!("[{}]", vec![call_with(""); size].join(","));

        assert_eq!(parse(&batch(50)).unwrap().calls().len(), 50);
        assert_all(
            &[
                "[]".into(),
                "[1]".into(),
                format!("[[{}]]", call_with("")),
                r#"[["2.0","a",[],1]]"#.into(),
                batch(51),
            ],
            InvalidRequest,
        );
    }
}

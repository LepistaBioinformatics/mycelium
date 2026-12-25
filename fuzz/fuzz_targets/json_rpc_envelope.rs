//! The strict JSON-RPC reader never panics, and whatever it accepts, a
//! lenient reader sees as the same calls.

#![no_main]

use libfuzzer_sys::fuzz_target;
use myc_core::{
    domain::dtos::json_rpc::{
        json_rpc_envelope::JsonRpcEnvelope,
        json_rpc_request_id::JsonRpcRequestId, max_batch_size::MaxBatchSize,
    },
    use_cases::gateway::json_rpc::parse_json_rpc_envelope,
};
use serde_json::Value;

fuzz_target!(|body: &[u8]| {
    let size = MaxBatchSize::default();
    let Ok(envelope) = parse_json_rpc_envelope(body, size) else {
        return;
    };
    let value: Value =
        serde_json::from_slice(body).expect("an accepted body is JSON");
    let objects = match (&envelope, &value) {
        (JsonRpcEnvelope::Single(_), Value::Object(_)) => vec![&value],
        (JsonRpcEnvelope::Batch(_), Value::Array(items)) => {
            items.iter().collect()
        }
        _ => panic!("the two readers disagree on the shape"),
    };

    assert_eq!(objects.len(), envelope.calls().len());
    for (call, object) in envelope.calls().iter().zip(objects) {
        assert_eq!(object["method"].as_str(), Some(call.method.as_str()));
        let id = call.id.as_ref().map(as_value);
        assert_eq!(object.get("id").cloned(), id);
    }
});

fn as_value(id: &JsonRpcRequestId) -> Value {
    serde_json::to_value(id).expect("an id serializes")
}

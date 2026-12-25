//! Timings of reading and deciding a request. Ignored: run by hand with
//! `cargo test --release -p myc-core json_rpc_performance -- --ignored
//! --nocapture`.

use super::{match_json_rpc_rules, parse_json_rpc_envelope};
use crate::domain::dtos::{
    json_rpc::{json_rpc_policy::JsonRpcPolicy, max_batch_size::MaxBatchSize},
    security_group::SecurityGroup,
};

use std::{
    hint::black_box,
    time::{Duration, Instant},
};

fn policy(rules: usize) -> JsonRpcPolicy {
    let methods: Vec<_> = (0..rules)
        .map(|index| serde_json::json!({ "method": format!("m{index}.*") }))
        .collect();

    serde_json::from_value(serde_json::json!({ "methods": methods })).unwrap()
}

fn median(mut run: impl FnMut()) -> Duration {
    let mut times: Vec<_> = (0..2001)
        .map(|_| {
            let started = Instant::now();
            run();
            started.elapsed()
        })
        .collect();
    times.sort();

    times[times.len() / 2]
}

fn read_and_match(body: &[u8], policy: &JsonRpcPolicy) -> Duration {
    let size = MaxBatchSize::default();

    median(|| {
        let envelope = parse_json_rpc_envelope(black_box(body), size).unwrap();
        black_box(match_json_rpc_rules(
            &envelope,
            policy,
            &SecurityGroup::Public,
        ));
    })
}

#[test]
#[ignore = "timing: run by hand in release"]
fn json_rpc_performance_of_reading_and_matching() {
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"m5.get","params":["{}"]}}"#,
        "x".repeat(4096)
    );

    let few = read_and_match(body.as_bytes(), &policy(10));
    let many = read_and_match(body.as_bytes(), &policy(1000));

    println!("4 KiB: {few:?} with 10 rules, {many:?} with 1000 rules");
    assert!(few < Duration::from_micros(50));
    assert!(many < few * 3 + Duration::from_micros(5));
}

/// 255 separators: as many places where a prefix could end.
#[test]
#[ignore = "timing: run by hand in release"]
fn json_rpc_performance_does_not_depend_on_the_name() {
    let batch_of = |method: String| {
        let call = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"{method}"}}"#);
        format!("[{}]", vec![call; 50].join(","))
    };

    let plain = batch_of("a".repeat(256));
    let separators = batch_of(".".repeat(256));
    let plain = read_and_match(plain.as_bytes(), &policy(10));
    let separators = read_and_match(separators.as_bytes(), &policy(10));

    println!("50 calls: {plain:?} plain, {separators:?} only separators");
    assert!(separators < plain * 3 + Duration::from_micros(5));
}

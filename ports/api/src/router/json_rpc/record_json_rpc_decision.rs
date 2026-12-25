//! Span, log and counter of each decision.

use super::{
    call_outcome::CallOutcome, json_rpc_error_code::JsonRpcErrorCode,
    json_rpc_metrics::count_calls,
};

use myc_core::domain::dtos::{
    json_rpc::{
        json_rpc_call::JsonRpcCall, json_rpc_envelope::JsonRpcEnvelope,
        json_rpc_method_pattern::JsonRpcMethodPattern,
        json_rpc_request_id::JsonRpcRequestId,
        matched_json_rpc_rule::MatchedJsonRpcRule,
    },
    route::Route,
};
use mycelium_base::dtos::Parent;
use std::collections::HashMap;

const ID_LOG_LIMIT: usize = 64;
const NO_RULE: &str = "none";

/// A request refused before it had an envelope.
pub(super) fn record_unread_request(route: &Route, error: JsonRpcErrorCode) {
    tracing::warn!(
        service = service_name(route),
        route = route.path,
        reason = error.message(),
        "JSON-RPC request refused"
    );
    count_calls(route, NO_RULE, "denied", "invalid_request", 1);
}

/// Every call is counted, and each request has one log line.
pub(super) fn record_decision(
    route: &Route,
    envelope: &JsonRpcEnvelope,
    matched: &[Option<MatchedJsonRpcRule>],
    outcomes: &[CallOutcome],
) {
    count_by_rule(route, matched, outcomes);

    let position = outcomes.iter().position(|outcome| outcome.is_refusal());
    record_on_span(envelope, matched, outcomes, position);
    log_request(route, envelope, matched, outcomes, position);
}

/// Equal calls are counted together: a batch can bring hundreds of them.
fn count_by_rule(
    route: &Route,
    matched: &[Option<MatchedJsonRpcRule>],
    outcomes: &[CallOutcome],
) {
    let mut totals = HashMap::new();
    for (rule, outcome) in matched.iter().zip(outcomes) {
        let pattern = rule.map(|rule| rule.pattern);
        *totals.entry((pattern, *outcome)).or_insert(0) += 1;
    }

    for ((pattern, outcome), calls) in totals {
        let rule =
            pattern.map_or_else(|| NO_RULE.to_string(), ToString::to_string);
        count_calls(route, &rule, outcome.label(), outcome.reason(), calls);
    }
}

fn record_on_span(
    envelope: &JsonRpcEnvelope,
    matched: &[Option<MatchedJsonRpcRule>],
    outcomes: &[CallOutcome],
    position: Option<usize>,
) {
    let span = tracing::Span::current();
    let deciding = position.unwrap_or(0);
    span.record("myc.json_rpc.calls", envelope.calls().len());
    span.record("myc.json_rpc.rule", rule_label(&matched[deciding]).as_str());
    span.record(
        "myc.json_rpc.outcome",
        position.map_or("allowed", |_| "denied"),
    );
    if let Some(error) = position.and_then(|index| outcomes[index].error()) {
        span.record("rpc.status_code", error.code().to_string().as_str());
        span.record("error.type", outcomes[deciding].reason());
    }
    if let JsonRpcEnvelope::Single(call) = envelope {
        record_single_call(&span, call, &matched[0]);
    }
}

/// Only a name matched exactly is a `rpc.method`: the conventions keep
/// unknown names out of it.
fn record_single_call(
    span: &tracing::Span,
    call: &JsonRpcCall,
    rule: &Option<MatchedJsonRpcRule>,
) {
    let exact = matches!(
        rule,
        Some(MatchedJsonRpcRule {
            pattern: JsonRpcMethodPattern::Exact(_),
            ..
        })
    );
    if let Some(id) = &call.id {
        span.record("jsonrpc.request.id", short_id(id).as_str());
    }
    if exact {
        span.record("rpc.method", call.method.as_str());
        return;
    }
    span.record("rpc.method", "_OTHER");
    span.record("rpc.method_original", call.method.as_str());
}

fn log_request(
    route: &Route,
    envelope: &JsonRpcEnvelope,
    matched: &[Option<MatchedJsonRpcRule>],
    outcomes: &[CallOutcome],
    position: Option<usize>,
) {
    let calls = envelope.calls().len();
    let Some(position) = position else {
        tracing::debug!(
            service = service_name(route),
            route = route.path,
            calls,
            "JSON-RPC request allowed"
        );
        return;
    };
    let call = &envelope.calls()[position];
    tracing::warn!(
        service = service_name(route),
        route = route.path,
        method = call.method.as_str(),
        rule = rule_label(&matched[position]),
        reason = outcomes[position].reason(),
        position,
        calls,
        id = call.id.as_ref().map(short_id),
        "JSON-RPC request refused"
    );
}

fn rule_label(rule: &Option<MatchedJsonRpcRule>) -> String {
    rule.map_or_else(|| NO_RULE.to_string(), |rule| rule.pattern.to_string())
}

fn service_name(route: &Route) -> &str {
    match &route.service {
        Parent::Record(service) => &service.name,
        Parent::Id(_) => "-",
    }
}

/// Escaped before the cut: the client chooses the text.
fn short_id(id: &JsonRpcRequestId) -> String {
    let text = match id {
        JsonRpcRequestId::Null => "null".to_string(),
        JsonRpcRequestId::Integer(value) => value.to_string(),
        JsonRpcRequestId::Unsigned(value) => value.to_string(),
        JsonRpcRequestId::Text(value) => value.escape_debug().to_string(),
    };

    text.chars().take(ID_LOG_LIMIT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logged_id_stays_on_one_line_and_short() {
        let id = JsonRpcRequestId::Text(format!("a\nb{}", "x".repeat(200)));

        let short = short_id(&id);

        assert!(!short.contains('\n'));
        assert_eq!(short.chars().count(), ID_LOG_LIMIT);
    }
}

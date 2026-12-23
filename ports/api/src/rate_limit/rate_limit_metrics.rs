use opentelemetry::{
    global,
    metrics::{Counter, Histogram},
    KeyValue,
};

const METER_NAME: &str = "mycelium.rate_limit";

/// Instruments of the rate limiter. Labels never carry identities (e-mail,
/// IP, account id, tag or key), only scope, outcome, source and the names
/// declared in the TOML.
#[derive(Clone)]
pub(crate) struct RateLimitMetrics {
    decisions: Counter<u64>,
    backend_duration: Histogram<f64>,
    breaker_transitions: Counter<u64>,
}

#[cfg(test)]
thread_local! {
    /// Counts the instrument sets created on this thread, so a test can prove
    /// that a gateway without limits registers none.
    pub(crate) static CONSTRUCTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl RateLimitMetrics {
    pub(crate) fn new() -> Self {
        #[cfg(test)]
        CONSTRUCTED.with(|count| count.set(count.get() + 1));

        let meter = global::meter(METER_NAME);

        Self {
            decisions: meter.u64_counter("rate_limit.decisions").build(),
            backend_duration: meter
                .f64_histogram("rate_limit.backend.duration")
                .with_unit("s")
                .build(),
            breaker_transitions: meter
                .u64_counter("rate_limit.breaker.transitions")
                .build(),
        }
    }

    pub(crate) fn record_decision(&self, labels: &[KeyValue]) {
        self.decisions.add(1, labels);
    }

    pub(crate) fn record_backend(
        &self,
        backend: &str,
        result: &str,
        seconds: f64,
    ) {
        self.backend_duration.record(
            seconds,
            &[
                KeyValue::new("backend", backend.to_string()),
                KeyValue::new("result", result.to_string()),
            ],
        );
    }

    pub(crate) fn record_breaker_transition(&self, backend: &str, to: &str) {
        self.breaker_transitions.add(
            1,
            &[
                KeyValue::new("backend", backend.to_string()),
                KeyValue::new("to", to.to_string()),
            ],
        );
    }
}

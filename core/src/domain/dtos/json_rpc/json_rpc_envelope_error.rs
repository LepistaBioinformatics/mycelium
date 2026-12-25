/// Why a body is not a JSON-RPC envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonRpcEnvelopeError {
    /// Not JSON: syntax, encoding, nesting depth or a cut body.
    NotJson,

    /// JSON of the wrong shape, an empty batch or a batch over the limit.
    InvalidRequest,
}

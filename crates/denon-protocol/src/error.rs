use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("unreadable value: {raw:?}")]
    Unreadable { raw: String },
    #[error("value {value} outside {minimum}..={maximum}")]
    OutOfRange {
        value: String,
        minimum: String,
        maximum: String,
    },
    #[error("unsupported: {reason}")]
    Unsupported { reason: String },
}

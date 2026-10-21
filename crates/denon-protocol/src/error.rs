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
    #[error("malformed payload: {reason}")]
    Malformed { reason: String },
    #[error("unsupported: {reason}")]
    Unsupported { reason: String },
    #[error("device reported error {code}")]
    DeviceReported { code: u32 },
}

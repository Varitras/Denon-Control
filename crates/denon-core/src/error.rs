use denon_protocol::ProtocolError;
use thiserror::Error;

use crate::hdmi_test::HdmiTestRefusal;
use crate::volume_guard::QuietRefusal;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    #[error("connection failed: {0}")]
    Connection(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("out of range: {0}")]
    OutOfRange(String),
    #[error("command not confirmed by the receiver: {command}")]
    Unconfirmed { command: String },
    #[error("device reported error {0}")]
    DeviceReported(String),
    /// The HEOS connection failed or HEOS left a question unanswered; it is a connection of its own,
    /// so this says nothing about the receiver's.
    #[error("HEOS does not answer: {0}")]
    HeosConnection(String),
    /// HEOS needs a signed-in account for this request; the text is HEOS's own.
    #[error("HEOS account not signed in: {0}")]
    HeosSignedOut(String),
    /// A music service refused its top level, as Amazon did without a sign-in (2026-11-15);
    /// the text is HEOS's own.
    #[error("HEOS service not available: {0}")]
    HeosServiceUnavailable(String),
    /// The queue changed, or could not be read, since the one an edit was made on;
    /// nothing was sent.
    #[error("queue changed: {0}")]
    QueueChanged(String),
    /// The favourite's place in the list holds another favourite now; the list must be read
    /// again before choosing.
    #[error("favourite moved: {0}")]
    FavouriteMoved(String),
    /// The Dirac service answered, but without its slot list.
    #[error("the receiver holds no Dirac filter data; export the filters from Dirac Live again")]
    DiracSlotsMissing,
    /// A later command made this one pointless: it was not sent, or the receiver left it out
    /// because the next switch followed.
    #[error("overtaken by a later command")]
    Superseded,
    /// The volume change would pass the quiet limit without the caller's loud permission, judged
    /// when its turn came; nothing was sent.
    #[error("refused by the quiet volume limit: {0:?}")]
    QuietLimit(QuietRefusal),
    /// Nothing was sent.
    #[error("HDMI test refused: {0:?}")]
    HdmiTestRefused(HdmiTestRefusal),
    #[error("unreadable value: {raw:?}")]
    Unreadable { raw: String },
    #[error("malformed payload: {0}")]
    Malformed(String),
    #[error("invalid configuration: {0}")]
    Configuration(String),
    #[error("receiver connection has shut down")]
    Shutdown,
    #[error("sound mode entry not reached: {0}")]
    SoundModeEntryNotReached(String),
}

impl From<ProtocolError> for Error {
    fn from(error: ProtocolError) -> Self {
        match error {
            ProtocolError::Unreadable { raw } => Self::Unreadable { raw },
            ProtocolError::OutOfRange {
                value,
                minimum,
                maximum,
            } => Self::OutOfRange(format!("{value} outside {minimum}..={maximum}")),
            ProtocolError::Unsupported { reason } => Self::Unsupported(reason),
            ProtocolError::DeviceReported { code } => Self::DeviceReported(code.to_string()),
            ProtocolError::Malformed { reason } => Self::Malformed(reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denon_protocol::ProtocolError;

    #[test]
    fn protocol_errors_map_one_to_one() {
        let unreadable = Error::from(ProtocolError::Unreadable { raw: "x".into() });
        assert_eq!(unreadable, Error::Unreadable { raw: "x".into() });
        let range = Error::from(ProtocolError::OutOfRange {
            value: "9".into(),
            minimum: "0".into(),
            maximum: "5".into(),
        });
        assert_eq!(range, Error::OutOfRange("9 outside 0..=5".into()));
        let unsupported = Error::from(ProtocolError::Unsupported { reason: "r".into() });
        assert_eq!(unsupported, Error::Unsupported("r".into()));
        let reported = Error::from(ProtocolError::DeviceReported { code: 7 });
        assert_eq!(reported, Error::DeviceReported("7".into()));
        let malformed = Error::from(ProtocolError::Malformed { reason: "m".into() });
        assert_eq!(malformed, Error::Malformed("m".into()));
    }
}

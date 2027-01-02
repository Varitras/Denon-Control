//! What became of a task the app gave.

use denon_core::{Confirmation, Error, NOT_ON_HEOS_SOURCE, QuietRefusal};

use crate::types::BlockReason;

/// How a task ended. The new value itself comes with the next report, never from here.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CommandOutcome {
    /// The receiver confirmed it.
    Confirmed,
    /// It had the value already; nothing was sent.
    AlreadySet,
    /// It was sent, but the receiver did not answer in time. The reports show what it does.
    NotConfirmed,
    /// There is no connection, or this value cannot be set yet: see `ZoneView::takes_commands` for
    /// power, volume, mute and source, `Connection::Online` for the rest.
    NotConnected,
    /// It would end above `quiet_limit`; see `Session::set_loud_allowed`. Nothing was sent.
    NeedsLoud,
    /// Something newer took its place: a later volume, a step, switching off, the next source.
    /// Nothing went wrong, so there is nothing to tell.
    Superseded,
    Refused {
        reason: RefusalReason,
    },
}

/// Why a task was not carried out.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RefusalReason {
    /// For the reason the control is greyed with.
    Blocked { block: BlockReason },
    /// Outside what the receiver takes.
    OutOfRange,
    /// This model or this input takes no such command.
    NotSupported,
    /// The value it starts from is not known, so a step could end anywhere.
    ValueUnknown,
    /// The main zone is off, or it is not known whether it is on.
    MainZoneOff,
    /// Zone 2 is off: a source or quick select would switch it on, and a sleep timer has nothing to
    /// end.
    Zone2Off,
    /// The same sound plays in all zones, which fixes the sound mode.
    AllZoneStereoRuns,
    /// The sound mode is not offered, or the receiver stayed with another one.
    SoundModeNotReached,
    /// The slot holds no Dirac filter.
    NoDiracFilter,
    /// The main zone does not play the streaming module.
    NotStreaming,
    /// Needs a signed-in HEOS account.
    SignedOut,
    /// The music service does not answer, or HEOS itself, while the receiver is connected.
    ServiceUnavailable,
    /// The queue is not the one shown any more.
    ListChanged,
    /// The graphic EQ may have other curves by now, as after a change of the source; they are read
    /// again.
    CurvesChanged,
    /// The receiver answered with an error of its own.
    ReportedByReceiver { code: String },
    /// Anything else; `detail` is English and for a report of the problem, not for the screen.
    Failed { detail: String },
}

impl CommandOutcome {
    pub(crate) fn refused(reason: RefusalReason) -> Self {
        Self::Refused { reason }
    }

    pub(crate) fn blocked(block: BlockReason) -> Self {
        match block {
            BlockReason::Offline => Self::NotConnected,
            BlockReason::NotReadYet => Self::refused(RefusalReason::ValueUnknown),
            block => Self::refused(RefusalReason::Blocked { block }),
        }
    }
}

impl From<Result<Confirmation, Error>> for CommandOutcome {
    fn from(result: Result<Confirmation, Error>) -> Self {
        match result {
            Ok(confirmation) if confirmation.sent => Self::Confirmed,
            Ok(_) => Self::AlreadySet,
            Err(error) => error.into(),
        }
    }
}

impl From<Error> for CommandOutcome {
    /// Without a catch-all: a new error of the core has to be given its outcome here.
    fn from(error: Error) -> Self {
        let reason = match error {
            Error::Connection(_) | Error::Shutdown => return Self::NotConnected,
            Error::Unconfirmed { .. } => return Self::NotConfirmed,
            Error::Superseded => return Self::Superseded,
            Error::QuietLimit(refusal) => return refusal.into(),
            Error::Unsupported(reason) if reason == NOT_ON_HEOS_SOURCE => {
                RefusalReason::NotStreaming
            }
            Error::Unsupported(_) => RefusalReason::NotSupported,
            Error::OutOfRange(_) => RefusalReason::OutOfRange,
            Error::DeviceReported(code) => RefusalReason::ReportedByReceiver { code },
            Error::HeosSignedOut(_) => RefusalReason::SignedOut,
            Error::HeosServiceUnavailable(_) | Error::HeosConnection(_) => {
                RefusalReason::ServiceUnavailable
            }
            Error::QueueChanged(_) | Error::FavouriteMoved(_) => RefusalReason::ListChanged,
            Error::DiracSlotsMissing => RefusalReason::NoDiracFilter,
            Error::SoundModeEntryNotReached(_) => RefusalReason::SoundModeNotReached,
            Error::HdmiTestRefused(_)
            | Error::Unreadable { .. }
            | Error::Malformed(_)
            | Error::Configuration(_) => RefusalReason::Failed {
                detail: error.to_string(),
            },
        };
        Self::Refused { reason }
    }
}

impl From<QuietRefusal> for CommandOutcome {
    fn from(refusal: QuietRefusal) -> Self {
        match refusal {
            QuietRefusal::AboveQuiet | QuietRefusal::StepWouldPassQuiet { .. } => Self::NeedsLoud,
            QuietRefusal::UnknownVolume => Self::refused(RefusalReason::ValueUnknown),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use denon_core::HdmiTestRefusal;

    use super::*;

    fn failed(error: &Error) -> CommandOutcome {
        let detail = error.to_string();
        CommandOutcome::refused(RefusalReason::Failed { detail })
    }

    #[test]
    fn every_core_error_has_an_outcome() {
        let text = || "x".to_owned();
        let refused = CommandOutcome::refused;
        let code = text();
        for (error, wanted) in [
            (Error::Connection(text()), CommandOutcome::NotConnected),
            (Error::Shutdown, CommandOutcome::NotConnected),
            (
                Error::Unconfirmed { command: text() },
                CommandOutcome::NotConfirmed,
            ),
            (Error::Superseded, CommandOutcome::Superseded),
            (
                Error::QuietLimit(QuietRefusal::AboveQuiet),
                CommandOutcome::NeedsLoud,
            ),
            (
                Error::QuietLimit(QuietRefusal::StepWouldPassQuiet { from_decibels: 0.0 }),
                CommandOutcome::NeedsLoud,
            ),
            (
                Error::QuietLimit(QuietRefusal::UnknownVolume),
                refused(RefusalReason::ValueUnknown),
            ),
            (
                Error::Unsupported(NOT_ON_HEOS_SOURCE.to_owned()),
                refused(RefusalReason::NotStreaming),
            ),
            (
                Error::Unsupported(text()),
                refused(RefusalReason::NotSupported),
            ),
            (
                Error::OutOfRange(text()),
                refused(RefusalReason::OutOfRange),
            ),
            (
                Error::DeviceReported(text()),
                refused(RefusalReason::ReportedByReceiver { code }),
            ),
            (
                Error::HeosSignedOut(text()),
                refused(RefusalReason::SignedOut),
            ),
            (
                Error::HeosServiceUnavailable(text()),
                refused(RefusalReason::ServiceUnavailable),
            ),
            (
                Error::HeosConnection(text()),
                refused(RefusalReason::ServiceUnavailable),
            ),
            (
                Error::QueueChanged(text()),
                refused(RefusalReason::ListChanged),
            ),
            (
                Error::FavouriteMoved(text()),
                refused(RefusalReason::ListChanged),
            ),
            (
                Error::DiracSlotsMissing,
                refused(RefusalReason::NoDiracFilter),
            ),
            (
                Error::SoundModeEntryNotReached(text()),
                refused(RefusalReason::SoundModeNotReached),
            ),
        ] {
            assert_eq!(CommandOutcome::from(error.clone()), wanted, "{error:?}");
        }
        for error in [
            Error::HdmiTestRefused(HdmiTestRefusal::Offline),
            Error::Unreadable { raw: text() },
            Error::Malformed(text()),
            Error::Configuration(text()),
        ] {
            assert_eq!(CommandOutcome::from(error.clone()), failed(&error));
        }
    }

    #[test]
    fn a_value_the_receiver_had_is_not_called_confirmed() {
        let confirmation = |sent| {
            Ok(Confirmation {
                line: "MUON".to_owned(),
                latency: Duration::ZERO,
                sent,
            })
        };
        let outcome = |sent| CommandOutcome::from(confirmation(sent));
        assert_eq!(outcome(true), CommandOutcome::Confirmed);
        assert_eq!(outcome(false), CommandOutcome::AlreadySet);
    }
}

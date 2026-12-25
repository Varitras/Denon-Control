//! The receiver's own HDMI tests: what is needed to start one and what came of it.

use std::collections::BTreeMap;

use denon_protocol::{
    Capabilities, HdmiFault, HdmiOutput, KnownSource, ReceiverState, TestedSignals,
};

use crate::connection::ConnectionState;

/// A test of the source the main zone plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiTest {
    /// The picture from the player to the TV.
    Video,
    /// The sound from the player to the receiver.
    Audio,
    /// The player's input, with the signal that comes in and goes out.
    Input,
}

/// Why no test can be started now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiTestRefusal {
    Offline,
    /// The tests were never tried on this model.
    OtherModel,
    MainZoneOff,
    /// The main zone plays a source without HDMI settings.
    NoHdmiSource,
    NoPicture,
    AlreadyRunning,
}

/// Why a test that was started has no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoHdmiTestResult {
    TimedOut,
    /// The receiver did not answer, or not in a form known.
    NotRead,
    /// The main zone went off or plays another source.
    SourceChanged,
    Disconnected,
    /// The web page or another device ended the test.
    EndedElsewhere,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiTestResult {
    Passed,
    Failed(HdmiFault),
    /// The receiver finds no device at the input to test.
    NoDevice,
    None(NoHdmiTestResult),
}

/// A test that ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HdmiTestRun {
    pub source: KnownSource,
    pub result: HdmiTestResult,
    /// What an input test measured.
    pub signals: Option<TestedSignals>,
    /// The HDCP version of each TV that told one; only an input test asks for it.
    pub television_hdcp: BTreeMap<HdmiOutput, String>,
    /// Whether the receiver took the end of the test.
    pub is_ended: bool,
}

/// The source a test started now would run on, or why none can start. Asked by the application to
/// lock its buttons and by the core before it sends anything.
pub fn check_hdmi_test(
    connection: ConnectionState,
    state: &ReceiverState,
    capabilities: Option<&Capabilities>,
) -> Result<KnownSource, HdmiTestRefusal> {
    let _ = (connection, state, capabilities);
    Err(HdmiTestRefusal::OtherModel)
}

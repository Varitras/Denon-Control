//! The web pages of the receiver's own HDMI tests (`/ajax/advanced/`, X3800H, 2026-12-25): what
//! starts and ends a test and what its page tells meanwhile.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::ProtocolError;
use crate::hdmi_info::HdmiOutput;

pub const HDMI_TESTS_AREA: &str = "advanced";

/// A page that is started, asked for its status and ended the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiTestPage {
    Video,
    Audio,
    /// The search for devices at the inputs, which the receiver needs before an input test.
    DeviceSearch,
    /// The test of one input, named by its web index.
    Input(&'static str),
}

/// What the status of a page says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiTestCourse {
    Idle,
    Running,
    Passed,
    Failed,
}

impl HdmiTestPage {
    /// The query that reads the page.
    pub fn read_query(self) -> String {
        String::new()
    }

    /// The query that starts the test.
    pub fn start_query(self) -> String {
        String::new()
    }

    /// The queries that end the test or acknowledge its result, in order.
    pub fn end_queries(self) -> Vec<String> {
        Vec::new()
    }

    pub fn course(self, status: u16) -> HdmiTestCourse {
        let _ = status;
        HdmiTestCourse::Idle
    }

    /// The fault a failed test reports with `status`.
    pub fn fault(self, status: u16) -> HdmiFault {
        HdmiFault::Other(status)
    }
}

/// What the status read before a start says: that of an input means something else then than while
/// its test runs.
pub fn course_before_start(status: u16) -> HdmiTestCourse {
    let _ = status;
    HdmiTestCourse::Idle
}

/// Where the video or audio test found a fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiFaultPart {
    /// The picture from the player to the receiver.
    Player,
    /// The picture from the receiver to the TV at this output.
    Television(HdmiOutput),
    Sound,
}

/// Why a test failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiFault {
    /// Counted from 1 within its part; shown as the receiver's own code.
    Known(HdmiFaultPart, u16),
    /// A status without a known meaning.
    Other(u16),
}

impl fmt::Display for HdmiFault {
    /// `V1-01`, as the receiver's web page and Denon's support name it.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

/// One side of the signal an input test measured, in the receiver's words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestedSignal {
    pub resolution: Option<String>,
    pub colour_space: Option<String>,
    pub depth: Option<String>,
    pub hdcp: Option<String>,
}

/// What an input test measured.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestedSignals {
    pub input: TestedSignal,
    pub output: TestedSignal,
}

/// What the search for devices found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundDevices {
    /// The web indices of the inputs with a device.
    pub inputs: BTreeSet<String>,
    /// The HDCP version of each TV that tells one.
    pub television_hdcp: BTreeMap<HdmiOutput, String>,
}

/// The status of a test page; `None` for a page without one.
pub fn parse_hdmi_test_status(body: &str) -> Result<Option<u16>, ProtocolError> {
    let _ = body;
    Ok(None)
}

/// The signals on the page of an input test; empty before it ended.
pub fn parse_tested_signals(body: &str) -> Result<TestedSignals, ProtocolError> {
    let _ = body;
    Ok(TestedSignals::default())
}

pub fn parse_found_devices(body: &str) -> Result<FoundDevices, ProtocolError> {
    let _ = body;
    Ok(FoundDevices::default())
}

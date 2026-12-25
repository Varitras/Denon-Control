//! The web pages of the receiver's own HDMI tests (`/ajax/advanced/`, X3800H, 2026-12-25): what
//! starts and ends a test and what its page tells meanwhile.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::ProtocolError;
use crate::hdmi_info::HdmiOutput;
use crate::heos::malformed;
use crate::web_sound_mode::encode_uri_component;
use crate::xml_tree::{XmlElement, parse_xml_tree};

pub const HDMI_TESTS_AREA: &str = "advanced";

const VIDEO_TYPE: u16 = 5;
const AUDIO_TYPE: u16 = 6;
const CABLE_TYPE: u16 = 7;
const DEVICE_SEARCH_TYPE: u16 = 10;
const INPUT_TYPE: u16 = 11;

const STATUS_RUNNING: u16 = 2;
const STATUS_PASSED: u16 = 3;
/// The first status of the video and the audio test that stands for a fault.
const FIRST_FAULT: u16 = STATUS_PASSED + 1;
const DEVICE_FOUND: &str = "1";
const NOT_TOLD: &str = "---";
/// The two TVs of the device search.
const TELEVISIONS: [(HdmiOutput, &str); 2] = [(HdmiOutput::One, "TV1"), (HdmiOutput::Two, "TV2")];

/// A page that is started, asked for its status and ended the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiTestPage {
    Video,
    Audio,
    /// The test of a cable between an input and an output. It lifts the maximum resolution of the
    /// source playing and leaves it so.
    Cable,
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
    fn number(self) -> u16 {
        match self {
            Self::Video => VIDEO_TYPE,
            Self::Audio => AUDIO_TYPE,
            Self::Cable => CABLE_TYPE,
            Self::DeviceSearch => DEVICE_SEARCH_TYPE,
            Self::Input(_) => INPUT_TYPE,
        }
    }

    /// The query that reads the page.
    pub fn read_query(self) -> String {
        let number = self.number();
        match self {
            Self::Input(index) => format!("type={number}&opt1={index}"),
            _ => format!("type={number}"),
        }
    }

    /// The query that starts the test.
    pub fn start_query(self) -> String {
        let data = match self {
            Self::Video | Self::Audio | Self::Cable => "<value>0</value>".to_owned(),
            Self::DeviceSearch => "<DeviceDetect><Value>0</Value></DeviceDetect>".to_owned(),
            Self::Input(index) => source_test(index, "0"),
        };
        self.set_query(&data)
    }

    /// The queries that end the test or acknowledge its result, in order.
    pub fn end_queries(self) -> Vec<String> {
        let data = match self {
            Self::Video | Self::Audio | Self::Cable => vec!["<value>1</value>".to_owned()],
            Self::DeviceSearch => vec!["<DeviceDetect><Value>1</Value></DeviceDetect>".to_owned()],
            Self::Input(index) => vec![
                source_test(index, "4"),
                "<SourceTestCancel>1</SourceTestCancel>".to_owned(),
            ],
        };
        data.iter().map(|data| self.set_query(data)).collect()
    }

    fn set_query(self, data: &str) -> String {
        advanced_set_query(self.number(), data)
    }

    pub fn course(self, status: u16) -> HdmiTestCourse {
        match (self, status) {
            (_, STATUS_RUNNING) | (Self::Input(_), 0) => HdmiTestCourse::Running,
            (_, STATUS_PASSED) => HdmiTestCourse::Passed,
            (Self::Video | Self::Audio | Self::Cable | Self::DeviceSearch, 0 | 1) => {
                HdmiTestCourse::Idle
            }
            _ => HdmiTestCourse::Failed,
        }
    }

    /// The fault a failed test reports with `status`.
    pub fn fault(self, status: u16) -> HdmiFault {
        let parts: &[(HdmiFaultPart, u16)] = match self {
            Self::Video => &[
                (HdmiFaultPart::Player, 11),
                (HdmiFaultPart::Television(HdmiOutput::One), 7),
                (HdmiFaultPart::Television(HdmiOutput::Two), 7),
            ],
            Self::Audio => &[(HdmiFaultPart::Sound, 4)],
            Self::Cable | Self::DeviceSearch | Self::Input(_) => &[],
        };
        let mut first = FIRST_FAULT;
        for (part, count) in parts {
            if (first..first + count).contains(&status) {
                let number = status - first + 1;
                return HdmiFault::Known(*part, number);
            }
            first += count;
        }
        HdmiFault::Other(status)
    }
}

/// The query that sets `data` on the page `number`.
pub(crate) fn advanced_set_query(number: u16, data: &str) -> String {
    let data = encode_uri_component(data);
    format!("type={number}&data={data}")
}

fn source_test(index: &str, step: &str) -> String {
    format!("<SourceTest index=\"{index}\">{step}</SourceTest>")
}

/// What the status read before a start says: that of an input means something else then than while
/// its test runs.
pub fn course_before_start(status: u16) -> HdmiTestCourse {
    match status {
        0 | 1 => HdmiTestCourse::Idle,
        STATUS_RUNNING => HdmiTestCourse::Running,
        STATUS_PASSED => HdmiTestCourse::Passed,
        _ => HdmiTestCourse::Failed,
    }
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
        let (part, number) = match self {
            Self::Known(HdmiFaultPart::Player, number) => ("V1", number),
            Self::Known(HdmiFaultPart::Television(HdmiOutput::One), number) => ("V2", number),
            Self::Known(HdmiFaultPart::Television(HdmiOutput::Two), number) => ("V3", number),
            Self::Known(HdmiFaultPart::Sound, number) => ("A1", number),
            Self::Other(status) => return write!(formatter, "{status}"),
        };
        write!(formatter, "{part}-{number:02}")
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
    let page = parse_xml_tree(body)?;
    let Some(status) = page.child_text("Status") else {
        return Ok(None);
    };
    let status = status.trim().parse();
    status
        .map(Some)
        .map_err(|_| malformed("HDMI test page with an unreadable status"))
}

/// The signals on the page of an input test; empty before it ended.
pub fn parse_tested_signals(body: &str) -> Result<TestedSignals, ProtocolError> {
    let page = parse_xml_tree(body)?;
    let result = page.child("Result");
    let side = |name: &str| {
        let side = result.and_then(|result| result.child(name));
        let value = |field: &str| side.and_then(|side| told_text(side, field));
        TestedSignal {
            resolution: value("Resolution"),
            colour_space: value("ColorSpace"),
            depth: value("PixelDepth"),
            hdcp: value("HDCPVersion"),
        }
    };
    Ok(TestedSignals {
        input: side("Input"),
        output: side("Output"),
    })
}

pub fn parse_found_devices(body: &str) -> Result<FoundDevices, ProtocolError> {
    let page = parse_xml_tree(body)?;
    let sources = page
        .child("Inputs")
        .and_then(|inputs| inputs.child("List"))
        .ok_or_else(|| malformed("device search without a list of inputs"))?;
    let inputs = sources
        .children
        .iter()
        .filter(|source| source.child_text("Detected") == Some(DEVICE_FOUND))
        .filter_map(|source| source.attributes.get("index").cloned())
        .collect();
    let television_hdcp = TELEVISIONS
        .into_iter()
        .filter_map(|(output, name)| {
            let television = page.child("Outputs")?.child(name)?;
            Some((output, told_text(television, "HDCP")?))
        })
        .collect();
    Ok(FoundDevices {
        inputs,
        television_hdcp,
    })
}

/// The receiver pads some values with a space and tells an unknown one as dashes.
fn told_text(element: &XmlElement, field: &str) -> Option<String> {
    let text = element.child_text(field)?.trim();
    let is_told = !text.is_empty() && text != NOT_TOLD;
    is_told.then(|| text.to_owned())
}

//! The HDMI diagnostics of the 2022 generation: the lists of limits and input test results per
//! source. None of it is in Denon's command sheet; everything here was recorded on an X3800H
//! (2026-12-25).

use crate::Capabilities;
use crate::change::KnownSource;
use crate::setup_value::{SetupQuery, SetupValueKind, takes_tried_sets};
use crate::state::ReceiverState;

/// The word of a list for a source without that limit; measured as "No Limit" on the web page for
/// the resolution, HDCP and deep colour, inferred for the others.
const NO_LIMIT: &str = "NO";
/// The word of the EDID list for the receiver's own EDID.
const DEFAULT_EDID: &str = "DEF";
/// In the list of input tests each source has two entries, told apart by what precedes its token.
const TEST_STATUS_PREFIX: &str = "STS";
const TEST_SIGNAL_PREFIX: &str = "TRS";
const TEST_PASSED: &str = "OK";
/// Told alike for a test that failed and for a source that was never tested.
const TEST_NOT_PASSED: &str = "NG";

/// One list of the HDMI diagnostics, with a value for each source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiList {
    MaximumResolution,
    Edid,
    Hdcp,
    Hdr,
    DeepColour,
    DolbyVision,
    DtsX,
    DolbyAtmos,
    /// Whether only two-channel PCM is let through.
    TwoChannelPcm,
    /// The last test of each input, see `last_input_test`.
    InputTests,
}

impl HdmiList {
    pub const ALL: [Self; 10] = [
        Self::MaximumResolution,
        Self::Edid,
        Self::Hdcp,
        Self::Hdr,
        Self::DeepColour,
        Self::DolbyVision,
        Self::DtsX,
        Self::DolbyAtmos,
        Self::TwoChannelPcm,
        Self::InputTests,
    ];

    /// The lists whose value can hold a source back. The maximum resolution is none of them: with
    /// the enhanced 4K/8K format it always reads `4K18G`.
    pub const LIMITS: [Self; 8] = [
        Self::Edid,
        Self::Hdcp,
        Self::Hdr,
        Self::DeepColour,
        Self::DolbyVision,
        Self::DtsX,
        Self::DolbyAtmos,
        Self::TwoChannelPcm,
    ];

    pub(crate) fn query(self) -> &'static str {
        match self {
            Self::MaximumResolution => "SYHDDMAX ?",
            Self::Edid => "SYHDDEDI ?",
            Self::Hdcp => "SYHDDHCP ?",
            Self::Hdr => "SYHDDHDR ?",
            Self::DeepColour => "SYHDDDCR ?",
            Self::DolbyVision => "SYHDDDVN ?",
            Self::DtsX => "SYHDDDTS ?",
            Self::DolbyAtmos => "SYHDDDAT ?",
            Self::TwoChannelPcm => "SYHDDPCM ?",
            Self::InputTests => "SYIPTRES ?",
        }
    }

    /// Stable machine name for the CLI.
    pub(crate) fn slug(self) -> &'static str {
        match self {
            Self::MaximumResolution => "hdmi_maximum_resolutions",
            Self::Edid => "hdmi_edid",
            Self::Hdcp => "hdmi_hdcp_limits",
            Self::Hdr => "hdmi_hdr_limits",
            Self::DeepColour => "hdmi_deep_colour_limits",
            Self::DolbyVision => "hdmi_dolby_vision_limits",
            Self::DtsX => "hdmi_dts_x_limits",
            Self::DolbyAtmos => "hdmi_dolby_atmos_limits",
            Self::TwoChannelPcm => "hdmi_two_channel_pcm_limits",
            Self::InputTests => "hdmi_input_tests",
        }
    }

    /// The setup value that holds this list.
    pub fn kind(self) -> SetupValueKind {
        SetupValueKind::HdmiList(self)
    }

    /// The query that reads this list.
    pub fn setup_query(self) -> SetupQuery {
        SetupQuery::HdmiList(self)
    }

    /// Whether `value` of one of the `LIMITS` holds the source back.
    pub fn is_limit(self, value: &str) -> bool {
        let unlimited = match self {
            Self::Edid => DEFAULT_EDID,
            _ => NO_LIMIT,
        };
        value != unlimited
    }
}

/// What the receiver keeps of the last test of one input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastInputTest {
    /// Passed, with the signal then in the receiver's words (`4K60 YCbCr 4:2:0 12bit`).
    Passed(String),
    /// Never tested, or failed: the receiver tells the same for both.
    NotPassed,
    /// A word never seen, as told.
    Other(String),
}

impl ReceiverState {
    /// The value of `list` for `source`; `None` while the receiver has not told it.
    pub fn hdmi_list_value(&self, list: HdmiList, source: KnownSource) -> Option<&str> {
        self.hdmi_list_entry(list, source.token())
    }

    /// The last test of the input of `source`; `None` while the receiver has not told it.
    pub fn last_input_test(&self, source: KnownSource) -> Option<LastInputTest> {
        let entry = |prefix: &str| {
            let name = format!("{prefix}{}", source.token());
            self.hdmi_list_entry(HdmiList::InputTests, &name)
        };
        let test = match entry(TEST_STATUS_PREFIX)? {
            TEST_PASSED => LastInputTest::Passed(entry(TEST_SIGNAL_PREFIX)?.to_owned()),
            TEST_NOT_PASSED => LastInputTest::NotPassed,
            other => LastInputTest::Other(other.to_owned()),
        };
        Some(test)
    }

    fn hdmi_list_entry(&self, list: HdmiList, name: &str) -> Option<&str> {
        let entries = self.setup_values.get(&list.kind())?.entries();
        let entry = entries.iter().find(|entry| entry.name == name)?;
        Some(&entry.value)
    }
}

/// Whether this is the model whose HDMI diagnostics were recorded; no other one is asked.
pub fn offers_hdmi_diagnostics(capabilities: Option<&Capabilities>) -> bool {
    takes_tried_sets(capabilities)
}

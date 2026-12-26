//! Further receiver settings read over Telnet: HDMI and video, the audio return channel,
//! Bluetooth transmitter and speaker preset/selection; the kinds in `SETTABLE_DEVICE_DETAILS`
//! take a set, the others are read only. Values from the FY23 protocol sheet, X3800H column,
//! pages 6-7; every query was answered by the X3800H in the read probe of 2026-10-24.

use crate::telnet::{find_token, switch, switch_token};

/// The kinds the X3800H echoed a set for in the write probe of 2026-10-25, and the Bluetooth output
/// and headphones in the one of 2026-12-26, with headphones connected. Video processing, speaker
/// selection and front speakers got no echo; the input mode was not probed.
pub const SETTABLE_DEVICE_DETAILS: [DeviceDetailKind; 7] = [
    DeviceDetailKind::Upscaler,
    DeviceDetailKind::HdmiMonitor,
    DeviceDetailKind::HdmiAudioOutput,
    DeviceDetailKind::BluetoothTransmitter,
    DeviceDetailKind::BluetoothOutput,
    DeviceDetailKind::BluetoothHeadphones,
    DeviceDetailKind::SpeakerPreset,
];

const HEADPHONES_CONNECTED: &str = "CON";
const HEADPHONES_DISCONNECTED: &str = "DIS";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceDetailKind {
    HdmiMonitor,
    HdmiAudioOutput,
    VideoProcessing,
    Upscaler,
    InputMode,
    BluetoothTransmitter,
    BluetoothOutput,
    BluetoothHeadphones,
    SpeakerPreset,
    SpeakerSelection,
    FrontSpeakers,
}

impl DeviceDetailKind {
    pub const ALL: [Self; 11] = [
        Self::HdmiMonitor,
        Self::HdmiAudioOutput,
        Self::VideoProcessing,
        Self::Upscaler,
        Self::InputMode,
        Self::BluetoothTransmitter,
        Self::BluetoothOutput,
        Self::BluetoothHeadphones,
        Self::SpeakerPreset,
        Self::SpeakerSelection,
        Self::FrontSpeakers,
    ];

    /// The query the detail round sends; `None` for the Bluetooth output, which the
    /// transmitter's `BTTX ?` answers in a second line.
    pub fn query(self) -> Option<&'static str> {
        match self {
            Self::BluetoothOutput => None,
            _ => Some(self.answering_query()),
        }
    }

    /// The query whose answer carries this detail.
    pub fn answering_query(self) -> &'static str {
        match self {
            Self::HdmiMonitor => "VSMONI ?",
            Self::HdmiAudioOutput => "VSAUDIO ?",
            Self::VideoProcessing => "VSVPM ?",
            Self::Upscaler => "VSSCH ?",
            Self::InputMode => "SD?",
            Self::BluetoothTransmitter | Self::BluetoothOutput => "BTTX ?",
            Self::BluetoothHeadphones => "OPTXM ?",
            Self::SpeakerPreset => "SPPR ?",
            Self::SpeakerSelection => "PSSP: ?",
            Self::FrontSpeakers => "PSFRONT?",
        }
    }

    /// The Telnet line prefix up to the value, including a separating space where there is one.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::HdmiMonitor => "VSMONI",
            Self::HdmiAudioOutput => "VSAUDIO ",
            Self::VideoProcessing => "VSVPM",
            Self::Upscaler => "VSSCH",
            Self::InputMode => "SD",
            Self::BluetoothTransmitter | Self::BluetoothOutput => "BTTX ",
            Self::BluetoothHeadphones => "OPTXM ",
            Self::SpeakerPreset => "SPPR ",
            Self::SpeakerSelection => "PSSP:",
            Self::FrontSpeakers => "PSFRONT ",
        }
    }

    /// Stable machine name for the CLI.
    pub fn slug(self) -> &'static str {
        match self {
            Self::HdmiMonitor => "hdmi_monitor",
            Self::HdmiAudioOutput => "hdmi_audio_output",
            Self::VideoProcessing => "video_processing",
            Self::Upscaler => "upscaler",
            Self::InputMode => "input_mode",
            Self::BluetoothTransmitter => "bluetooth_transmitter",
            Self::BluetoothOutput => "bluetooth_output",
            Self::BluetoothHeadphones => "bluetooth_headphones",
            Self::SpeakerPreset => "speaker_preset",
            Self::SpeakerSelection => "speaker_selection",
            Self::FrontSpeakers => "front_speakers",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceDetail {
    HdmiMonitor(HdmiMonitor),
    HdmiAudioOutput(HdmiAudioOutput),
    VideoProcessing(VideoProcessing),
    Upscaler(bool),
    InputMode(InputMode),
    BluetoothTransmitter(bool),
    BluetoothOutput(BluetoothOutput),
    /// Whether headphones are connected to the transmitter.
    BluetoothHeadphones(bool),
    SpeakerPreset(SpeakerPreset),
    SpeakerSelection(SpeakerSelection),
    FrontSpeakers(FrontSpeakers),
}

impl DeviceDetail {
    pub fn kind(&self) -> DeviceDetailKind {
        match self {
            Self::HdmiMonitor(_) => DeviceDetailKind::HdmiMonitor,
            Self::HdmiAudioOutput(_) => DeviceDetailKind::HdmiAudioOutput,
            Self::VideoProcessing(_) => DeviceDetailKind::VideoProcessing,
            Self::Upscaler(_) => DeviceDetailKind::Upscaler,
            Self::InputMode(_) => DeviceDetailKind::InputMode,
            Self::BluetoothTransmitter(_) => DeviceDetailKind::BluetoothTransmitter,
            Self::BluetoothOutput(_) => DeviceDetailKind::BluetoothOutput,
            Self::BluetoothHeadphones(_) => DeviceDetailKind::BluetoothHeadphones,
            Self::SpeakerPreset(_) => DeviceDetailKind::SpeakerPreset,
            Self::SpeakerSelection(_) => DeviceDetailKind::SpeakerSelection,
            Self::FrontSpeakers(_) => DeviceDetailKind::FrontSpeakers,
        }
    }

    /// `VSMONI…`, no separator.
    pub(crate) fn hdmi_monitor(value: &str) -> Option<Self> {
        find_token(&HdmiMonitor::ALL, HdmiMonitor::token, value).map(Self::HdmiMonitor)
    }

    pub(crate) fn hdmi_audio_output(value: &str) -> Option<Self> {
        find_token(&HdmiAudioOutput::ALL, HdmiAudioOutput::token, value).map(Self::HdmiAudioOutput)
    }

    /// `VSVPM…`, no separator.
    pub(crate) fn video_processing(value: &str) -> Option<Self> {
        find_token(&VideoProcessing::ALL, VideoProcessing::token, value).map(Self::VideoProcessing)
    }

    /// `VSSCH…`: the X3800H column offers only Auto and Off, the resolutions are `---`.
    pub(crate) fn upscaler(value: &str) -> Option<Self> {
        find_token(&[true, false], upscaler_token, value).map(Self::Upscaler)
    }

    /// One prefix, two settings: the transmitter switch and its output mode.
    pub(crate) fn bluetooth(value: &str) -> Option<Self> {
        let transmitter = switch(value).map(Self::BluetoothTransmitter);
        transmitter.or_else(|| {
            find_token(&BluetoothOutput::ALL, BluetoothOutput::token, value)
                .map(Self::BluetoothOutput)
        })
    }

    /// `OPTXM …`: `AVL` with the transmitter off (X3800H, 2026-12-26). When `NSA` comes is not known;
    /// no headphones were connected then.
    pub(crate) fn bluetooth_headphones(value: &str) -> Option<Self> {
        match value {
            HEADPHONES_CONNECTED => Some(Self::BluetoothHeadphones(true)),
            HEADPHONES_DISCONNECTED | "AVL" | "NSA" => Some(Self::BluetoothHeadphones(false)),
            _ => None,
        }
    }

    /// `SD…`, no separator; `7.1IN` is `---` on the X3800H.
    pub(crate) fn input_mode(value: &str) -> Option<Self> {
        find_token(&InputMode::ALL, InputMode::token, value).map(Self::InputMode)
    }

    pub(crate) fn speaker_preset(value: &str) -> Option<Self> {
        SpeakerPreset::from_token(value).map(Self::SpeakerPreset)
    }

    pub(crate) fn speaker_selection(value: &str) -> Option<Self> {
        find_token(&SpeakerSelection::ALL, SpeakerSelection::token, value)
            .map(Self::SpeakerSelection)
    }

    pub(crate) fn front_speakers(value: &str) -> Option<Self> {
        find_token(&FrontSpeakers::ALL, FrontSpeakers::token, value).map(Self::FrontSpeakers)
    }

    /// The answer form, which is also the set form.
    pub fn to_telnet(&self) -> String {
        let value = match *self {
            Self::HdmiMonitor(monitor) => monitor.token(),
            Self::HdmiAudioOutput(output) => output.token(),
            Self::VideoProcessing(mode) => mode.token(),
            Self::Upscaler(on) => upscaler_token(on),
            Self::InputMode(mode) => mode.token(),
            Self::BluetoothTransmitter(on) => switch_token(on),
            Self::BluetoothOutput(output) => output.token(),
            Self::BluetoothHeadphones(true) => HEADPHONES_CONNECTED,
            Self::BluetoothHeadphones(false) => HEADPHONES_DISCONNECTED,
            Self::SpeakerPreset(preset) => preset.token(),
            Self::SpeakerSelection(selection) => selection.token(),
            Self::FrontSpeakers(front) => front.token(),
        };
        format!("{}{value}", self.kind().prefix())
    }
}

fn upscaler_token(on: bool) -> &'static str {
    if on { "AUTO" } else { "OFF" }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiMonitor {
    Auto,
    First,
    Second,
}

impl HdmiMonitor {
    pub const ALL: [Self; 3] = [Self::Auto, Self::First, Self::Second];

    fn token(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::First => "1",
            Self::Second => "2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiAudioOutput {
    Amplifier,
    Television,
}

impl HdmiAudioOutput {
    pub const ALL: [Self; 2] = [Self::Amplifier, Self::Television];

    fn token(self) -> &'static str {
        match self {
            Self::Amplifier => "AMP",
            Self::Television => "TV",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoProcessing {
    Auto,
    Game,
    Movie,
    Bypass,
}

impl VideoProcessing {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Game, Self::Movie, Self::Bypass];

    fn token(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::Game => "GAME",
            Self::Movie => "MOVI",
            Self::Bypass => "BYP",
        }
    }
}

/// The input mode of the current source: the X3800H sent `SDAUTO` after a switch to NET and
/// `SDEARC` after a switch to TV (sound mode probe 2026-10-23), so ARC/eARC are values of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Auto,
    Hdmi,
    Digital,
    Analog,
    Arc,
    EnhancedArc,
    None,
}

impl InputMode {
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::Hdmi,
        Self::Digital,
        Self::Analog,
        Self::Arc,
        Self::EnhancedArc,
        Self::None,
    ];

    fn token(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::Hdmi => "HDMI",
            Self::Digital => "DIGITAL",
            Self::Analog => "ANALOG",
            Self::Arc => "ARC",
            Self::EnhancedArc => "EARC",
            Self::None => "NO",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothOutput {
    WithSpeakers,
    BluetoothOnly,
}

impl BluetoothOutput {
    pub const ALL: [Self; 2] = [Self::WithSpeakers, Self::BluetoothOnly];

    fn token(self) -> &'static str {
        match self {
            Self::WithSpeakers => "SP",
            Self::BluetoothOnly => "BT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpeakerPreset {
    One,
    Two,
}

impl SpeakerPreset {
    pub const ALL: [Self; 2] = [Self::One, Self::Two];

    /// The preset's number.
    pub fn token(self) -> &'static str {
        match self {
            Self::One => "1",
            Self::Two => "2",
        }
    }

    pub(crate) fn from_token(value: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::token, value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakerSelection {
    Floor,
    HeightAndFloor,
}

impl SpeakerSelection {
    pub const ALL: [Self; 2] = [Self::Floor, Self::HeightAndFloor];

    fn token(self) -> &'static str {
        match self {
            Self::Floor => "FL",
            Self::HeightAndFloor => "HF",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontSpeakers {
    A,
    B,
    AAndB,
}

impl FrontSpeakers {
    pub const ALL: [Self; 3] = [Self::A, Self::B, Self::AAndB];

    fn token(self) -> &'static str {
        match self {
            Self::A => "SPA",
            Self::B => "SPB",
            Self::AAndB => "A+B",
        }
    }
}

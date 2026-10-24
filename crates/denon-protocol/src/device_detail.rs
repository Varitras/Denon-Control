//! Further receiver settings read over Telnet: HDMI and video, the audio return channel,
//! Bluetooth transmitter and speaker preset/selection. Read only. Values from the FY23 protocol
//! sheet, X3800H column, pages 6-7; every query was answered by the X3800H in the read probe of
//! 2026-10-24.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceDetailKind {
    HdmiMonitor,
    HdmiAudioOutput,
    VideoProcessing,
    Upscaler,
    InputMode,
    BluetoothTransmitter,
    BluetoothOutput,
    SpeakerPreset,
    SpeakerSelection,
    FrontSpeakers,
}

impl DeviceDetailKind {
    pub const ALL: [Self; 10] = [
        Self::HdmiMonitor,
        Self::HdmiAudioOutput,
        Self::VideoProcessing,
        Self::Upscaler,
        Self::InputMode,
        Self::BluetoothTransmitter,
        Self::BluetoothOutput,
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
            Self::SpeakerPreset => "SPPR ?",
            Self::SpeakerSelection => "PSSP: ?",
            Self::FrontSpeakers => "PSFRONT?",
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
            Self::SpeakerPreset(_) => DeviceDetailKind::SpeakerPreset,
            Self::SpeakerSelection(_) => DeviceDetailKind::SpeakerSelection,
            Self::FrontSpeakers(_) => DeviceDetailKind::FrontSpeakers,
        }
    }

    /// `VSMONI…`, no separator.
    pub(crate) fn hdmi_monitor(value: &str) -> Option<Self> {
        let monitor = match value {
            "AUTO" => HdmiMonitor::Auto,
            "1" => HdmiMonitor::First,
            "2" => HdmiMonitor::Second,
            _ => return None,
        };
        Some(Self::HdmiMonitor(monitor))
    }

    pub(crate) fn hdmi_audio_output(value: &str) -> Option<Self> {
        let output = match value {
            "AMP" => HdmiAudioOutput::Amplifier,
            "TV" => HdmiAudioOutput::Television,
            _ => return None,
        };
        Some(Self::HdmiAudioOutput(output))
    }

    /// `VSVPM…`, no separator.
    pub(crate) fn video_processing(value: &str) -> Option<Self> {
        let mode = match value {
            "AUTO" => VideoProcessing::Auto,
            "GAME" => VideoProcessing::Game,
            "MOVI" => VideoProcessing::Movie,
            "BYP" => VideoProcessing::Bypass,
            _ => return None,
        };
        Some(Self::VideoProcessing(mode))
    }

    /// `VSSCH…`: the X3800H column offers only Auto and Off, the resolutions are `---`.
    pub(crate) fn upscaler(value: &str) -> Option<Self> {
        match value {
            "AUTO" => Some(Self::Upscaler(true)),
            "OFF" => Some(Self::Upscaler(false)),
            _ => None,
        }
    }

    /// One prefix, two settings: the transmitter switch and its output mode.
    pub(crate) fn bluetooth(value: &str) -> Option<Self> {
        match value {
            "ON" => Some(Self::BluetoothTransmitter(true)),
            "OFF" => Some(Self::BluetoothTransmitter(false)),
            "SP" => Some(Self::BluetoothOutput(BluetoothOutput::WithSpeakers)),
            "BT" => Some(Self::BluetoothOutput(BluetoothOutput::BluetoothOnly)),
            _ => None,
        }
    }

    /// `SD…`, no separator; `7.1IN` is `---` on the X3800H.
    pub(crate) fn input_mode(value: &str) -> Option<Self> {
        let mode = match value {
            "AUTO" => InputMode::Auto,
            "HDMI" => InputMode::Hdmi,
            "DIGITAL" => InputMode::Digital,
            "ANALOG" => InputMode::Analog,
            "ARC" => InputMode::Arc,
            "EARC" => InputMode::EnhancedArc,
            "NO" => InputMode::None,
            _ => return None,
        };
        Some(Self::InputMode(mode))
    }

    pub(crate) fn speaker_preset(value: &str) -> Option<Self> {
        match value {
            "1" => Some(Self::SpeakerPreset(SpeakerPreset::One)),
            "2" => Some(Self::SpeakerPreset(SpeakerPreset::Two)),
            _ => None,
        }
    }

    pub(crate) fn speaker_selection(value: &str) -> Option<Self> {
        let selection = match value {
            "FL" => SpeakerSelection::Floor,
            "HF" => SpeakerSelection::HeightAndFloor,
            _ => return None,
        };
        Some(Self::SpeakerSelection(selection))
    }

    pub(crate) fn front_speakers(value: &str) -> Option<Self> {
        let front = match value {
            "SPA" => FrontSpeakers::A,
            "SPB" => FrontSpeakers::B,
            "A+B" => FrontSpeakers::AAndB,
            _ => return None,
        };
        Some(Self::FrontSpeakers(front))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiMonitor {
    Auto,
    First,
    Second,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiAudioOutput {
    Amplifier,
    Television,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoProcessing {
    Auto,
    Game,
    Movie,
    Bypass,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothOutput {
    WithSpeakers,
    BluetoothOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakerPreset {
    One,
    Two,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakerSelection {
    Floor,
    HeightAndFloor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontSpeakers {
    A,
    B,
    AAndB,
}

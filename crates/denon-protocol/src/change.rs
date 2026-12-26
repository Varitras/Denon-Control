use std::collections::BTreeMap;
use std::fmt;

use crate::device_detail::{DeviceDetail, SpeakerPreset};
use crate::device_services::DeviceServices;
use crate::hdmi_info::{
    Colorimetry, ColourSpace, HdmiOutput, HdmiSignal, HdmiTelevision, InOut, PixelDepth,
    ResolutionEntry, SignalSide,
};
use crate::menu_mask::MenuMask;
use crate::receiver_names::ReceiverNames;
use crate::setup_value::{SetupLine, SetupQuery, SetupValue, SetupValueKind};
use crate::sound_detail::{SoundDetail, SoundDetailKind};
use crate::sound_detail_availability::Availability;
use crate::source_setup::{Connector, ConnectorKind, HdcpSetting, SignalFormat, SourceInputMode};
use crate::speaker_setup::{SpeakerSetupKind, SpeakerSetupLine};
use crate::zone2_setting::Zone2Setting;
use crate::{ChannelLevel, HeosPlayback, NowPlaying, SpeakerMap, Volume};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Zone {
    Main,
    Zone2,
}

const MAIN_VOLUME_STEP_DECIBELS: f32 = 0.5;
const ZONE2_VOLUME_STEP_DECIBELS: f32 = 1.0;

impl Zone {
    /// How far one `Command::StepVolume` moves the volume of this zone.
    pub fn volume_step_decibels(self) -> f32 {
        match self {
            Self::Main => MAIN_VOLUME_STEP_DECIBELS,
            Self::Zone2 => ZONE2_VOLUME_STEP_DECIBELS,
        }
    }
}

/// Generates a device enumeration whose `Display` is the raw device token and whose
/// `from_token` keeps tokens it does not know as `Unknown`.
macro_rules! token_enumeration {
    ($(#[$meta:meta])* $name:ident, $known:ident { $($variant:ident => $token:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $known {
            $($variant),+
        }

        impl $known {
            /// Every variant, generated with the enum so it cannot drift from it.
            pub const ALL: &[$known] = &[$($known::$variant),+];

            pub fn token(self) -> &'static str {
                match self {
                    $(Self::$variant => $token),+
                }
            }
        }

        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
        pub enum $name {
            Known($known),
            Unknown(String),
        }

        impl $name {
            pub fn from_token(token: &str) -> Self {
                match token {
                    $($token => Self::Known($known::$variant),)+
                    _ => Self::Unknown(token.to_owned()),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    Self::Known(known) => formatter.write_str(known.token()),
                    Self::Unknown(raw) => formatter.write_str(raw),
                }
            }
        }
    };
}

token_enumeration!(
    /// Input source as the receiver names it in `SI`, `Z2`, `SSFUN` and `SSSOD` lines.
    Source,
    KnownSource {
        BluRay => "BD",
        Tv => "TV",
        SatelliteCable => "SAT/CBL",
        MediaPlayer => "MPLAY",
        Game1 => "GAME1",
        Aux1 => "AUX1",
        Aux2 => "AUX2",
        Cd => "CD",
        Phono => "PHONO",
        Tuner => "TUNER",
        Network => "NET",
        Bluetooth => "BT",
        FollowMainZone => "SOURCE",
    }
);

token_enumeration!(
    /// Surround mode as reported by `MS` lines; the known tokens are the X3800H column of the
    /// 2022 protocol sheet without the Japan-only AAC modes and without the selectors `MOVIE`,
    /// `MUSIC`, `GAME`, `AUTO`, `STANDARD`, `LEFT`, `RIGHT`: those pick a mode by genre or
    /// position and echo the resulting mode, so a set of them could never be confirmed.
    SoundMode,
    KnownSoundMode {
        Direct => "DIRECT",
        PureDirect => "PURE DIRECT",
        Stereo => "STEREO",
        MultiChannelStereo => "MCH STEREO",
        RockArena => "ROCK ARENA",
        JazzClub => "JAZZ CLUB",
        MonoMovie => "MONO MOVIE",
        Matrix => "MATRIX",
        VideoGame => "VIDEO GAME",
        Auro3d => "AURO3D",
        Auro2dSurround => "AURO2DSURR",
        DolbyDigital => "DOLBY DIGITAL",
        DolbyAtmos => "DOLBY ATMOS",
        DolbyAudioDolbySurround => "DOLBY AUDIO-DSUR",
        DolbyAudioDolbyDigital => "DOLBY AUDIO-DD",
        DolbyAudioDolbyDigitalWithDolbySurround => "DOLBY AUDIO-DD+DSUR",
        DolbyAudioDolbyDigitalWithNeuralX => "DOLBY AUDIO-DD+NEURAL:X",
        DolbyAudioDolbyDigitalPlus => "DOLBY AUDIO-DD+",
        DolbyAudioDolbyDigitalPlusWithDolbySurround => "DOLBY AUDIO-DD+ +DSUR",
        DolbyAudioDolbyDigitalPlusWithNeuralX => "DOLBY AUDIO-DD+ +NEURAL:X",
        DolbyAudioTrueHd => "DOLBY AUDIO-TRUEHD",
        DolbyAudioTrueHdWithDolbySurround => "DOLBY AUDIO-TRUEHD+DSUR",
        DolbyAudioTrueHdWithNeuralX => "DOLBY AUDIO-TRUEHD+NEURAL:X",
        MultiChIn => "MULTI CH IN",
        MultiChIn71 => "MULTI CH IN 7.1",
        MultiChInWithDolbySurround => "M CH IN+DSUR",
        MultiChInWithNeuralX => "M CH IN+NEURAL:X",
        MultiChInWithVirtualX => "M CH IN+VIRTUAL:X",
        MpegH => "MPEG-H",
        DtsSurround => "DTS SURROUND",
        DtsExpress => "DTS EXPRESS",
        DtsHd => "DTS HD",
        DtsHdWithDolbySurround => "DTS HD+DSUR",
        DtsHdWithNeuralX => "DTS HD+NEURAL:X",
        DtsHdWithVirtualX => "DTS HD+VIRTUAL:X",
        DtsWithDolbySurround => "DTS+DSUR",
        DtsWithNeuralX => "DTS+NEURAL:X",
        DtsWithVirtualX => "DTS+VIRTUAL:X",
        DtsX => "DTS:X",
        DtsXWithVirtualX => "DTS:X+VIRTUAL:X",
        ImaxDts => "IMAX DTS",
        ImaxDtsWithNeuralX => "IMAX DTS+NEURAL:X",
        ImaxDtsWithVirtualX => "IMAX DTS+VIRTUAL:X",
        ImaxDtsX => "IMAX DTS:X",
        ImaxDtsXWithVirtualX => "IMAX DTS:X+VIRTUAL:X",
        NeuralX => "NEURAL:X",
        VirtualX => "VIRTUAL:X",
        DsdDirect => "DSD DIRECT",
        DsdPureDirect => "DSD PURE DIRECT",
    }
);

token_enumeration!(
    /// Category of the receiver's sound mode menu (`OPSMLALL`, `SSSMG`), the four mode buttons
    /// of the remote.
    SoundModeCategory,
    KnownSoundModeCategory {
        Movie => "MOV",
        Music => "MUS",
        Game => "GAM",
        Pure => "PUR",
    }
);

/// One entry of the receiver's sound mode menu as `OPSMLALL` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundModeMenuEntry {
    pub category: SoundModeCategory,
    /// Running number over all categories, the receiver's order.
    pub number: u8,
    pub active: bool,
    /// Display text, not an `MS` token.
    pub name: String,
}

/// The sound modes the receiver offers for the current input signal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SoundModeMenu {
    pub entries: Vec<SoundModeMenuEntry>,
    /// The category `SSSMG` reports.
    pub category: Option<SoundModeCategory>,
}

token_enumeration!(
    /// Speaker channel of `CV` channel volume lines (names as listed in `Deviceinfo.xml`).
    Channel,
    KnownChannel {
        FrontLeft => "FL",
        FrontRight => "FR",
        Center => "C",
        Subwoofer => "SW",
        Subwoofer2 => "SW2",
        Subwoofer3 => "SW3",
        Subwoofer4 => "SW4",
        SurroundLeft => "SL",
        SurroundRight => "SR",
        SurroundBack => "SB",
        SurroundBackLeft => "SBL",
        SurroundBackRight => "SBR",
        FrontHeightLeft => "FHL",
        FrontHeightRight => "FHR",
        FrontWideLeft => "FWL",
        FrontWideRight => "FWR",
        TopFrontLeft => "TFL",
        TopFrontRight => "TFR",
        TopMiddleLeft => "TML",
        TopMiddleRight => "TMR",
        TopRearLeft => "TRL",
        TopRearRight => "TRR",
        RearHeightLeft => "RHL",
        RearHeightRight => "RHR",
        SurroundHeightLeft => "SHL",
        SurroundHeightRight => "SHR",
        FrontDolbyLeft => "FDL",
        FrontDolbyRight => "FDR",
        SurroundDolbyLeft => "SDL",
        SurroundDolbyRight => "SDR",
        BackDolbyLeft => "BDL",
        BackDolbyRight => "BDR",
        TopSurround => "TS",
        CenterHeight => "CH",
    }
);

token_enumeration!(
    /// `PSDYNVOL` setting.
    DynamicVolumeLevel,
    KnownDynamicVolumeLevel {
        Off => "OFF",
        Light => "LIT",
        Medium => "MED",
        Heavy => "HEV",
    }
);

token_enumeration!(
    /// `PSMULTEQ:` setting (Audyssey models; Dirac models report `OFF`).
    MultEqMode,
    KnownMultEqMode {
        Off => "OFF",
        Audyssey => "AUDYSSEY",
        BypassLeftRight => "BYP.LR",
        Flat => "FLAT",
        Manual => "MANUAL",
    }
);

token_enumeration!(
    /// `ECO` mode setting; the device sends no separator (`ECOAUTO`).
    EcoMode,
    KnownEcoMode {
        On => "ON",
        Auto => "AUTO",
        Off => "OFF",
    }
);

token_enumeration!(
    /// `DIM` front display brightness.
    DimmerLevel,
    KnownDimmerLevel {
        Bright => "BRI",
        Dim => "DIM",
        Dark => "DAR",
        Off => "OFF",
    }
);

token_enumeration!(
    /// `STBY` main zone auto standby; the device sends no separator (`STBY30M`).
    AutoStandby,
    KnownAutoStandby {
        Minutes15 => "15M",
        Minutes30 => "30M",
        Minutes60 => "60M",
        Off => "OFF",
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepTimer {
    Off,
    Minutes(u16),
}

/// MAC address or serial number; `Debug` shows only the last characters so logs stay anonymous.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceIdentifier(String);

const VISIBLE_IDENTIFIER_CHARACTERS: usize = 4;

pub(crate) fn shortened(identifier: &str) -> String {
    let characters: Vec<char> = identifier.chars().collect();
    let visible_from = characters
        .len()
        .saturating_sub(VISIBLE_IDENTIFIER_CHARACTERS);
    let tail: String = characters[visible_from..].iter().collect();
    format!("…{tail}")
}

impl DeviceIdentifier {
    pub fn new(identifier: impl Into<String>) -> Self {
        Self(identifier.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for DeviceIdentifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&shortened(&self.0))
    }
}

/// One recognised Telnet line, decoded but not yet applied to a state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateChange {
    SystemPower {
        on: bool,
    },
    ZonePower {
        zone: Zone,
        on: bool,
    },
    ZoneVolume {
        zone: Zone,
        volume: Volume,
    },
    MaximumVolume(Volume),
    ZoneMute {
        zone: Zone,
        muted: bool,
    },
    ZoneSource {
        zone: Zone,
        source: Source,
    },
    Sleep {
        zone: Zone,
        timer: SleepTimer,
    },
    /// Slot 0 means no quick select is active.
    QuickSelect {
        zone: Zone,
        slot: u8,
    },
    SoundMode(SoundMode),
    /// One `OPSMLALL` line; the menu is published only with the closing `OPSMLALL END`.
    SoundModeMenuEntry(SoundModeMenuEntry),
    SoundModeMenuEnd,
    SoundModeCategory(SoundModeCategory),
    DynamicEq(bool),
    DynamicVolume(DynamicVolumeLevel),
    MultEq(MultEqMode),
    ReferenceLevel(u8),
    ToneControl(bool),
    /// `PSSWR`: subwoofer output in the 2-channel modes (DIRECT, STEREO).
    SubwooferMode(bool),
    /// Decibels relative to flat (device value 50 = 0 dB).
    Bass(i8),
    /// Decibels relative to flat (device value 50 = 0 dB).
    Treble(i8),
    SubwooferLevel {
        index: u8,
        level: ChannelLevel,
    },
    ChannelVolume {
        channel: Channel,
        level: ChannelLevel,
    },
    /// LFE level in decibels, 0 or negative (device value 10 = -10 dB).
    Lfe(i8),
    SoundDetail(SoundDetail),
    DeviceDetail(DeviceDetail),
    Zone2Setting(Zone2Setting),
    SpeakerSetup(SpeakerSetupLine),
    /// `SSLEV END`, `SSSDE END`, `SSCFR END`, `SSTTR END`: the list of a query is complete.
    SpeakerSetupEnd(SpeakerSetupKind),
    SetupValue(SetupLine),
    /// The answer to the query is complete; its list counts only now.
    SetupListEnd(SetupQuery),
    /// `SSHDC END`: the HDCP settings of every source are told.
    SourceHdcpListEnd,
    /// `SS48K END`: the 4K/8K formats of every source are told.
    SourceSignalFormatListEnd,
    /// Which entries of a receiver menu apply; read by `MenuMask::availability`.
    MenuMask {
        mask: MenuMask,
        digits: String,
    },
    Eco(EcoMode),
    Dimmer(DimmerLevel),
    AutoStandby(AutoStandby),
    /// `MNMEN ON`/`MNMEN OFF`: whether the on-screen setup menu is open.
    OnScreenMenu(bool),
    /// `None` when the Dirac filter is off (`PSDIRAC OFF`).
    DiracActiveSlot(Option<u8>),
    DiracSlotName {
        index: u8,
        name: String,
    },
    DiracSlotFilterLoaded {
        index: u8,
        loaded: bool,
    },
    DiracSlotFilterType {
        index: u8,
        filter_type: String,
    },
    /// `SSPRSPR<preset> NON|USE`: whether the speaker layout of the preset changed since the Dirac
    /// filters were exported.
    DiracLayoutChanged {
        preset: SpeakerPreset,
        changed: bool,
    },
    /// `PCDIRAC<source>SP<preset> <slot>|OFF`: the slot the receiver keeps for a source.
    DiracSlotOfSource {
        preset: SpeakerPreset,
        source: Source,
        slot: Option<u8>,
    },
    InputFormat(String),
    SampleRate(String),
    ChannelLayout(String),
    InputResolution(String),
    OutputResolution(String),
    /// `OPINFASP` digit map; read by `speaker_map_from_digits`.
    ActiveSpeakers(String),
    /// `OPINFINS` digit map; read by `speaker_map_from_digits`.
    InputChannels(String),
    SourceName {
        source: Source,
        name: String,
    },
    SourceUsage {
        source: Source,
        used: bool,
    },
    SourceConnector {
        source: Source,
        kind: ConnectorKind,
        connector: Connector,
    },
    SourceInputMode {
        source: Source,
        mode: SourceInputMode,
    },
    /// Whole dB relative to the source's reference.
    SourceLevel {
        source: Source,
        decibels: i8,
    },
    SourceHdcp {
        source: Source,
        setting: HdcpSetting,
    },
    /// The `<src>LIM` line of the HDCP list; its meaning is unknown, so it is kept, not shown.
    SourceHdcpLimit {
        source: Source,
        value: String,
    },
    SourceSignalFormat {
        source: Source,
        format: SignalFormat,
    },
    /// The `<src>MRC` line of the format list; its meaning is unknown, so it is kept, not shown.
    SourceFormatExtra {
        source: Source,
        value: String,
    },
    HdmiInterface {
        output: HdmiOutput,
        connected: bool,
    },
    HdmiTelevisionHdr {
        output: HdmiOutput,
        formats: Vec<String>,
    },
    /// One line of a resolution list; the list counts only at its `END`.
    HdmiResolution {
        output: HdmiOutput,
        entry: ResolutionEntry,
    },
    HdmiResolutionsEnd {
        output: HdmiOutput,
    },
    HdmiFeatures {
        output: HdmiOutput,
        features: Vec<String>,
    },
    HdmiMaxFrl {
        output: HdmiOutput,
        rate: Option<String>,
    },
    HdmiSignalHdr {
        side: SignalSide,
        value: Option<String>,
    },
    HdmiColourSpace(InOut<ColourSpace>),
    HdmiPixelDepth(InOut<PixelDepth>),
    HdmiColorimetry(InOut<Colorimetry>),
    HdmiSignalFrl {
        side: SignalSide,
        value: Option<String>,
    },
    Firmware {
        part: String,
        version: String,
    },
    /// `interface` is the device key (`MAC`, `WIFIMAC`, `BTMAC`).
    MacAddress {
        interface: String,
        address: DeviceIdentifier,
    },
    SerialNumber(DeviceIdentifier),
    /// A known line family that carries no state; the payload is dropped on purpose because
    /// some of these families carry addresses or user-given names.
    Ignored {
        family: &'static str,
    },
    Unrecognised(String),
}

/// A value of the receiver state that actually changed; the public event payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changed {
    SystemPower {
        on: bool,
    },
    ZonePower {
        zone: Zone,
        on: bool,
    },
    ZoneVolume {
        zone: Zone,
        volume: Volume,
    },
    MaximumVolume(Volume),
    ZoneMute {
        zone: Zone,
        muted: bool,
    },
    ZoneSource {
        zone: Zone,
        source: Source,
    },
    Sleep {
        zone: Zone,
        timer: SleepTimer,
    },
    QuickSelect {
        zone: Zone,
        slot: u8,
    },
    SoundMode(SoundMode),
    SoundModeMenu(SoundModeMenu),
    SoundModeCategory(SoundModeCategory),
    DynamicEq(bool),
    DynamicVolume(DynamicVolumeLevel),
    MultEq(MultEqMode),
    ReferenceLevel(u8),
    ToneControl(bool),
    SubwooferMode(bool),
    Bass(i8),
    Treble(i8),
    SubwooferLevel {
        index: u8,
        level: ChannelLevel,
    },
    ChannelVolume {
        channel: Channel,
        level: ChannelLevel,
    },
    Lfe(i8),
    SoundDetail(SoundDetail),
    DeviceDetail(DeviceDetail),
    DeviceServices(DeviceServices),
    ReceiverNames(ReceiverNames),
    /// Whether Web Control has the pages that print all setup values.
    SetupOverviewOffered(bool),
    Zone2Setting(Zone2Setting),
    SpeakerSetup(SpeakerSetupLine),
    /// The whole new value, with every entry of a list.
    SetupValue(SetupValueKind, SetupValue),
    /// The whole new map; a kind missing from it is unknown.
    SoundDetailAvailability(BTreeMap<SoundDetailKind, Availability>),
    Eco(EcoMode),
    Dimmer(DimmerLevel),
    AutoStandby(AutoStandby),
    OnScreenMenu(bool),
    DiracActiveSlot(Option<u8>),
    DiracSlotName {
        index: u8,
        name: String,
    },
    DiracSlotFilterLoaded {
        index: u8,
        loaded: bool,
    },
    DiracSlotFilterType {
        index: u8,
        filter_type: String,
    },
    /// Whether the speaker layout of the preset changed since the Dirac filters were exported.
    DiracLayoutChanged {
        preset: SpeakerPreset,
        changed: bool,
    },
    InputFormat(String),
    SampleRate(String),
    ChannelLayout(String),
    InputResolution(String),
    OutputResolution(String),
    ActiveSpeakers(String),
    InputChannels(String),
    SourceName {
        source: Source,
        name: String,
    },
    SourceUsage {
        source: Source,
        used: bool,
    },
    SourceConnector {
        source: Source,
        kind: ConnectorKind,
        connector: Connector,
    },
    SourceInputMode {
        source: Source,
        mode: SourceInputMode,
    },
    /// Whole dB relative to the source's reference.
    SourceLevel {
        source: Source,
        decibels: i8,
    },
    SourceHdcp {
        source: Source,
        setting: HdcpSetting,
    },
    /// The `<src>LIM` line of the HDCP list; its meaning is unknown, so it is kept, not shown.
    SourceHdcpLimit {
        source: Source,
        value: String,
    },
    SourceSignalFormat {
        source: Source,
        format: SignalFormat,
    },
    /// The `<src>MRC` line of the format list; its meaning is unknown, so it is kept, not shown.
    SourceFormatExtra {
        source: Source,
        value: String,
    },
    /// The whole new value of the output's TV.
    HdmiTelevision(HdmiOutput, HdmiTelevision),
    HdmiSignal(HdmiSignal),
    Firmware {
        part: String,
        version: String,
    },
    MacAddress(DeviceIdentifier),
    SerialNumber(DeviceIdentifier),
    /// HEOS now playing; `None` when nothing plays or the main zone left the HEOS source.
    Media(Option<NowPlaying>),
    Playback(Option<HeosPlayback>),
    /// The channel grids of the info screen, new whenever `OPINFINS` or `OPINFASP` change.
    SpeakerMap(SpeakerMap),
    /// Whether Audyssey is calibrated, read from the audio page after synchronisation.
    AudysseyCalibrated(bool),
    HeadphonesPlugged(bool),
    /// Whether the receiver still looks for the Bluetooth headphones it tells as connected.
    HeadphonesSearched(bool),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_trip_and_unknown_keeps_raw_text() {
        assert_eq!(
            Source::from_token("SAT/CBL"),
            Source::Known(KnownSource::SatelliteCable)
        );
        assert_eq!(Source::from_token("SAT/CBL").to_string(), "SAT/CBL");
        assert_eq!(Source::from_token("DVD"), Source::Unknown("DVD".to_owned()));
        assert_eq!(Source::from_token("DVD").to_string(), "DVD");
        assert_eq!(
            SoundMode::from_token("MULTI CH IN").to_string(),
            "MULTI CH IN"
        );
    }

    #[test]
    fn device_identifier_debug_shows_last_four_characters() {
        let identifier = DeviceIdentifier::new("0005CD123456");
        assert_eq!(format!("{identifier:?}"), "…3456");
        assert_eq!(format!("{:?}", DeviceIdentifier::new("AB")), "…AB");
    }
}

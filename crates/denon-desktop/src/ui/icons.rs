//! The symbols the app draws, as characters of the embedded Tabler Icons subset
//! (`assets/fonts/TablerIcons-subset.ttf`). The subset holds exactly these codepoints; rebuild it
//! when this list changes, a test checks that every symbol has its glyph.

use denon_core::{KnownSource, Source};

use crate::model::dashboard::DashboardTab;
use crate::model::layout::SignalValue;
use crate::text::Text;

pub const DEVICE_MENU: char = '\u{EA94}';
pub const CUSTOMISE: char = '\u{F02C}';
pub const SETTINGS: char = '\u{EB20}';
pub const POWER: char = '\u{EB0D}';
pub const VOLUME: char = '\u{EB51}';
pub const MUTE: char = '\u{F1C3}';
pub const SOURCE: char = '\u{F00A}';
pub const QUICK_SELECT: char = '\u{EA38}';
pub const SLEEP: char = '\u{EAF8}';
const HOME: char = '\u{EAC1}';
const LISTEN: char = '\u{EABD}';
const SOUND: char = '\u{EC38}';
const SIGNAL: char = '\u{ECD4}';
pub const SPEAKER: char = '\u{EA8B}';
pub const DEVICE: char = '\u{EF8E}';
const SATELLITE: char = '\u{F094}';
const MEDIA_PLAYER: char = '\u{F1D3}';
const DISC: char = '\u{EA90}';
const GAME: char = '\u{F1D2}';
pub const PLUG: char = '\u{EBD9}';
const TV: char = '\u{EA8D}';
const VINYL: char = '\u{F00D}';
const RADIO: char = '\u{EF2D}';
const NETWORK: char = '\u{EB54}';
const BLUETOOTH: char = '\u{EA37}';
const PICTURE: char = '\u{EA89}';
const MUSIC: char = '\u{EAFC}';
pub const ROOM: char = '\u{F338}';
const FILTER: char = '\u{EAA5}';
const ECO: char = '\u{ED4F}';
const DIMMER: char = '\u{EE1A}';
const STANDBY: char = '\u{F548}';
const CAST: char = '\u{EA56}';
const SPOTIFY: char = '\u{ED03}';
const LOCK: char = '\u{EAE2}';
const DIALOGUE: char = '\u{EAED}';
const DELAY: char = '\u{EA70}';
const RESTORER: char = '\u{F6D7}';
const BASS: char = '\u{EC88}';
const TREBLE: char = '\u{EC8B}';
const LOW_FREQUENCY: char = '\u{ECD5}';
const LOUDNESS: char = '\u{EB4F}';
const MOVIE: char = '\u{EAFA}';
const SPREAD: char = '\u{EB59}';
const VIRTUAL: char = '\u{FA97}';
const EQUALISER: char = '\u{EC37}';
const CURVE: char = '\u{EA5C}';
const COMPRESSION: char = '\u{EA29}';
const LEVEL: char = '\u{EAB1}';
/// For a setting row without a symbol of its own, so no row shows an empty gap.
pub const GENERIC: char = '\u{EB0C}';
const SAMPLE_RATE: char = '\u{EA59}';
const VIDEO: char = '\u{ED22}';
const UPSCALE: char = '\u{EA28}';
const PRESET: char = '\u{EF11}';
/// The history window's button shares the delay rows' clock; the subset holds it already.
pub const HISTORY: char = DELAY;

/// The on-screen menu remote's arrow keys and its window button.
pub const CHEVRON_UP: char = '\u{EA62}';
pub const CHEVRON_DOWN: char = '\u{EA5F}';
pub const CHEVRON_LEFT: char = '\u{EA60}';
pub const CHEVRON_RIGHT: char = '\u{EA61}';
pub const REMOTE: char = '\u{F792}';
pub const OVERVIEW: char = '\u{EF40}';

/// The library window's tabs, rows and buttons.
pub const FAVOURITES: char = '\u{EB2E}';
pub const PLAYLIST: char = '\u{EB6B}';
pub const SERVICES: char = '\u{EBB6}';
pub const FOLDER: char = '\u{EAAD}';
pub const REMOVE: char = '\u{EB41}';
pub const REFRESH: char = '\u{EB13}';
pub const CLOSE: char = '\u{EB55}';
pub const SEARCH: char = '\u{FDAA}';
pub const MORE: char = '\u{EA95}';

/// Every symbol above, for the subset font and its test.
pub const ALL: [char; 69] = [
    DEVICE_MENU,
    CUSTOMISE,
    SETTINGS,
    POWER,
    VOLUME,
    MUTE,
    SOURCE,
    QUICK_SELECT,
    SLEEP,
    HOME,
    LISTEN,
    SOUND,
    SIGNAL,
    SPEAKER,
    DEVICE,
    SATELLITE,
    MEDIA_PLAYER,
    DISC,
    GAME,
    PLUG,
    TV,
    VINYL,
    RADIO,
    NETWORK,
    BLUETOOTH,
    PICTURE,
    MUSIC,
    ROOM,
    FILTER,
    ECO,
    DIMMER,
    STANDBY,
    CAST,
    SPOTIFY,
    LOCK,
    DIALOGUE,
    DELAY,
    RESTORER,
    BASS,
    TREBLE,
    LOW_FREQUENCY,
    LOUDNESS,
    MOVIE,
    SPREAD,
    VIRTUAL,
    EQUALISER,
    CURVE,
    COMPRESSION,
    LEVEL,
    GENERIC,
    SAMPLE_RATE,
    VIDEO,
    UPSCALE,
    PRESET,
    CHEVRON_UP,
    CHEVRON_DOWN,
    CHEVRON_LEFT,
    CHEVRON_RIGHT,
    REMOTE,
    OVERVIEW,
    FAVOURITES,
    PLAYLIST,
    SERVICES,
    FOLDER,
    REMOVE,
    REFRESH,
    CLOSE,
    SEARCH,
    MORE,
];

/// `text` without the symbols in it, for what a screen reader reads: the symbols are
/// private-use characters it would spell out.
pub fn without_symbols(text: &str) -> String {
    let symbols = '\u{E000}'..='\u{F8FF}';
    let kept: String = text.chars().filter(|c| !symbols.contains(c)).collect();
    kept.trim().to_owned()
}

/// The symbol of a row label; a setting without one here gets [`GENERIC`]. Rows named by data
/// (a channel, a speaker) get none.
pub fn for_text(text: Text) -> Option<char> {
    let symbol = match text {
        Text::Power | Text::PowerOnVolume | Text::HdmiPowerOffControl => POWER,
        Text::Volume
        | Text::VolumeDisplay
        | Text::VolumeLimitSetting
        | Text::OnScreenVolume
        | Text::Zone2VolumeLevel => VOLUME,
        Text::Mute | Text::MuteLevel => MUTE,
        Text::Source => SOURCE,
        Text::QuickSelect => QUICK_SELECT,
        Text::SleepTimer => SLEEP,
        Text::SoundMode | Text::MusicSource | Text::NowPlayingDisplay => MUSIC,
        Text::DiracSlot | Text::ContainmentAmount | Text::AudysseyLfc => ROOM,
        Text::ToneControl => SOUND,
        Text::Bass => BASS,
        Text::Treble => TREBLE,
        Text::Lfe => LOW_FREQUENCY,
        Text::Zone2
        | Text::AllZoneStereo
        | Text::Zone2Channels
        | Text::SpeakerSelection
        | Text::FrontSpeakers
        | Text::Subwoofer
        | Text::SubwooferMode
        | Text::ChannelLayout
        | Text::FrontLeft
        | Text::FrontRight => SPEAKER,
        Text::DiracFilter | Text::HighPassFilter | Text::ImaxHighPass | Text::ImaxLowPass => FILTER,
        Text::EcoMode | Text::HdmiPowerSaving => ECO,
        Text::Dimmer => DIMMER,
        Text::AutoStandby => STANDBY,
        Text::InputFormat | Text::TelevisionDataRate | Text::SignalDataRate => SIGNAL,
        Text::InputResolution
        | Text::OutputResolution
        | Text::HdmiMonitor
        | Text::ScreenSaver
        | Text::WideScreenDisplay
        | Text::TelevisionHdr
        | Text::SignalHdr => PICTURE,
        Text::Television
        | Text::TelevisionFeatures
        | Text::TelevisionFormat
        | Text::TvAudioSwitching => TV,
        Text::ColourSpace | Text::Colorimetry | Text::VideoSelect => VIDEO,
        Text::ColourDepth => LEVEL,
        Text::HdcpLabel => LOCK,
        Text::SignalFormatLabel => UPSCALE,
        Text::SampleRate => SAMPLE_RATE,
        Text::VideoProcessing => VIDEO,
        Text::Upscaler => UPSCALE,
        Text::SpeakerPreset => PRESET,
        Text::InputMode | Text::RemoteSourceSelect => SOURCE,
        Text::HdmiAudio
        | Text::HdmiAudioOutput
        | Text::HdmiCheckConnection
        | Text::HdmiControl
        | Text::HdmiPassThrough
        | Text::HdmiPassThroughSource
        | Text::Arc
        | Text::TriggerOutput
        | Text::TriggerAssignments => PLUG,
        Text::NetworkControl => NETWORK,
        Text::AirPlay => CAST,
        Text::SpotifyConnect => SPOTIFY,
        Text::BluetoothHeadphones
        | Text::BluetoothHeadphonesConnected
        | Text::BluetoothOutput
        | Text::BluetoothTransmitter => BLUETOOTH,
        Text::MenuLock | Text::SetupLock => LOCK,
        Text::DialogueEnhancer | Text::DialogControl => DIALOGUE,
        Text::AudioDelay
        | Text::AutoLipSync
        | Text::BassSync
        | Text::DelayTime
        | Text::TimeZone => DELAY,
        Text::HeadphoneEq | Text::HeadphonesPluggedIn => LISTEN,
        Text::Restorer => RESTORER,
        Text::DynamicEq => CURVE,
        Text::DynamicVolume | Text::LoudnessManagement => LOUDNESS,
        Text::MultEq | Text::GraphicEq | Text::EqualizerSpeakers => EQUALISER,
        Text::ReferenceLevel | Text::EffectLevel => LEVEL,
        Text::CinemaEq | Text::Imax | Text::ImaxAudio | Text::ImaxSubwooferOutput => MOVIE,
        Text::DynamicCompression => COMPRESSION,
        Text::CenterSpread => SPREAD,
        Text::SpeakerVirtualizer
        | Text::NeuralX
        | Text::AuroMaticPreset
        | Text::AuroMaticStrength
        | Text::AuroMaticMode => VIRTUAL,
        _ => return None,
    };
    Some(symbol)
}

pub fn tab(tab: DashboardTab) -> char {
    match tab {
        DashboardTab::Home => HOME,
        DashboardTab::Listen => LISTEN,
        DashboardTab::Sound => SOUND,
        DashboardTab::Signal => SIGNAL,
        DashboardTab::Zone2 => SPEAKER,
        DashboardTab::Device => DEVICE,
    }
}

/// By the receiver's token, so a renamed source keeps its symbol; an unknown one gets a plug.
pub fn source(token: &str) -> char {
    let Source::Known(known) = Source::from_token(token) else {
        return PLUG;
    };
    match known {
        KnownSource::BluRay | KnownSource::Cd => DISC,
        KnownSource::Tv => TV,
        KnownSource::SatelliteCable => SATELLITE,
        KnownSource::MediaPlayer => MEDIA_PLAYER,
        KnownSource::Game1 => GAME,
        KnownSource::Phono => VINYL,
        KnownSource::Tuner => RADIO,
        KnownSource::Network => NETWORK,
        KnownSource::Bluetooth => BLUETOOTH,
        KnownSource::Aux1 | KnownSource::Aux2 | KnownSource::FollowMainZone => PLUG,
    }
}

/// The sample rate needs none: its unit says what it is.
pub fn signal(value: SignalValue) -> Option<char> {
    match value {
        SignalValue::InputFormat => Some(SIGNAL),
        SignalValue::ChannelLayout => Some(SPEAKER),
        SignalValue::InputResolution | SignalValue::OutputResolution => Some(PICTURE),
        SignalValue::SampleRate => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renamed_or_unknown_source_keeps_a_symbol_by_its_token() {
        assert_eq!(source("BD"), DISC);
        assert_eq!(source("TV"), TV);
        assert_eq!(source("NET"), NETWORK);
        assert_eq!(source("SOMETHING NEW"), PLUG);
    }
}

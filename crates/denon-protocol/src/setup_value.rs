//! Values of the receiver's own setup menu that it tells over Telnet. Which of them take a set on
//! which receiver is told by `is_settable_setup_value`, and for the lists by the graphic EQ and the
//! trigger. The protocol sheet has `SV`, `MNZST` and `TR` only; the forms come from reads of an
//! X3800H and an X3600H (2026-12-18/19) and from the sets the X3800H echoed (2026-12-19 to 26).

use std::ops::RangeInclusive;

use crate::Capabilities;
use crate::change::{SoundMode, Source, StateChange};
use crate::equalizer::EqualizerSpeakers;
use crate::hdmi_diagnostics::HdmiList;
use crate::telnet::switch;

/// One setting; a list holds one value per speaker group, source or zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupValueKind {
    AllZoneStereo,
    Zone2VolumeLevel,
    Zone2VolumeLimit,
    Zone2PowerOnVolume,
    Zone2MuteLevel,
    VolumeScale,
    VolumeLimit,
    PowerOnVolume,
    MuteLevel,
    AutoLipSync,
    /// Which speakers a graphic EQ curve is set for at once, see `crate::EqualizerSpeakers`.
    EqualizerSpeakers,
    /// List by speaker group: nine bands in tenths, 500 = 0 dB, of the group's first speaker.
    EqualizerCurves,
    /// The curve of the first speaker, front left.
    EqualizerCurveOfAll,
    /// List by speaker, the curves the receiver stores.
    EqualizerCurvesOfEach,
    /// The source whose picture is shown to the sound of another one, or `OFF`. `ON` while its
    /// source is unknown.
    VideoSelect,
    /// The stored source, reported while Video Select is off too.
    VideoSelectSource,
    /// List by source: whether Video Select can show it.
    VideoSelectInputs,
    /// Whether Video Select can be set with the source playing now.
    VideoSelectOffer,
    HdmiControl,
    HdmiArc,
    HdmiPassThrough,
    HdmiPassThroughSource,
    TvAudioSwitching,
    HdmiPowerOffControl,
    HdmiPowerSaving,
    RemoteSourceSelect,
    OnScreenVolume,
    OnScreenInformation,
    TelevisionFormat,
    ScreenSaver,
    NowPlayingDisplay,
    WideScreenDisplay,
    TriggerOutput,
    /// List by zone, HDMI output and source.
    TriggerAssignments,
    MenuLanguage,
    TimeZone,
    NetworkControl,
    LfeLowPass,
    SubwooferOutput,
    /// List by speaker group.
    LfeDistribution,
    /// List by speaker group.
    BassExtraction,
    /// List by speaker group.
    SpeakerOutputs,
    AmplifierAssignment,
    /// List by speaker group, centimetres.
    DolbySpeakerDistance,
    /// List by source.
    AnalogVideoInputs,
    /// List by source, read for the HDMI diagnostics only.
    HdmiList(HdmiList),
}

impl SetupValueKind {
    pub const ALL: [Self; 55] = [
        Self::AllZoneStereo,
        Self::Zone2VolumeLevel,
        Self::Zone2VolumeLimit,
        Self::Zone2PowerOnVolume,
        Self::Zone2MuteLevel,
        Self::VolumeScale,
        Self::VolumeLimit,
        Self::PowerOnVolume,
        Self::MuteLevel,
        Self::AutoLipSync,
        Self::EqualizerSpeakers,
        Self::EqualizerCurves,
        Self::EqualizerCurveOfAll,
        Self::EqualizerCurvesOfEach,
        Self::VideoSelect,
        Self::VideoSelectSource,
        Self::VideoSelectInputs,
        Self::VideoSelectOffer,
        Self::HdmiControl,
        Self::HdmiArc,
        Self::HdmiPassThrough,
        Self::HdmiPassThroughSource,
        Self::TvAudioSwitching,
        Self::HdmiPowerOffControl,
        Self::HdmiPowerSaving,
        Self::RemoteSourceSelect,
        Self::OnScreenVolume,
        Self::OnScreenInformation,
        Self::TelevisionFormat,
        Self::ScreenSaver,
        Self::NowPlayingDisplay,
        Self::WideScreenDisplay,
        Self::TriggerOutput,
        Self::TriggerAssignments,
        Self::MenuLanguage,
        Self::TimeZone,
        Self::NetworkControl,
        Self::LfeLowPass,
        Self::SubwooferOutput,
        Self::LfeDistribution,
        Self::BassExtraction,
        Self::SpeakerOutputs,
        Self::AmplifierAssignment,
        Self::DolbySpeakerDistance,
        Self::AnalogVideoInputs,
        Self::HdmiList(HdmiList::MaximumResolution),
        Self::HdmiList(HdmiList::Edid),
        Self::HdmiList(HdmiList::Hdcp),
        Self::HdmiList(HdmiList::Hdr),
        Self::HdmiList(HdmiList::DeepColour),
        Self::HdmiList(HdmiList::DolbyVision),
        Self::HdmiList(HdmiList::DtsX),
        Self::HdmiList(HdmiList::DolbyAtmos),
        Self::HdmiList(HdmiList::TwoChannelPcm),
        Self::HdmiList(HdmiList::InputTests),
    ];

    /// Whether a number of this setting is a volume (`setup_volume`). The mute levels are not
    /// among them, nor is their number the attenuation: `040` is -40 dB, `060` is -20 dB.
    pub fn is_volume(self) -> bool {
        matches!(
            self,
            Self::Zone2VolumeLevel
                | Self::Zone2VolumeLimit
                | Self::Zone2PowerOnVolume
                | Self::VolumeLimit
                | Self::PowerOnVolume
        )
    }

    /// Whether this is a curve of the graphic EQ or says which of them it uses.
    pub fn is_of_the_graphic_eq(self) -> bool {
        matches!(
            self,
            Self::EqualizerSpeakers
                | Self::EqualizerCurves
                | Self::EqualizerCurveOfAll
                | Self::EqualizerCurvesOfEach
        )
    }

    /// Whether a set changes one entry of this list. Its line then counts at once: it confirms the
    /// set, while the end of the list follows later.
    pub fn is_set_by_entry(self) -> bool {
        self == Self::TriggerAssignments || self.is_of_the_graphic_eq()
    }

    /// The query that reads this value; of two spellings the one a set was tried in.
    pub fn query(self) -> SetupQuery {
        let rules = SETUP_RULES.iter().map(|(_, rule)| rule);
        let mut carriers = rules.filter(|(_, form)| form.carries(self));
        let (query, _) = carriers.next().expect("every kind has a rule");
        *query
    }

    /// Stable machine name for the CLI.
    pub fn slug(self) -> &'static str {
        match self {
            Self::AllZoneStereo => "all_zone_stereo",
            Self::Zone2VolumeLevel => "zone2_volume_level",
            Self::Zone2VolumeLimit => "zone2_volume_limit",
            Self::Zone2PowerOnVolume => "zone2_power_on_volume",
            Self::Zone2MuteLevel => "zone2_mute_level",
            Self::VolumeScale => "volume_scale",
            Self::VolumeLimit => "volume_limit",
            Self::PowerOnVolume => "power_on_volume",
            Self::MuteLevel => "mute_level",
            Self::AutoLipSync => "auto_lip_sync",
            Self::EqualizerSpeakers => "equalizer_speakers",
            Self::EqualizerCurves => "equalizer_curves",
            Self::EqualizerCurveOfAll => "equalizer_curve_of_all",
            Self::EqualizerCurvesOfEach => "equalizer_curves_of_each",
            Self::VideoSelect => "video_select",
            Self::VideoSelectSource => "video_select_source",
            Self::VideoSelectInputs => "video_select_inputs",
            Self::VideoSelectOffer => "video_select_offer",
            Self::HdmiControl => "hdmi_control",
            Self::HdmiArc => "hdmi_arc",
            Self::HdmiPassThrough => "hdmi_pass_through",
            Self::HdmiPassThroughSource => "hdmi_pass_through_source",
            Self::TvAudioSwitching => "tv_audio_switching",
            Self::HdmiPowerOffControl => "hdmi_power_off_control",
            Self::HdmiPowerSaving => "hdmi_power_saving",
            Self::RemoteSourceSelect => "remote_source_select",
            Self::OnScreenVolume => "on_screen_volume",
            Self::OnScreenInformation => "on_screen_information",
            Self::TelevisionFormat => "television_format",
            Self::ScreenSaver => "screen_saver",
            Self::NowPlayingDisplay => "now_playing_display",
            Self::WideScreenDisplay => "wide_screen_display",
            Self::TriggerOutput => "trigger_output",
            Self::TriggerAssignments => "trigger_assignments",
            Self::MenuLanguage => "menu_language",
            Self::TimeZone => "time_zone",
            Self::NetworkControl => "network_control",
            Self::LfeLowPass => "lfe_low_pass",
            Self::SubwooferOutput => "subwoofer_output",
            Self::LfeDistribution => "lfe_distribution",
            Self::BassExtraction => "bass_extraction",
            Self::SpeakerOutputs => "speaker_outputs",
            Self::AmplifierAssignment => "amplifier_assignment",
            Self::DolbySpeakerDistance => "dolby_speaker_distance",
            Self::AnalogVideoInputs => "analog_video_inputs",
            Self::HdmiList(list) => list.slug(),
        }
    }
}

/// One query; some answer several kinds. Two kinds are asked for in two spellings, one per
/// receiver generation, and each receiver answers only its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupQuery {
    AllZoneStereo,
    Zone2Volume,
    MainVolume,
    AutoLipSync,
    /// The X3600H's spelling of `AutoLipSync`.
    AutoLipSyncX3600h,
    /// The X3800H also answers it with the list the setting names.
    EqualizerSpeakers,
    EqualizerCurves,
    EqualizerCurveOfAll,
    EqualizerCurvesOfEach,
    VideoSelect,
    VideoSelectInputs,
    VideoSelectOffer,
    HdmiControl,
    OnScreenDisplay,
    TriggerOutput,
    TriggerAssignments,
    MenuLanguage,
    TimeZone,
    NetworkControl,
    LfeLowPass,
    SubwooferOutput,
    /// The X3600H's spelling of `SubwooferOutput`.
    SubwooferOutputX3600h,
    LfeDistribution,
    BassExtraction,
    SpeakerOutputs,
    AmplifierAssignment,
    DolbySpeakerDistance,
    AnalogVideoInputs,
    HdmiList(HdmiList),
}

impl SetupQuery {
    pub const ALL: [Self; 38] = [
        Self::AllZoneStereo,
        Self::Zone2Volume,
        Self::MainVolume,
        Self::AutoLipSync,
        Self::AutoLipSyncX3600h,
        Self::EqualizerSpeakers,
        Self::EqualizerCurves,
        Self::EqualizerCurveOfAll,
        Self::EqualizerCurvesOfEach,
        Self::VideoSelect,
        Self::VideoSelectInputs,
        Self::VideoSelectOffer,
        Self::HdmiControl,
        Self::OnScreenDisplay,
        Self::TriggerOutput,
        Self::TriggerAssignments,
        Self::MenuLanguage,
        Self::TimeZone,
        Self::NetworkControl,
        Self::LfeLowPass,
        Self::SubwooferOutput,
        Self::SubwooferOutputX3600h,
        Self::LfeDistribution,
        Self::BassExtraction,
        Self::SpeakerOutputs,
        Self::AmplifierAssignment,
        Self::DolbySpeakerDistance,
        Self::AnalogVideoInputs,
        Self::HdmiList(HdmiList::MaximumResolution),
        Self::HdmiList(HdmiList::Edid),
        Self::HdmiList(HdmiList::Hdcp),
        Self::HdmiList(HdmiList::Hdr),
        Self::HdmiList(HdmiList::DeepColour),
        Self::HdmiList(HdmiList::DolbyVision),
        Self::HdmiList(HdmiList::DtsX),
        Self::HdmiList(HdmiList::DolbyAtmos),
        Self::HdmiList(HdmiList::TwoChannelPcm),
        Self::HdmiList(HdmiList::InputTests),
    ];

    pub fn query(self) -> &'static str {
        match self {
            Self::AllZoneStereo => "MNZST?",
            Self::Zone2Volume => "SSVCTZ2S ?",
            Self::MainVolume => "SSVCTZMA ?",
            Self::AutoLipSync => "OPALS ?",
            Self::AutoLipSyncX3600h => "SSALS ?",
            Self::EqualizerSpeakers => "SSGEQSPS ?",
            Self::EqualizerCurves => "SSAEQLRS ?",
            Self::EqualizerCurveOfAll => "SSAEQALL ?",
            Self::EqualizerCurvesOfEach => "SSAEQEAC ?",
            Self::VideoSelect => "SV?",
            Self::VideoSelectInputs => "OPVSE ?",
            Self::VideoSelectOffer => "OPSTS ?",
            Self::HdmiControl => "SSHOS ?",
            Self::OnScreenDisplay => "SSOSD ?",
            Self::TriggerOutput => "TR?",
            Self::TriggerAssignments => "SSTO1 ?",
            Self::MenuLanguage => "SSLAN ?",
            Self::TimeZone => "SSTIZ ?",
            Self::NetworkControl => "NSNST ?",
            Self::LfeLowPass => "SSLFL ?",
            Self::SubwooferOutput => "SSSWO ?",
            Self::SubwooferOutputX3600h => "SSSWM ?",
            Self::LfeDistribution => "SSLDS ?",
            Self::BassExtraction => "SSBEL ?",
            Self::SpeakerOutputs => "SSSCO ?",
            Self::AmplifierAssignment => "SSPAA ?",
            Self::DolbySpeakerDistance => "SSDSS ?",
            Self::AnalogVideoInputs => "SSVDO ?",
            Self::HdmiList(list) => list.query(),
        }
    }

    /// The query a setup value line or list end answers. Two queries may carry the same kind, one
    /// per receiver generation; only the line tells which of them the receiver knows.
    pub fn answered_by(line: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(line);
        SETUP_RULES
            .iter()
            .filter(|(prefix, _)| text.starts_with(prefix))
            .max_by_key(|(prefix, _)| prefix.len())
            .map(|(_, (query, _))| *query)
    }

    /// Whether the answer to this query carries `kind`.
    pub fn reads(self, kind: SetupValueKind) -> bool {
        SETUP_RULES
            .iter()
            .any(|(_, (query, form))| *query == self && form.carries(kind))
    }

    /// Whether the answer is complete only with its `END` line.
    pub fn has_end_marker(self) -> bool {
        SETUP_RULES
            .iter()
            .any(|(_, (query, form))| *query == self && form.is_end())
    }

    pub(crate) fn needs_hdmi_diagnostics(self) -> bool {
        matches!(self, Self::HdmiList(_))
    }

    pub(crate) fn needs_zone2(self) -> bool {
        matches!(self, Self::AllZoneStereo | Self::Zone2Volume)
    }
}

/// What follows the prefix of a setup line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetupForm {
    Single(SetupValueKind),
    /// `<entry> <value>`, one line of a list.
    Entry(SetupValueKind),
    /// The whole line marks the end of the query's answer.
    End,
    /// Like `End`, with a word of unknown meaning behind it.
    EndWithWord,
    /// `ON`, `OFF` or a source, each without a separator.
    VideoSelect,
    /// Digits for the entries of the receiver's option menu.
    OptionMenu,
}

impl SetupForm {
    fn is_end(self) -> bool {
        matches!(self, Self::End | Self::EndWithWord)
    }

    fn carries(self, kind: SetupValueKind) -> bool {
        match self {
            Self::Single(carried) | Self::Entry(carried) => carried == kind,
            Self::End | Self::EndWithWord => false,
            Self::OptionMenu => kind == SetupValueKind::VideoSelectOffer,
            Self::VideoSelect => matches!(
                kind,
                SetupValueKind::VideoSelect | SetupValueKind::VideoSelectSource
            ),
        }
    }
}

pub(crate) type SetupRule = (SetupQuery, SetupForm);

const fn hdmi_entry(list: HdmiList) -> SetupRule {
    let entry = SetupForm::Entry(SetupValueKind::HdmiList(list));
    (SetupQuery::HdmiList(list), entry)
}

const fn hdmi_end(list: HdmiList) -> SetupRule {
    (SetupQuery::HdmiList(list), SetupForm::End)
}

/// Line prefix → the query it answers and the form of the rest. The longest prefix wins, so an
/// `END` line never becomes a list entry.
#[rustfmt::skip]
pub(crate) const SETUP_RULES: &[(&str, SetupRule)] = {
    use SetupForm::{End, Entry, Single};
    use SetupQuery as Query;
    use SetupValueKind as Kind;
    &[
        ("MNZST ", (Query::AllZoneStereo, Single(Kind::AllZoneStereo))),
        ("SSVCTZ2SLEV ", (Query::Zone2Volume, Single(Kind::Zone2VolumeLevel))),
        ("SSVCTZ2SLIM ", (Query::Zone2Volume, Single(Kind::Zone2VolumeLimit))),
        ("SSVCTZ2SPON ", (Query::Zone2Volume, Single(Kind::Zone2PowerOnVolume))),
        ("SSVCTZ2SMLV ", (Query::Zone2Volume, Single(Kind::Zone2MuteLevel))),
        ("SSVCTZMADIS ", (Query::MainVolume, Single(Kind::VolumeScale))),
        ("SSVCTZMALIM ", (Query::MainVolume, Single(Kind::VolumeLimit))),
        ("SSVCTZMAPON ", (Query::MainVolume, Single(Kind::PowerOnVolume))),
        ("SSVCTZMAMLV ", (Query::MainVolume, Single(Kind::MuteLevel))),
        ("OPALSSET ", (Query::AutoLipSync, Single(Kind::AutoLipSync))),
        ("SSALSSET ", (Query::AutoLipSyncX3600h, Single(Kind::AutoLipSync))),
        ("SSGEQSPS ", (Query::EqualizerSpeakers, Single(Kind::EqualizerSpeakers))),
        ("SSAEQLRS", (Query::EqualizerCurves, Entry(Kind::EqualizerCurves))),
        ("SSAEQLRSEND", (Query::EqualizerCurves, End)),
        ("SSAEQALLALL ", (Query::EqualizerCurveOfAll, Single(Kind::EqualizerCurveOfAll))),
        ("SSAEQEAC", (Query::EqualizerCurvesOfEach, Entry(Kind::EqualizerCurvesOfEach))),
        ("SSAEQEACEND", (Query::EqualizerCurvesOfEach, End)),
        ("SV", (Query::VideoSelect, SetupForm::VideoSelect)),
        ("OPVSE", (Query::VideoSelectInputs, Entry(Kind::VideoSelectInputs))),
        ("OPVSELAST ", (Query::VideoSelectInputs, SetupForm::EndWithWord)),
        ("OPSTS ", (Query::VideoSelectOffer, SetupForm::OptionMenu)),
        ("SSHOSCON ", (Query::HdmiControl, Single(Kind::HdmiControl))),
        ("SSHOSCONARC ", (Query::HdmiControl, Single(Kind::HdmiArc))),
        ("SSHOSPAS ", (Query::HdmiControl, Single(Kind::HdmiPassThrough))),
        ("SSHOSCONSTS ", (Query::HdmiControl, Single(Kind::HdmiPassThroughSource))),
        ("SSHOSTAS ", (Query::HdmiControl, Single(Kind::TvAudioSwitching))),
        ("SSHOSCONPOF ", (Query::HdmiControl, Single(Kind::HdmiPowerOffControl))),
        ("SSHOSCONPSV ", (Query::HdmiControl, Single(Kind::HdmiPowerSaving))),
        ("SSHOSRSS ", (Query::HdmiControl, Single(Kind::RemoteSourceSelect))),
        ("SSHOS END", (Query::HdmiControl, End)),
        ("SSOSDVOL ", (Query::OnScreenDisplay, Single(Kind::OnScreenVolume))),
        ("SSOSDTXT ", (Query::OnScreenDisplay, Single(Kind::OnScreenInformation))),
        ("SSOSDFMT ", (Query::OnScreenDisplay, Single(Kind::TelevisionFormat))),
        ("SSOSDSCR ", (Query::OnScreenDisplay, Single(Kind::ScreenSaver))),
        ("SSOSDPBS ", (Query::OnScreenDisplay, Single(Kind::NowPlayingDisplay))),
        ("SSOSD219 ", (Query::OnScreenDisplay, Single(Kind::WideScreenDisplay))),
        ("TR1 ", (Query::TriggerOutput, Single(Kind::TriggerOutput))),
        ("SSTO1", (Query::TriggerAssignments, Entry(Kind::TriggerAssignments))),
        ("SSTO1 END", (Query::TriggerAssignments, End)),
        ("SSLAN ", (Query::MenuLanguage, Single(Kind::MenuLanguage))),
        ("SSTIZ ", (Query::TimeZone, Single(Kind::TimeZone))),
        ("NSNST ", (Query::NetworkControl, Single(Kind::NetworkControl))),
        ("SSLFL ", (Query::LfeLowPass, Single(Kind::LfeLowPass))),
        ("SSSWO ", (Query::SubwooferOutput, Single(Kind::SubwooferOutput))),
        ("SSSWM ", (Query::SubwooferOutputX3600h, Single(Kind::SubwooferOutput))),
        ("SSLDS", (Query::LfeDistribution, Entry(Kind::LfeDistribution))),
        ("SSLDS END", (Query::LfeDistribution, End)),
        ("SSBEL", (Query::BassExtraction, Entry(Kind::BassExtraction))),
        ("SSBEL END", (Query::BassExtraction, End)),
        ("SSSCO", (Query::SpeakerOutputs, Entry(Kind::SpeakerOutputs))),
        ("SSSCO END", (Query::SpeakerOutputs, End)),
        ("SSPAAMOD ", (Query::AmplifierAssignment, Single(Kind::AmplifierAssignment))),
        ("SSDSS", (Query::DolbySpeakerDistance, Entry(Kind::DolbySpeakerDistance))),
        ("SSDSS END", (Query::DolbySpeakerDistance, End)),
        ("SSVDO", (Query::AnalogVideoInputs, Entry(Kind::AnalogVideoInputs))),
        ("SSVDO END", (Query::AnalogVideoInputs, End)),
        ("SYHDDMAX", hdmi_entry(HdmiList::MaximumResolution)),
        ("SYHDDMAX END", hdmi_end(HdmiList::MaximumResolution)),
        ("SYHDDEDI", hdmi_entry(HdmiList::Edid)),
        ("SYHDDEDI END", hdmi_end(HdmiList::Edid)),
        ("SYHDDHCP", hdmi_entry(HdmiList::Hdcp)),
        ("SYHDDHCP END", hdmi_end(HdmiList::Hdcp)),
        ("SYHDDHDR", hdmi_entry(HdmiList::Hdr)),
        ("SYHDDHDR END", hdmi_end(HdmiList::Hdr)),
        ("SYHDDDCR", hdmi_entry(HdmiList::DeepColour)),
        ("SYHDDDCR END", hdmi_end(HdmiList::DeepColour)),
        ("SYHDDDVN", hdmi_entry(HdmiList::DolbyVision)),
        ("SYHDDDVN END", hdmi_end(HdmiList::DolbyVision)),
        ("SYHDDDTS", hdmi_entry(HdmiList::DtsX)),
        ("SYHDDDTS END", hdmi_end(HdmiList::DtsX)),
        ("SYHDDDAT", hdmi_entry(HdmiList::DolbyAtmos)),
        ("SYHDDDAT END", hdmi_end(HdmiList::DolbyAtmos)),
        ("SYHDDPCM", hdmi_entry(HdmiList::TwoChannelPcm)),
        ("SYHDDPCM END", hdmi_end(HdmiList::TwoChannelPcm)),
        ("SYIPTRES", hdmi_entry(HdmiList::InputTests)),
        ("SYIPTRES END", hdmi_end(HdmiList::InputTests)),
    ]
};

/// The words, then every volume offered. Louder ones are left out: a wrong power-on volume is heard
/// only at the next power-on.
#[rustfmt::skip]
macro_rules! power_on_volumes {
    ($($word:literal),+) => {
        &[
            $($word,)+
            "01", "02", "03", "04", "05", "06", "07", "08", "09", "10",
            "11", "12", "13", "14", "15", "16", "17", "18", "19", "20",
            "21", "22", "23", "24", "25", "26", "27", "28", "29", "30",
            "31", "32", "33", "34", "35", "36", "37", "38", "39", "40",
            "41", "42", "43", "44", "45", "46", "47", "48", "49", "50",
            "51", "52", "53", "54", "55", "56", "57", "58", "59", "60",
        ]
    };
}

/// The settings the receiver takes a set for and the tokens offered for each, in the order shown.
/// Set on the X3800H (2026-12-19/24), of the power-on numbers 01, 05, 10, 40, 45, 47 and 60 (zone
/// 2: 40 and 60), of zone 2's volume level 40. The limit has two digits for the main zone and three
/// for zone 2: `SSVCTZMALIM 080` got no echo, nor did `SSOSDPBS OFF`.
#[rustfmt::skip]
pub const SETTABLE_SETUP_VALUES: &[(SetupValueKind, &[&str])] = {
    use SetupValueKind as Kind;
    &[
        (Kind::VolumeScale, &["ABS", "REL"]),
        (Kind::PowerOnVolume, power_on_volumes!["LAS", "MUT"]),
        (Kind::MuteLevel, &["MUT", "040", "060"]),
        (Kind::VolumeLimit, &["60", "70", "80", "OFF"]),
        (Kind::AllZoneStereo, &["ON", "OFF"]),
        (Kind::Zone2VolumeLevel, &[
            "VAR", "10", "15", "20", "25", "30", "35", "40", "45", "50", "55", "60",
        ]),
        (Kind::Zone2VolumeLimit, &["070", "080"]),
        (Kind::Zone2PowerOnVolume, power_on_volumes!["LAS"]),
        (Kind::Zone2MuteLevel, &["MUT", "040", "060"]),
        (Kind::AutoLipSync, &["ON", "OFF"]),
        (Kind::HdmiControl, &["ON", "OFF"]),
        (Kind::TvAudioSwitching, &["ON", "OFF"]),
        (Kind::HdmiPowerOffControl, &["ALL", "VDO", "OFF"]),
        (Kind::HdmiPowerSaving, &["ON", "OFF"]),
        (Kind::OnScreenVolume, &["BOT", "TOP", "OFF"]),
        (Kind::OnScreenInformation, &["ON", "OFF"]),
        (Kind::ScreenSaver, &["ON", "OFF"]),
        (Kind::NowPlayingDisplay, &["ALW", "30S"]),
        (Kind::WideScreenDisplay, &["ON", "OFF"]),
        (Kind::MenuLanguage, &["DEU", "ENG"]),
    ]
};

/// More of them, taken by the AVC-X3800H (2026-12-26) and never tried on another model: whether ARC
/// is off or an amplifier hangs on the trigger decides if there is sound. Of the connectors only
/// `HD2` was set.
#[rustfmt::skip]
pub const SETTABLE_ON_THE_X3800H: &[(SetupValueKind, &[&str])] = {
    use SetupValueKind as Kind;
    &[
        (Kind::HdmiArc, &["ON", "OFF"]),
        (Kind::HdmiPassThrough, &["ON", "OFF"]),
        (Kind::HdmiPassThroughSource, &["LAS", "HD1", "HD2", "HD3", "HD4", "HD5", "HD6"]),
        (Kind::TriggerOutput, &["ON", "OFF"]),
    ]
};

/// A fixed level louder than those offered is never sent.
const SETTABLE_LEVELS: RangeInclusive<u8> = 10..=60;
const SETTABLE_LEVEL_DIGITS: usize = 2;
/// Spells the lip sync `SSALS` and the main zone's limit with three digits; a set was never tried
/// for either.
const MODEL_WITH_OTHER_SPELLINGS: &str = "AVR-X3600H";

/// The only model whose Video Select and choice of graphic EQ speakers were set (2026-12-24), whose HDMI
/// diagnostics were run (2026-12-25) and whose trigger, pass-through and ARC were set (2026-12-26).
const MODEL_WITH_TRIED_SETS: &str = "AVC-X3800H";
pub(crate) const VIDEO_SELECT_OFF: &str = "OFF";
pub(crate) const VIDEO_SELECT_ON: &str = "ON";
/// The sources the protocol sheet lists for this model.
const VIDEO_SELECT_SOURCES: [&str; 8] = [
    "SAT/CBL", "BD", "TV", "MPLAY", "GAME1", "AUX1", "AUX2", "CD",
];

/// The tokens a user can choose for `kind` on this receiver; empty for a value only shown.
pub fn settable_setup_tokens(
    kind: SetupValueKind,
    capabilities: Option<&Capabilities>,
) -> &'static [&'static str] {
    let spelling_is_settable =
        capabilities.is_some_and(|receiver| receiver.model != MODEL_WITH_OTHER_SPELLINGS);
    let has_other_spelling = matches!(
        kind,
        SetupValueKind::AutoLipSync | SetupValueKind::VolumeLimit
    );
    if has_other_spelling && !spelling_is_settable {
        return &[];
    }
    let on_this_model = if takes_tried_sets(capabilities) {
        SETTABLE_ON_THE_X3800H
    } else {
        &[]
    };
    SETTABLE_SETUP_VALUES
        .iter()
        .chain(on_this_model)
        .find(|(settable, _)| *settable == kind)
        .map_or(&[], |(_, tokens)| tokens)
}

/// Whether `value` can be set on this receiver: the offered tokens and zone 2's levels between
/// them, so a change can be taken back to a level set at the receiver.
pub fn is_settable_setup_value(
    kind: SetupValueKind,
    value: &str,
    capabilities: Option<&Capabilities>,
) -> bool {
    let is_settable_level = kind == SetupValueKind::Zone2VolumeLevel
        && value.len() == SETTABLE_LEVEL_DIGITS
        && setup_volume(value).is_some_and(|level| SETTABLE_LEVELS.contains(&level));
    settable_setup_tokens(kind, capabilities).contains(&value)
        || is_settable_level
        || (takes_tried_sets(capabilities) && is_tried_value(kind, value))
}

/// Whether this is the model on which the sets were tried that no other model is offered.
pub(crate) fn takes_tried_sets(capabilities: Option<&Capabilities>) -> bool {
    capabilities.is_some_and(|receiver| receiver.model == MODEL_WITH_TRIED_SETS)
}

/// The values outside `SETTABLE_SETUP_VALUES`, which would offer them on every model.
fn is_tried_value(kind: SetupValueKind, value: &str) -> bool {
    match kind {
        SetupValueKind::VideoSelect => is_settable_picture(value),
        SetupValueKind::EqualizerSpeakers => EqualizerSpeakers::from_token(value).is_some(),
        _ => false,
    }
}

/// Whether Video Select can be set to `value`. Which source it takes now is told by
/// `VideoSelectInputs` and `VideoSelectOffer`.
fn is_settable_picture(value: &str) -> bool {
    value == VIDEO_SELECT_OFF || VIDEO_SELECT_SOURCES.contains(&value)
}

/// The line that sets `kind`, as the receiver reports it: Video Select echoes its source.
pub(crate) fn set_line(kind: SetupValueKind, value: &str) -> SetupLine {
    let names_a_source = kind == SetupValueKind::VideoSelect && value != VIDEO_SELECT_OFF;
    let told_as = if names_a_source {
        SetupValueKind::VideoSelectSource
    } else {
        kind
    };
    SetupLine::single(told_as, value)
}

/// Whether this set starts All Zone Stereo: zone 2 switches on and plays the main zone's source.
pub fn starts_all_zone_stereo(kind: SetupValueKind, value: &str) -> bool {
    kind == SetupValueKind::AllZoneStereo && switch(value) == Some(true)
}

/// `SetupValueKind::SubwooferOutput`: the subwoofer plays the LFE channel and the bass of the
/// Small speakers, not that of the Large ones.
pub const SUBWOOFER_OUTPUT_LFE: &str = "LFE";

/// The sound mode the receiver reports while All Zone Stereo runs. Its menu does not list it and
/// no set of it was tried, so it stays out of the known modes.
pub const ALL_ZONE_STEREO_MODE: &str = "ALL ZONE STEREO";

pub fn is_all_zone_stereo_mode(mode: &SoundMode) -> bool {
    matches!(mode, SoundMode::Unknown(token) if token == ALL_ZONE_STEREO_MODE)
}

/// The prefix of the set line of `kind` and the query that reads it; `None` for a list. The
/// first rule counts: `OPALS`, the only spelling of the lip sync that was ever set.
pub(crate) fn set_form(kind: SetupValueKind) -> Option<(&'static str, SetupQuery)> {
    let set_as = match kind {
        SetupValueKind::VideoSelect => SetupForm::VideoSelect,
        _ => SetupForm::Single(kind),
    };
    prefix_of(set_as)
}

fn prefix_of(wanted: SetupForm) -> Option<(&'static str, SetupQuery)> {
    SETUP_RULES
        .iter()
        .find(|(_, (_, form))| *form == wanted)
        .map(|(prefix, (query, _))| (*prefix, *query))
}

/// One line as the receiver sent it; `entry` only in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupLine {
    pub kind: SetupValueKind,
    pub entry: Option<String>,
    pub value: String,
}

impl SetupLine {
    pub fn single(kind: SetupValueKind, value: &str) -> Self {
        Self {
            kind,
            entry: None,
            value: value.to_owned(),
        }
    }

    /// The Telnet line of a value or a list entry.
    pub(crate) fn to_telnet(&self) -> String {
        let form = match self.entry {
            None => SetupForm::Single(self.kind),
            Some(_) => SetupForm::Entry(self.kind),
        };
        let prefix = prefix_of(form).map_or("", |(prefix, _)| prefix);
        let value = &self.value;
        match &self.entry {
            None => format!("{prefix}{value}"),
            Some(entry) => format!("{prefix}{entry} {value}"),
        }
    }
}

/// One value of a list, both as the receiver sent them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupEntry {
    pub name: String,
    pub value: String,
}

/// The receiver's own tokens (`ON`, `LAS`, `070`): some meanings are unknown, so none is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupValue {
    Single(String),
    /// In the order received.
    List(Vec<SetupEntry>),
}

impl SetupValue {
    /// `None` for a list.
    pub fn single(&self) -> Option<&str> {
        match self {
            Self::Single(value) => Some(value),
            Self::List(_) => None,
        }
    }

    /// Empty for a single value.
    pub fn entries(&self) -> &[SetupEntry] {
        match self {
            Self::Single(_) => &[],
            Self::List(entries) => entries,
        }
    }
}

const MAXIMUM_SETUP_VOLUME: u8 = 98;

/// The number of a volume setting (`070` = 70, `47` = 47) on the 0–98 scale; `None` for a word
/// (`OFF`, `LAS`, `MUT`, `VAR`). Unlike `Volume`, three digits are no half step here.
pub fn setup_volume(value: &str) -> Option<u8> {
    let is_number = value.bytes().all(|byte| byte.is_ascii_digit());
    if !is_number {
        return None;
    }
    value
        .parse()
        .ok()
        .filter(|volume| *volume <= MAXIMUM_SETUP_VOLUME)
}

/// The X3600H's sources that the X3800H does not have, so `KnownSource` lacks them.
const X3600H_ONLY_SOURCES: [&str; 2] = ["DVD", "GAME"];

/// `None` when the rest of the line does not have the form.
pub(crate) fn setup_change((query, form): SetupRule, rest: &str) -> Option<StateChange> {
    let line = match form {
        SetupForm::End => {
            return rest.is_empty().then_some(StateChange::SetupListEnd(query));
        }
        SetupForm::EndWithWord => return Some(StateChange::SetupListEnd(query)),
        SetupForm::Single(kind) => single(kind, rest)?,
        SetupForm::Entry(kind) => {
            let (name, value) = rest.split_once(' ')?;
            if name.is_empty() {
                return None;
            }
            SetupLine {
                entry: Some(name.to_owned()),
                ..single(kind, value)?
            }
        }
        SetupForm::VideoSelect => video_select(rest)?,
        SetupForm::OptionMenu => video_select_offer(rest),
    };
    Some(StateChange::SetupValue(line))
}

fn single(kind: SetupValueKind, value: &str) -> Option<SetupLine> {
    (!value.is_empty()).then(|| SetupLine::single(kind, value))
}

const OPTION_MENU_DIGITS: usize = 28;
/// Counted from 1. In every recording of the X3800H and the X3600H up to 2026-12-24 it was `2` with
/// the source NET and `0` with TV, SAT/CBL and MPLAY; with TV the receiver ignored the set.
const VIDEO_SELECT_POSITION: usize = 25;
const ENTRY_OFFERED: u8 = b'2';

/// Digits of another shape were never compared and offer nothing.
fn video_select_offer(digits: &str) -> SetupLine {
    let digits = digits.as_bytes();
    let is_offered =
        digits.len() == OPTION_MENU_DIGITS && digits[VIDEO_SELECT_POSITION - 1] == ENTRY_OFFERED;
    let word = if is_offered { "ON" } else { "OFF" };
    SetupLine::single(SetupValueKind::VideoSelectOffer, word)
}

/// `SV` has no separator, so only words known to belong to it count.
fn video_select(word: &str) -> Option<SetupLine> {
    if switch(word).is_some() {
        return single(SetupValueKind::VideoSelect, word);
    }
    let is_source =
        matches!(Source::from_token(word), Source::Known(_)) || X3600H_ONLY_SOURCES.contains(&word);
    if !is_source {
        return None;
    }
    single(SetupValueKind::VideoSelectSource, word)
}

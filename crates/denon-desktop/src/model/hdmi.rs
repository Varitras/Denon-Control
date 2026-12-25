//! The "TV and HDMI" card as rows: what the TVs on the HDMI outputs take, what the HDMI signal
//! carries and the playing source's HDCP and 4K/8K format.

use denon_core::{
    Colorimetry, ColourSpace, HDMI_SETTING_SOURCES, HdcpSetting, HdmiOutput, HdmiSignal, HdmiState,
    HdmiTelevision, KnownSource, PixelDepth, RATELESS_FAMILIES, SignalFormat, Source,
};

use super::action::Action;
use super::device::DeviceModel;
use crate::text::{Language, Text, tr, unnamed_code};

/// Seconds between the reads the card asks for while it is drawn: the receiver reports neither
/// an HDR start nor a TV switched on by itself (2026-12-12).
pub const HDMI_PERIODIC: f64 = 30.0;

/// 4K is 2160 lines: the raster sorts families by their lines.
const LINES_PER_K: u32 = 540;
const K_SUFFIX: char = 'K';
const PROGRESSIVE: char = 'p';
const HDCP_14_NAME: &str = "1.4";
const HDCP_CHOICES: [HdcpSetting; 2] = [HdcpSetting::Auto, HdcpSetting::Hdcp14];
const FORMAT_CHOICES: [SignalFormat; 2] = [SignalFormat::Standard, SignalFormat::Enhanced];

/// One row of the signal part, `input → output`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiSignalRow {
    Hdr,
    ColourSpace,
    PixelDepth,
    Colorimetry,
    FrlRate,
}

impl HdmiSignalRow {
    pub const ALL: [Self; 5] = [
        Self::Hdr,
        Self::ColourSpace,
        Self::PixelDepth,
        Self::Colorimetry,
        Self::FrlRate,
    ];

    pub fn label(self) -> Text {
        match self {
            Self::Hdr => Text::SignalHdr,
            Self::ColourSpace => Text::ColourSpace,
            Self::PixelDepth => Text::ColourDepth,
            Self::Colorimetry => Text::Colorimetry,
            Self::FrlRate => Text::SignalDataRate,
        }
    }
}

/// A per-source HDMI setting of the playing source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiSettingKind {
    Hdcp,
    SignalFormat,
}

impl HdmiSettingKind {
    pub const ALL: [Self; 2] = [Self::Hdcp, Self::SignalFormat];

    pub fn label(self) -> Text {
        match self {
            Self::Hdcp => Text::HdcpLabel,
            Self::SignalFormat => Text::SignalFormatLabel,
        }
    }
}

/// One family of the resolution raster; `marks` has one entry per column: `None` where the TV
/// lacks the rate, else the receiver's letters after it (meaning unknown, often empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterRow {
    pub family: String,
    pub marks: Vec<Option<String>>,
    /// What a screen reader says for the row, as the dots show it.
    pub spoken: String,
}

/// The columns (every rate the TV names, ascending) and one row per family, largest first. A
/// family the receiver names without rates is marked at its norm rate.
pub fn raster(television: &HdmiTelevision) -> (Vec<u16>, Vec<RasterRow>) {
    let rows_rates: Vec<(&str, Vec<(u16, &str)>)> = television
        .resolutions
        .iter()
        .map(|resolution| {
            let rates: Vec<(u16, &str)> = match norm_rate(&resolution.family) {
                Some(hertz) if resolution.rates.is_empty() => vec![(hertz, "")],
                _ => resolution
                    .rates
                    .iter()
                    .map(|rate| (rate.hertz, rate.suffix.as_str()))
                    .collect(),
            };
            (resolution.family.as_str(), rates)
        })
        .collect();
    let mut columns: Vec<u16> = rows_rates
        .iter()
        .flat_map(|(_, rates)| rates.iter().map(|(hertz, _)| *hertz))
        .collect();
    columns.sort_unstable();
    columns.dedup();
    let mut rows: Vec<RasterRow> = rows_rates
        .into_iter()
        .map(|(family, rates)| RasterRow {
            family: family.to_owned(),
            marks: columns
                .iter()
                .map(|column| {
                    rates
                        .iter()
                        .find(|(hertz, _)| hertz == column)
                        .map(|(_, suffix)| (*suffix).to_owned())
                })
                .collect(),
            spoken: spoken_row(family, &rates),
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(family_rank(&row.family)));
    (columns, rows)
}

fn norm_rate(family: &str) -> Option<u16> {
    RATELESS_FAMILIES
        .iter()
        .find(|(name, _)| *name == family)
        .map(|(_, hertz)| *hertz)
}

/// `1080p: 24, 25 Hz`; a suffix follows its rate after a space (`100 AB`).
fn spoken_row(family: &str, rates: &[(u16, &str)]) -> String {
    let rates: Vec<String> = rates
        .iter()
        .map(|(hertz, suffix)| {
            if suffix.is_empty() {
                return hertz.to_string();
            }
            format!("{hertz} {suffix}")
        })
        .collect();
    format!("{family}: {} Hz", rates.join(", "))
}

/// Lines, then progressive before interlaced; a family of another form sorts last.
fn family_rank(family: &str) -> (u32, bool) {
    let digits_end = family
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(family.len());
    let number: u32 = family[..digits_end].parse().unwrap_or_default();
    let in_k = family[digits_end..].starts_with(K_SUFFIX);
    let lines = if in_k {
        number.saturating_mul(LINES_PER_K)
    } else {
        number
    };
    (lines, family.contains(PROGRESSIVE))
}

/// What the TV part shows.
#[derive(Debug, PartialEq, Eq)]
pub enum TelevisionBlock<'a> {
    /// No output has reported yet: the part shows a dash.
    Unread,
    /// Every output reported, none has a device.
    NoneConnected,
    Shown(Vec<(HdmiOutput, &'a HdmiTelevision)>),
}

pub fn television_block(state: &HdmiState) -> TelevisionBlock<'_> {
    if state.televisions.is_empty() {
        return TelevisionBlock::Unread;
    }
    let shown: Vec<(HdmiOutput, &HdmiTelevision)> = state
        .televisions
        .iter()
        .filter(|(_, television)| television.connected != Some(false))
        .map(|(output, television)| (*output, television))
        .collect();
    if shown.is_empty() {
        return TelevisionBlock::NoneConnected;
    }
    TelevisionBlock::Shown(shown)
}

/// The signal rows to show; colorimetry only while a side reports one.
pub fn signal_rows(signal: &HdmiSignal) -> Vec<HdmiSignalRow> {
    let has_colorimetry = signal.colorimetry.input.is_some() || signal.colorimetry.output.is_some();
    HdmiSignalRow::ALL
        .into_iter()
        .filter(|row| *row != HdmiSignalRow::Colorimetry || has_colorimetry)
        .collect()
}

/// Input and output side of a signal row; `None` where the receiver reports nothing.
pub fn signal_value_text(
    language: Language,
    row: HdmiSignalRow,
    signal: &HdmiSignal,
) -> (Option<String>, Option<String>) {
    match row {
        HdmiSignalRow::Hdr => (signal.hdr.input.clone(), signal.hdr.output.clone()),
        HdmiSignalRow::FrlRate => (signal.frl.input.clone(), signal.frl.output.clone()),
        HdmiSignalRow::ColourSpace => {
            let text = |space: &ColourSpace| colour_space_text(language, *space);
            let space = &signal.colour_space;
            (
                space.input.as_ref().map(text),
                space.output.as_ref().map(text),
            )
        }
        HdmiSignalRow::PixelDepth => {
            let text = |depth: &PixelDepth| depth_text(language, *depth);
            let depth = &signal.depth;
            (
                depth.input.as_ref().map(text),
                depth.output.as_ref().map(text),
            )
        }
        HdmiSignalRow::Colorimetry => {
            let text = |colorimetry: &Colorimetry| colorimetry_text(language, *colorimetry);
            let colorimetry = &signal.colorimetry;
            (
                colorimetry.input.as_ref().map(text),
                colorimetry.output.as_ref().map(text),
            )
        }
    }
}

fn colour_space_text(language: Language, space: ColourSpace) -> String {
    match space {
        ColourSpace::YCbCr422 => "YCbCr 4:2:2".to_owned(),
        ColourSpace::YCbCr444 => "YCbCr 4:4:4".to_owned(),
        ColourSpace::Rgb => "RGB".to_owned(),
        ColourSpace::YCbCr420 => "YCbCr 4:2:0".to_owned(),
        ColourSpace::Bt2020 => "BT.2020".to_owned(),
        ColourSpace::Other(code) => unnamed_code(language, code),
    }
}

fn depth_text(language: Language, depth: PixelDepth) -> String {
    match depth {
        PixelDepth::Bits8 => tr(language, Text::Bits8).to_owned(),
        PixelDepth::Bits12 => tr(language, Text::Bits12).to_owned(),
        PixelDepth::Other(code) => unnamed_code(language, code),
    }
}

fn colorimetry_text(language: Language, colorimetry: Colorimetry) -> String {
    match colorimetry {
        Colorimetry::Bt2020 => "BT.2020".to_owned(),
        Colorimetry::Other(code) => unnamed_code(language, code),
    }
}

/// The words for a setting's token; a token that was never measured is shown as sent.
pub fn value_text(language: Language, kind: HdmiSettingKind, token: &str) -> String {
    let word = match kind {
        HdmiSettingKind::Hdcp => match HdcpSetting::parse(token) {
            HdcpSetting::Auto => tr(language, Text::HdcpAuto),
            HdcpSetting::Hdcp14 => HDCP_14_NAME,
            HdcpSetting::Other(_) => token,
        },
        HdmiSettingKind::SignalFormat => match SignalFormat::parse(token) {
            SignalFormat::Standard => tr(language, Text::SignalFormatStandard),
            SignalFormat::Enhanced => tr(language, Text::SignalFormatEnhanced),
            SignalFormat::Custom => tr(language, Text::SignalFormatCustom),
            SignalFormat::Other(_) => token,
        },
    };
    word.to_owned()
}

/// One HDMI setting of the playing source, with the tokens that may be picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HdmiSettingRow {
    pub kind: HdmiSettingKind,
    pub source: KnownSource,
    pub source_name: String,
    pub current: String,
    pub choices: Vec<String>,
    pub editable: bool,
}

impl HdmiSettingRow {
    /// The set for `token`; `None` for the current value, a token outside the choices or a row
    /// that is only read.
    pub fn pick(&self, token: &str) -> Option<Action> {
        let offered = self.choices.iter().any(|choice| choice == token);
        if !self.editable || !offered || token == self.current {
            return None;
        }
        let action = match self.kind {
            HdmiSettingKind::Hdcp => Action::SetHdcp {
                source: self.source,
                setting: HdcpSetting::parse(token),
            },
            HdmiSettingKind::SignalFormat => Action::SetSignalFormat {
                source: self.source,
                format: SignalFormat::parse(token),
            },
        };
        Some(action)
    }
}

/// The main zone's source's rows, one per value read; none for a source the receiver's lists do
/// not name (Tuner, HEOS …). Zone 2 plays no HDMI video.
pub fn setting_rows(model: &DeviceModel) -> Vec<HdmiSettingRow> {
    let Some(Source::Known(source)) = model.state.main.source.as_ref() else {
        return Vec::new();
    };
    let Some(info) = model.state.sources.get(source.token()) else {
        return Vec::new();
    };
    let row = |kind: HdmiSettingKind, current: &str, choices: Vec<String>| HdmiSettingRow {
        kind,
        source: *source,
        source_name: model.source_name(source.token()),
        current: current.to_owned(),
        choices,
        editable: HDMI_SETTING_SOURCES.contains(source),
    };
    let hdcp = info.hdcp.as_ref().map(|setting| {
        let choices = HDCP_CHOICES.map(|choice| choice.token().to_owned());
        row(HdmiSettingKind::Hdcp, setting.token(), choices.to_vec())
    });
    let format = info.signal_format.as_ref().map(|format| {
        let choices = FORMAT_CHOICES.map(|choice| choice.token().to_owned());
        row(
            HdmiSettingKind::SignalFormat,
            format.token(),
            choices.to_vec(),
        )
    });
    hdcp.into_iter().chain(format).collect()
}

/// When shown values are asked for again: every `HDMI_PERIODIC` seconds after the later of the
/// last ask and the last result, and only for a frame that drew them. Used for the TV and HDMI
/// card and for each query of the setup menu values.
#[derive(Debug, Clone, Default)]
pub struct PeriodicRead {
    last_ask: Option<f64>,
    last_result: Option<f64>,
    /// A result arrived since the last tick or call; it takes that time, `apply` has no clock.
    result_unmarked: bool,
    drawn: bool,
    was_drawn: bool,
}

impl PeriodicRead {
    pub fn result_arrived(&mut self) {
        self.result_unmarked = true;
    }

    /// Called for a frame that drew the values; `allowed` is false while they cannot be read:
    /// offline, for the card when the model does not answer its reads, for the setup menu values
    /// while the main zone is not known to be on.
    pub fn wants(&mut self, now: f64, allowed: bool) -> bool {
        // Without permission the deadline stays in the past and would repaint without a pause.
        self.drawn = allowed;
        self.mark_result(now);
        let due = self.last().is_none_or(|last| now >= last + HDMI_PERIODIC);
        let asks = allowed && due;
        if asks {
            self.last_ask = Some(now);
        }
        asks
    }

    fn mark_result(&mut self, now: f64) {
        if std::mem::take(&mut self.result_unmarked) {
            self.last_result = Some(now);
        }
    }

    fn last(&self) -> Option<f64> {
        [self.last_ask, self.last_result]
            .into_iter()
            .flatten()
            .reduce(f64::max)
    }

    /// Without a drawn frame the deadline goes: a minimised window or another tab would
    /// otherwise repaint for it forever.
    pub fn tick(&mut self, now: f64) {
        self.mark_result(now);
        self.was_drawn = std::mem::take(&mut self.drawn);
    }

    pub fn next_deadline(&self) -> Option<f64> {
        self.last()
            .filter(|_| self.was_drawn)
            .map(|last| last + HDMI_PERIODIC)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use denon_core::{
        Capabilities, Colorimetry, ColourSpace, ConnectionState, Event, FrameRate, HdcpSetting,
        HdmiOffered, HdmiOutput, HdmiRead, HdmiSignal, HdmiState, HdmiTelevision, InOut,
        KnownSource, PixelDepth, ReceiverState, Resolution, SignalFormat, Snapshot, Source,
        SourceInfo,
    };

    use super::*;
    use crate::model::action::Action;
    use crate::model::dashboard::DashboardTab;
    use crate::model::device::DeviceModel;
    use crate::model::layout::{
        ItemId, Section, SectionId, dashboard_layout, layout_with_unavailable,
    };
    use crate::text::{Language, hdmi_change_question};

    fn resolution(family: &str, rates: &[(u16, &str)]) -> Resolution {
        Resolution {
            family: family.to_owned(),
            rates: rates
                .iter()
                .map(|(hertz, suffix)| FrameRate {
                    hertz: *hertz,
                    suffix: (*suffix).to_owned(),
                })
                .collect(),
        }
    }

    /// The TV the X3800H reported on output 1 (2026-12-12), in the receiver's order.
    fn measured_television() -> HdmiTelevision {
        let all = [24, 25, 30, 50, 60, 100, 120].map(|hertz| (hertz, ""));
        HdmiTelevision {
            connected: Some(true),
            hdr: ["HDR10", "Dolby Vision", "HLG"].map(str::to_owned).to_vec(),
            resolutions: vec![
                resolution("480p", &[]),
                resolution("576i/p", &[]),
                resolution("1080i", &[(50, ""), (60, "")]),
                resolution("720p", &[(50, ""), (60, "")]),
                resolution("1080p", &all),
                resolution(
                    "4K",
                    &[
                        (24, ""),
                        (25, ""),
                        (30, ""),
                        (50, ""),
                        (60, ""),
                        (100, "AB"),
                        (120, "AB"),
                    ],
                ),
            ],
            unread: Vec::new(),
            features: ["eARC", "ALLM", "VRR"].map(str::to_owned).to_vec(),
            max_frl: Some("40Gbps".to_owned()),
        }
    }

    fn not_connected() -> HdmiTelevision {
        HdmiTelevision {
            connected: Some(false),
            ..HdmiTelevision::default()
        }
    }

    fn capabilities() -> Capabilities {
        Capabilities {
            model: "AVR-X3800H".to_owned(),
            mac: None,
            zones: 2,
            has_dirac: true,
            has_audyssey: false,
            maximum_volume: None,
            supported_commands: Default::default(),
            sources: Vec::new(),
            quick_select_slots: None,
        }
    }

    fn snapshot(state: ReceiverState, hdmi_read: HdmiRead) -> Snapshot {
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(capabilities()),
            speaker_map_expected: false,
            hdmi_read,
            dirac_slot_awaited: false,
        }
    }

    fn offered() -> HdmiRead {
        HdmiRead {
            offered: HdmiOffered::Offered,
            failed: false,
            read_at: Some(SystemTime::UNIX_EPOCH),
        }
    }

    fn source_info(
        name: &str,
        hdcp: Option<HdcpSetting>,
        format: Option<SignalFormat>,
    ) -> SourceInfo {
        SourceInfo {
            name: Some(name.to_owned()),
            hdcp,
            signal_format: format,
            ..SourceInfo::default()
        }
    }

    /// The main zone plays `playing`; Blu-ray and TV Audio have both values read.
    fn playing(playing: &str) -> ReceiverState {
        let mut state = ReceiverState::default();
        state.main.source = Some(Source::from_token(playing));
        state.sources.insert(
            "BD".to_owned(),
            source_info(
                "Blu-ray",
                Some(HdcpSetting::Auto),
                Some(SignalFormat::Enhanced),
            ),
        );
        state.sources.insert(
            "TV".to_owned(),
            source_info(
                "TV Audio",
                Some(HdcpSetting::Auto),
                Some(SignalFormat::Enhanced),
            ),
        );
        state
            .sources
            .insert("TUNER".to_owned(), source_info("Tuner", None, None));
        state
    }

    fn model(state: ReceiverState, hdmi_read: HdmiRead) -> DeviceModel {
        DeviceModel::from_snapshot("Living room", snapshot(state, hdmi_read))
    }

    fn hdmi_section(model: &DeviceModel) -> Option<Section> {
        let tabs = dashboard_layout(model);
        let signal = tabs.iter().find(|tab| tab.tab == DashboardTab::Signal)?;
        signal.columns[0]
            .iter()
            .find(|section| section.id == SectionId::Hdmi)
            .cloned()
    }

    #[test]
    fn the_raster_has_a_column_per_rate() {
        let (columns, rows) = raster(&measured_television());
        assert_eq!(columns, [24, 25, 30, 50, 60, 100, 120]);
        let families: Vec<&str> = rows.iter().map(|row| row.family.as_str()).collect();
        assert_eq!(families, ["4K", "1080p", "1080i", "720p", "576i/p", "480p"]);
        let row = |family: &str| rows.iter().find(|row| row.family == family).unwrap();
        let four_k = row("4K");
        assert_eq!(four_k.marks[0], Some(String::new()));
        assert_eq!(four_k.marks[5], Some("AB".to_owned()));
        assert_eq!(four_k.marks[6], Some("AB".to_owned()));
        let marked = |family: &str| -> Vec<usize> {
            row(family)
                .marks
                .iter()
                .enumerate()
                .filter(|(_, mark)| mark.is_some())
                .map(|(index, _)| index)
                .collect()
        };
        assert_eq!(marked("480p"), [4]);
        assert_eq!(marked("576i/p"), [3]);
        assert_eq!(marked("1080i"), [3, 4]);
        assert_eq!(
            row("1080p").spoken,
            "1080p: 24, 25, 30, 50, 60, 100, 120 Hz"
        );
        assert_eq!(
            row("4K").spoken,
            "4K: 24, 25, 30, 50, 60, 100 AB, 120 AB Hz"
        );
        assert_eq!(row("480p").spoken, "480p: 60 Hz");
    }

    #[test]
    fn only_connected_outputs_are_shown() {
        let mut state = HdmiState::default();
        assert_eq!(television_block(&state), TelevisionBlock::Unread);
        state
            .televisions
            .insert(HdmiOutput::One, measured_television());
        state.televisions.insert(HdmiOutput::Two, not_connected());
        let TelevisionBlock::Shown(shown) = television_block(&state) else {
            panic!("no TV shown");
        };
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, HdmiOutput::One);
        state.televisions.insert(HdmiOutput::One, not_connected());
        assert_eq!(television_block(&state), TelevisionBlock::NoneConnected);
        state
            .televisions
            .insert(HdmiOutput::Two, measured_television());
        let TelevisionBlock::Shown(shown) = television_block(&state) else {
            panic!("no TV shown");
        };
        assert_eq!(shown[0].0, HdmiOutput::Two);
    }

    /// The X3600H sent `SSINFSIGCOS 99` with an HDR10 film, which its own page names BT.2020
    /// (2026-12-22).
    #[test]
    fn colour_space_code_nine_reads_as_bt2020() {
        let signal = HdmiSignal {
            colour_space: InOut {
                input: ColourSpace::from_code(9),
                output: ColourSpace::from_code(9),
            },
            ..HdmiSignal::default()
        };
        let name = Some("BT.2020".to_owned());
        assert_eq!(
            signal_value_text(Language::German, HdmiSignalRow::ColourSpace, &signal),
            (name.clone(), name)
        );
    }

    #[test]
    fn signal_codes_read_as_words() {
        let signal = HdmiSignal {
            colour_space: InOut {
                input: Some(ColourSpace::Other(7)),
                output: Some(ColourSpace::Rgb),
            },
            depth: InOut {
                input: None,
                output: Some(PixelDepth::Bits12),
            },
            colorimetry: InOut {
                input: Some(Colorimetry::Bt2020),
                output: Some(Colorimetry::Bt2020),
            },
            ..HdmiSignal::default()
        };
        let text = |language, row| signal_value_text(language, row, &signal);
        assert_eq!(
            text(Language::English, HdmiSignalRow::ColourSpace),
            (Some("code 7".to_owned()), Some("RGB".to_owned()))
        );
        assert_eq!(
            text(Language::German, HdmiSignalRow::ColourSpace).0,
            Some("Code 7".to_owned())
        );
        assert_eq!(
            text(Language::German, HdmiSignalRow::PixelDepth),
            (None, Some("12 Bit".to_owned()))
        );
        assert_eq!(
            text(Language::English, HdmiSignalRow::PixelDepth).1,
            Some("12 bits".to_owned())
        );
        assert_eq!(
            text(Language::English, HdmiSignalRow::Colorimetry).1,
            Some("BT.2020".to_owned())
        );
        assert!(signal_rows(&signal).contains(&HdmiSignalRow::Colorimetry));
        let without = HdmiSignal::default();
        assert_eq!(
            signal_rows(&without),
            [
                HdmiSignalRow::Hdr,
                HdmiSignalRow::ColourSpace,
                HdmiSignalRow::PixelDepth,
                HdmiSignalRow::FrlRate,
            ]
        );
        let spaces = HdmiSignal {
            colour_space: InOut {
                input: Some(ColourSpace::YCbCr444),
                output: Some(ColourSpace::YCbCr420),
            },
            ..HdmiSignal::default()
        };
        assert_eq!(
            signal_value_text(Language::English, HdmiSignalRow::ColourSpace, &spaces),
            (
                Some("YCbCr 4:4:4".to_owned()),
                Some("YCbCr 4:2:0".to_owned())
            )
        );
    }

    #[test]
    fn setting_values_read_as_words() {
        assert_eq!(
            value_text(Language::German, HdmiSettingKind::SignalFormat, "ENH"),
            "Erweitert"
        );
        assert_eq!(
            value_text(Language::English, HdmiSettingKind::Hdcp, "1P4"),
            "1.4"
        );
        assert_eq!(
            value_text(Language::English, HdmiSettingKind::Hdcp, "2P3"),
            "2P3"
        );
        assert_eq!(
            value_text(Language::English, HdmiSettingKind::Hdcp, "AUT"),
            "Auto"
        );
    }

    #[test]
    fn setting_rows_follow_the_playing_source() {
        let rows = setting_rows(&model(playing("BD"), offered()));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, HdmiSettingKind::Hdcp);
        assert_eq!(rows[0].source, KnownSource::BluRay);
        assert_eq!(rows[0].source_name, "Blu-ray");
        assert_eq!(rows[0].current, "AUT");
        assert_eq!(rows[0].choices, ["AUT", "1P4"]);
        assert!(rows[0].editable);
        assert_eq!(rows[1].kind, HdmiSettingKind::SignalFormat);
        assert_eq!(rows[1].choices, ["STD", "ENH"]);

        assert!(setting_rows(&model(playing("TUNER"), offered())).is_empty());
        let television = setting_rows(&model(playing("TV"), offered()));
        assert_eq!(television.len(), 2);
        assert!(television.iter().all(|row| !row.editable));

        let mut zone2 = playing("TUNER");
        zone2.zone2.source = Some(Source::from_token("BD"));
        assert!(setting_rows(&model(zone2, offered())).is_empty());

        let mut half = playing("BD");
        half.sources.get_mut("BD").unwrap().signal_format = None;
        let rows = setting_rows(&model(half, offered()));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, HdmiSettingKind::Hdcp);
    }

    #[test]
    fn a_pick_is_an_action_only_for_another_choice() {
        let rows = setting_rows(&model(playing("BD"), offered()));
        assert_eq!(
            rows[0].pick("1P4"),
            Some(Action::SetHdcp {
                source: KnownSource::BluRay,
                setting: HdcpSetting::Hdcp14,
            })
        );
        assert_eq!(
            rows[1].pick("STD"),
            Some(Action::SetSignalFormat {
                source: KnownSource::BluRay,
                format: SignalFormat::Standard,
            })
        );
        assert_eq!(rows[0].pick("AUT"), None);
        assert_eq!(rows[0].pick("2P3"), None);
        let television = setting_rows(&model(playing("TV"), offered()));
        for row in &television {
            for choice in ["AUT", "1P4", "STD", "ENH"] {
                assert_eq!(row.pick(choice), None);
            }
        }
    }

    #[test]
    fn the_question_names_source_and_value() {
        assert!(
            hdmi_change_question(Language::English, HdmiSettingKind::Hdcp, "Blu-ray", "1.4")
                .starts_with("Change HDCP of Blu-ray to 1.4?")
        );
        assert!(
            hdmi_change_question(Language::German, HdmiSettingKind::Hdcp, "Blu-ray", "1.4")
                .starts_with("HDCP von Blu-ray auf 1.4 ändern?")
        );
        let format = hdmi_change_question(
            Language::English,
            HdmiSettingKind::SignalFormat,
            "Blu-ray",
            "Standard",
        );
        assert!(format.starts_with("Change the 4K/8K format of Blu-ray to Standard?"));
    }

    #[test]
    fn a_failed_read_marks_the_values_stale() {
        let read_at = SystemTime::UNIX_EPOCH + Duration::from_secs(60);
        let failed = HdmiRead {
            offered: HdmiOffered::Offered,
            failed: true,
            read_at: Some(read_at),
        };
        let mut model = model(playing("BD"), failed);
        assert_eq!(model.hdmi_stale_since(), Some(read_at));
        let answered = snapshot(playing("BD"), offered());
        model.apply(&Event::HdmiRead, || answered);
        assert_eq!(model.hdmi_stale_since(), None);
    }

    #[test]
    fn not_offered_hides_the_blocks() {
        let not_offered = HdmiRead {
            offered: HdmiOffered::NotOffered,
            failed: false,
            read_at: None,
        };
        let model = model(playing("BD"), not_offered);
        assert!(!model.shows_hdmi_blocks());
        assert_eq!(model.hdmi_stale_since(), None);
        let section = hdmi_section(&model).unwrap();
        assert_eq!(
            section.items,
            [
                ItemId::HdmiSetting(HdmiSettingKind::Hdcp),
                ItemId::HdmiSetting(HdmiSettingKind::SignalFormat),
            ]
        );
    }

    #[test]
    fn the_hdmi_card_follows_the_signal_card() {
        let mut state = playing("BD");
        state
            .hdmi
            .televisions
            .insert(HdmiOutput::One, measured_television());
        let model = model(state, offered());
        let tabs = dashboard_layout(&model);
        let signal = tabs
            .iter()
            .find(|tab| tab.tab == DashboardTab::Signal)
            .unwrap();
        let ids: Vec<SectionId> = signal.columns[0].iter().map(|section| section.id).collect();
        assert_eq!(ids, [SectionId::Signal, SectionId::Hdmi]);
        let section = hdmi_section(&model).unwrap();
        assert_eq!(section.items[0], ItemId::HdmiTelevision);
        assert!(
            section
                .items
                .contains(&ItemId::HdmiSignal(HdmiSignalRow::Hdr))
        );
        assert!(
            !section
                .items
                .contains(&ItemId::HdmiSignal(HdmiSignalRow::Colorimetry))
        );
        assert!(
            section
                .items
                .contains(&ItemId::HdmiSetting(HdmiSettingKind::SignalFormat))
        );
    }

    /// Shown greyed out, a row that does not apply stood after the settings at the card's end.
    #[test]
    fn a_greyed_out_signal_row_keeps_its_place() {
        let model = model(playing("BD"), offered());
        let tabs = layout_with_unavailable(&model);
        let signal = tabs
            .iter()
            .find(|tab| tab.tab == DashboardTab::Signal)
            .unwrap();
        let section = signal.columns[0]
            .iter()
            .find(|section| section.id == SectionId::Hdmi)
            .unwrap();
        let position = |item: ItemId| section.items.iter().position(|it| *it == item).unwrap();
        let colorimetry = position(ItemId::HdmiSignal(HdmiSignalRow::Colorimetry));
        assert!(colorimetry < position(ItemId::HdmiSignal(HdmiSignalRow::FrlRate)));
        assert!(colorimetry < position(ItemId::HdmiSetting(HdmiSettingKind::Hdcp)));
    }

    #[test]
    fn hdmi_sets_need_confirmation() {
        let hdcp = Action::SetHdcp {
            source: KnownSource::BluRay,
            setting: HdcpSetting::Hdcp14,
        };
        let format = Action::SetSignalFormat {
            source: KnownSource::BluRay,
            format: SignalFormat::Standard,
        };
        assert!(hdcp.needs_confirmation());
        assert!(format.needs_confirmation());
        assert!(!Action::RefreshHdmi.needs_confirmation());
    }

    #[test]
    fn the_periodic_read_waits_thirty_seconds() {
        let mut model = model(playing("BD"), offered());
        assert!(model.wants_hdmi_refresh(0.0));
        assert!(!model.wants_hdmi_refresh(0.0));
        assert!(!model.wants_hdmi_refresh(29.9));
        assert!(model.wants_hdmi_refresh(HDMI_PERIODIC));

        let mut answered = self::model(playing("BD"), offered());
        assert!(answered.wants_hdmi_refresh(0.0));
        let snapshot = snapshot(playing("BD"), offered());
        answered.apply(&Event::HdmiRead, || snapshot);
        assert!(!answered.wants_hdmi_refresh(10.0));
        assert!(!answered.wants_hdmi_refresh(39.9));
        assert!(answered.wants_hdmi_refresh(40.0));

        let mut offline = DeviceModel::from_snapshot(
            "Living room",
            Snapshot {
                connection: ConnectionState::Disconnected,
                ..self::snapshot(playing("BD"), offered())
            },
        );
        assert!(!offline.wants_hdmi_refresh(0.0));
        let not_offered = HdmiRead {
            offered: HdmiOffered::NotOffered,
            failed: false,
            read_at: None,
        };
        let mut silent = self::model(playing("BD"), not_offered);
        assert!(!silent.wants_hdmi_refresh(0.0));
    }

    /// The core reads the card's values right after connecting; asking before that round ended
    /// queued a second one at once.
    #[test]
    fn the_first_read_of_a_connection_waits_for_the_round_of_the_core() {
        let mut model = model(playing("BD"), HdmiRead::default());
        assert!(!model.wants_hdmi_refresh(0.0), "the core's round runs");
        let answered = snapshot(playing("BD"), offered());
        model.apply(&Event::HdmiRead, || answered);
        assert!(!model.wants_hdmi_refresh(1.0), "just read");
        assert!(model.wants_hdmi_refresh(1.0 + HDMI_PERIODIC));

        let reconnected = snapshot(playing("BD"), HdmiRead::default());
        model.apply(&Event::StateReset, || reconnected);
        assert!(
            !model.wants_hdmi_refresh(100.0),
            "the new connection's round runs"
        );
    }

    #[test]
    fn the_periodic_read_sets_a_deadline_only_while_drawn() {
        let mut model = model(playing("BD"), offered());
        assert!(model.wants_hdmi_refresh(0.0));
        model.tick(1.0, false);
        assert_eq!(model.next_deadline(), Some(HDMI_PERIODIC));
        model.tick(2.0, false);
        assert_eq!(model.next_deadline(), None);
    }

    #[test]
    fn a_drawn_card_of_a_lost_connection_sets_no_deadline() {
        let mut model = model(playing("BD"), offered());
        assert!(model.wants_hdmi_refresh(0.0));
        let lost = Event::Connection(ConnectionState::Disconnected);
        model.apply(&lost, || unreachable!("the connection is in the event"));
        assert!(!model.wants_hdmi_refresh(100.0));
        model.tick(101.0, false);
        assert_eq!(model.next_deadline(), None);
    }

    /// A family the receiver could report but no TV has must sort, not overflow the line count.
    #[test]
    fn a_family_beyond_any_line_count_still_sorts() {
        let television = HdmiTelevision {
            resolutions: vec![resolution("480p", &[]), resolution("8000000K", &[(60, "")])],
            ..HdmiTelevision::default()
        };
        let (_, rows) = raster(&television);
        assert_eq!(rows[0].family, "8000000K");
    }

    /// The receiver calls it so once a limit of the source was changed by itself (2026-12-25).
    #[test]
    fn a_custom_signal_format_is_named_and_not_offered() {
        let kind = HdmiSettingKind::SignalFormat;
        for (language, name) in [
            (Language::German, "eigene Einstellung"),
            (Language::English, "custom"),
        ] {
            assert_eq!(value_text(language, kind, "CTM"), name);
        }
        let mut state = playing("BD");
        let info = state.sources.get_mut("BD").expect("Blu-ray is read");
        info.signal_format = Some(SignalFormat::parse("CTM"));
        let model = DeviceModel::from_snapshot("Test", snapshot(state, offered()));
        let rows = setting_rows(&model);
        let row = rows.iter().find(|row| row.kind == kind).expect("a row");
        assert_eq!(row.current, "CTM");
        assert_eq!(row.choices, ["STD", "ENH"]);
        assert_eq!(row.pick("CTM"), None);
        assert!(row.pick("ENH").is_some());
    }
}

//! Rows, steps and distance values for the speaker setup dialog; the UI only translates, formats
//! and draws them.

use denon_core::{
    Channel, ChannelLevel, CrossoverGroup, DistanceUnit, EqualizerTarget, KnownChannel,
    QueryTarget, ReceiverState, SetupValue, SetupValueKind, SpeakerLayout, SpeakerSetup,
    SpeakerSetupKind, SpeakerSetupRead, equalizer_decibels,
};

use super::setup_values::{
    is_answered, label as setup_value_label, no_effect_reason, reported, token_text,
};
use crate::text::{Language, Text, band_decibels as band_text, measure, tr};

/// A label or value of the speaker configuration: a known token translated, or the receiver's
/// own text. Unknown values stay raw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupWord {
    Known(Text),
    Raw(String),
}

impl SetupWord {
    pub fn text(&self, language: Language) -> String {
        match self {
            Self::Known(text) => tr(language, *text).to_owned(),
            Self::Raw(raw) => raw.clone(),
        }
    }
}

/// One row of the configuration list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigurationRow {
    pub label: SetupWord,
    pub value: SetupWord,
}

const SUBWOOFER_MODE: &str = "SWM";
const SUBWOOFER_LAYOUT: &str = "SWL";
const STANDARD_MODE: &str = "STD";
const PRESENT: &str = "YES";
/// Group tokens of the setup value lists that no crossover has.
const SURROUND_OUTPUT: &str = "SUR";
const FRONT_HEIGHTS: &str = "FRL";
const MIDDLE_HEIGHTS: &str = "MIL";
const REAR_HEIGHTS: &str = "REL";
const TOP_AND_CENTER_HEIGHT: &str = "TSC";

const BAND_SEPARATOR: char = ':';
/// An equaliser band at 0 dB.
const FLAT_BAND: f32 = 500.0;
const TENTHS_PER_DECIBEL: f32 = 10.0;

/// The configuration names of the receiver's layout menu, in its order; other names follow
/// alphabetically.
fn menu() -> [(&'static str, Text); 7] {
    [
        (CrossoverGroup::Front.token(), Text::SpeakerFront),
        (CrossoverGroup::Center.token(), Text::SpeakerCenter),
        (CrossoverGroup::Surround.token(), Text::SpeakerSurround),
        (surround_back(), Text::SpeakerSurroundBack),
        ("SWF", Text::Subwoofer),
        (SUBWOOFER_MODE, Text::SubwooferMode),
        (SUBWOOFER_LAYOUT, Text::SubwooferLayout),
    ]
}

/// The speaker groups the layout menu does not name.
fn further_groups() -> [(&'static str, Text); 16] {
    use CrossoverGroup as Group;
    [
        (Group::FrontHeight.token(), Text::SpeakerFrontHeight),
        (Group::TopFront.token(), Text::SpeakerTopFront),
        (Group::TopMiddle.token(), Text::SpeakerTopMiddle),
        (Group::FrontDolby.token(), Text::SpeakerFrontDolby),
        (Group::SurroundDolby.token(), Text::SpeakerSurroundDolby),
        (Group::TopRear.token(), Text::SpeakerTopRear),
        (Group::RearHeight.token(), Text::SpeakerRearHeight),
        (Group::BackDolby.token(), Text::SpeakerBackDolby),
        (Group::SurroundHeight.token(), Text::SpeakerSurroundHeight),
        (Group::TopSurround.token(), Text::SpeakerTopSurround),
        (Group::CenterHeight.token(), Text::SpeakerCenterHeight),
        (SURROUND_OUTPUT, Text::SpeakerSurround),
        (FRONT_HEIGHTS, Text::SpeakerHeightsFront),
        (MIDDLE_HEIGHTS, Text::SpeakerHeightsMiddle),
        (REAR_HEIGHTS, Text::SpeakerHeightsRear),
        (TOP_AND_CENTER_HEIGHT, Text::SpeakerTopAndCenterHeight),
    ]
}

fn surround_back() -> &'static str {
    CrossoverGroup::SurroundBack.token()
}

/// `NON` for `SWF` is read as "no subwoofer" from recordings; the other tokens and values were
/// confirmed on the receiver's menu and on reads with the subwoofer mode on "Directional" and
/// the layout on "Front/back".
fn setup_name(token: &str) -> SetupWord {
    let known = menu()
        .into_iter()
        .chain(further_groups())
        .find(|(name, _)| *name == token);
    match known {
        Some((_, text)) => SetupWord::Known(text),
        None => SetupWord::Raw(token.to_owned()),
    }
}

fn setup_value(token: &str) -> SetupWord {
    match token {
        "YES" => SetupWord::Known(Text::SpeakerYes),
        "NO" | "NON" => SetupWord::Known(Text::SpeakerNo),
        "2SP" => SetupWord::Known(Text::TwoSpeakers),
        "STD" => SetupWord::Known(Text::SpeakerStandard),
        "DRC" => SetupWord::Known(Text::SubwooferDirectional),
        "2LR" => SetupWord::Known(Text::LeftRight),
        "2FR" => SetupWord::Known(Text::FrontBack),
        other => SetupWord::Raw(other.to_owned()),
    }
}

/// The name of a crossover group: the configuration's name where it has one, else the token.
pub fn crossover_name(group: CrossoverGroup) -> SetupWord {
    setup_name(group.token())
}

/// The configuration rows. Surround back shows "No" while its presence line says absent and the
/// count once it says present; a count without a presence line is shown too, as the receiver
/// would only report a count it uses. The subwoofer layout is shown only in a mode other than
/// Standard, as the receiver's menu does.
pub fn configuration_rows(setup: &SpeakerSetup) -> Vec<ConfigurationRow> {
    let directional = setup
        .configuration
        .get(SUBWOOFER_MODE)
        .is_some_and(|mode| mode != STANDARD_MODE);
    let mut entries: Vec<(&str, &str)> = setup
        .configuration
        .iter()
        .filter(|(name, _)| name.as_str() != SUBWOOFER_LAYOUT || directional)
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let count = setup.surround_back_count.as_deref();
    if count.is_some() && !setup.configuration.contains_key(surround_back()) {
        entries.push((surround_back(), PRESENT));
    }
    let menu = menu();
    let menu_position = |name: &str| menu.iter().position(|(known, _)| *known == name);
    entries.sort_by_key(|(name, _)| (menu_position(name).unwrap_or(menu.len()), *name));
    entries
        .into_iter()
        .map(|(name, value)| {
            let shown = match count {
                Some(count) if name == surround_back() && value == PRESENT => count,
                _ => value,
            };
            ConfigurationRow {
                label: setup_name(name),
                value: setup_value(shown),
            }
        })
        .collect()
}

/// One step of the Web Control app in feet: 0.1 ft.
const FEET_STEP: f32 = 0.1;

/// A distance in the unit of the distances page; without the page, or in feet of an unknown
/// ratio, the raw value is shown.
pub fn distance_text(language: Language, raw: u16, unit: Option<DistanceUnit>) -> String {
    let Some(unit) = unit else {
        return raw.to_string();
    };
    let Some(value) = unit.value(raw) else {
        return raw.to_string();
    };
    measure(language, value, unit.decimals(), unit.symbol())
}

/// Whether `read` answered the list `kind`. A value of a list it left unanswered is the one
/// known before, which may be out of date: the dialog does not show it or step from it.
pub fn is_read(read: &SpeakerSetupRead, kind: SpeakerSetupKind) -> bool {
    read.answered.contains(&QueryTarget::SpeakerSetup(kind))
}

/// The setup values read with the speaker setup, as the dialog groups them.
const SPEAKER_SECTIONS: [(Text, &[SetupValueKind]); 6] = [
    (
        Text::SubwooferAndLfe,
        &[SetupValueKind::LfeLowPass, SetupValueKind::SubwooferOutput],
    ),
    (Text::LfeDistribution, &[SetupValueKind::LfeDistribution]),
    (Text::BassExtraction, &[SetupValueKind::BassExtraction]),
    (
        Text::SpeakerOutputs,
        &[
            SetupValueKind::AmplifierAssignment,
            SetupValueKind::SpeakerOutputs,
        ],
    ),
    (
        Text::DolbySpeakerDistance,
        &[SetupValueKind::DolbySpeakerDistance],
    ),
    (Text::EqualizerCurves, &[SetupValueKind::EqualizerCurves]),
];

pub(super) fn speaker_values() -> impl Iterator<Item = SetupValueKind> {
    SPEAKER_SECTIONS
        .into_iter()
        .flat_map(|(_, kinds)| kinds.iter().copied())
}

/// Whether `list` is asked for by the speaker setup read.
pub fn is_speaker_list(list: QueryTarget) -> bool {
    match list {
        QueryTarget::SpeakerSetup(_) => true,
        QueryTarget::SetupValues(query) => speaker_values().any(|kind| query.reads(kind)),
        _ => false,
    }
}

/// The bands of the graphic equaliser, as the receiver lists them.
pub const EQUALIZER_BANDS: [&str; 9] = [
    "63 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz",
];

/// One section of the dialog with settings that are shown only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerSection {
    pub title: Text,
    pub rows: Vec<SectionRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionRow {
    pub label: String,
    pub value: SectionValue,
    /// Why the receiver stores the value without applying it now.
    pub no_effect: Option<Text>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionValue {
    /// The last read did not answer it: the value known before may be out of date.
    NotRead,
    Text(String),
    /// Decibels per band of `EQUALIZER_BANDS`.
    Bands([String; EQUALIZER_BANDS.len()]),
}

/// The settings the receiver told with its speaker setup; a list has a row per speaker group
/// with a speaker in the layout, and a section without a row is left out.
pub fn speaker_sections(
    language: Language,
    state: &ReceiverState,
    read: &SpeakerSetupRead,
) -> Vec<SpeakerSection> {
    SPEAKER_SECTIONS
        .into_iter()
        .map(|(title, kinds)| SpeakerSection {
            title,
            rows: kinds
                .iter()
                .flat_map(|kind| section_rows(language, state, read, *kind))
                .collect(),
        })
        .filter(|section| !section.rows.is_empty())
        .collect()
}

/// The subwoofer output as the read answered it; one it left out may be out of date.
pub fn subwoofer_output<'state>(
    state: &'state ReceiverState,
    read: &SpeakerSetupRead,
) -> Option<&'state str> {
    let kind = SetupValueKind::SubwooferOutput;
    reported(state, kind)
        .filter(|_| is_answered(&read.answered, kind))
        .and_then(SetupValue::single)
}

fn section_rows(
    language: Language,
    state: &ReceiverState,
    read: &SpeakerSetupRead,
    kind: SetupValueKind,
) -> Vec<SectionRow> {
    let is_read = is_answered(&read.answered, kind);
    // The only reason for a speaker setting is the subwoofer output.
    let reason_is_read = is_answered(&read.answered, SetupValueKind::SubwooferOutput);
    let no_effect = no_effect_reason(state, kind).filter(|_| is_read && reason_is_read);
    let row = |label: String, token: &str| SectionRow {
        label,
        value: if is_read {
            section_value(language, kind, token)
        } else {
            SectionValue::NotRead
        },
        no_effect,
    };
    match reported(state, kind) {
        None => Vec::new(),
        Some(SetupValue::Single(token)) => {
            vec![row(tr(language, setup_value_label(kind)).to_owned(), token)]
        }
        Some(SetupValue::List(entries)) => entries
            .iter()
            .filter(|entry| is_group_present(&entry.name, read.layout.as_ref()))
            .map(|entry| {
                let mut row = row(setup_name(&entry.name).text(language), &entry.value);
                if is_read && let Some(own) = pair_curves(language, state, kind, &entry.name) {
                    row.value = own;
                }
                row
            })
            .collect(),
    }
}

/// The curves of a pair's own speakers where the receiver told them: its line for the pair may be
/// one speaker's, or from before a curve for all.
fn pair_curves(
    language: Language,
    state: &ReceiverState,
    kind: SetupValueKind,
    name: &str,
) -> Option<SectionValue> {
    let target = EqualizerTarget::told_as(kind, Some(name))?;
    let value = match state.speaker_curves(target)?.common() {
        Some(curve) => bands_value(language, curve.map(equalizer_decibels)),
        None => SectionValue::Text(tr(language, Text::EqualizerCurvesDiffer).to_owned()),
    };
    Some(value)
}

fn section_value(language: Language, kind: SetupValueKind, token: &str) -> SectionValue {
    let bands = (kind == SetupValueKind::EqualizerCurves)
        .then(|| band_decibels(token))
        .flatten();
    let Some(bands) = bands else {
        return SectionValue::Text(token_text(language, kind, token));
    };
    bands_value(language, bands)
}

fn bands_value(language: Language, bands: [f32; EQUALIZER_BANDS.len()]) -> SectionValue {
    if bands.iter().all(|decibels| *decibels == 0.0) {
        return SectionValue::Text(tr(language, Text::MultEqFlat).to_owned());
    }
    SectionValue::Bands(bands.map(|decibels| band_text(language, decibels)))
}

/// `515:500:…` in decibels; `None` unless there is a number for every band.
fn band_decibels(curve: &str) -> Option<[f32; EQUALIZER_BANDS.len()]> {
    let decibels: Option<Vec<f32>> = curve
        .split(BAND_SEPARATOR)
        .map(|band| {
            let tenths = f32::from(band.parse::<u16>().ok()?) - FLAT_BAND;
            Some(tenths / TENTHS_PER_DECIBEL)
        })
        .collect();
    decibels?.try_into().ok()
}

/// The crossover groups a speaker group token stands for; none for an unknown one. Which heights
/// the amplifier's wider groups hold is inferred from their names, so a speaker that may belong
/// to two of them counts for both.
fn crossover_groups(token: &str) -> Vec<CrossoverGroup> {
    use CrossoverGroup as Group;
    match token {
        SURROUND_OUTPUT => vec![Group::Surround],
        FRONT_HEIGHTS => vec![Group::FrontHeight, Group::TopFront, Group::FrontDolby],
        MIDDLE_HEIGHTS => vec![
            Group::TopMiddle,
            Group::SurroundDolby,
            Group::SurroundHeight,
        ],
        REAR_HEIGHTS => vec![
            Group::TopRear,
            Group::RearHeight,
            Group::BackDolby,
            Group::SurroundHeight,
        ],
        TOP_AND_CENTER_HEIGHT => vec![Group::TopSurround, Group::CenterHeight],
        _ => Group::ALL
            .into_iter()
            .filter(|group| group.token() == token)
            .collect(),
    }
}

/// The receiver lists speakers it does not have, too. A group this program does not know, or any
/// without a layout, counts as present.
fn is_group_present(token: &str, layout: Option<&SpeakerLayout>) -> bool {
    let Some(layout) = layout else {
        return true;
    };
    let groups = crossover_groups(token);
    let mut channels = groups.iter().flat_map(|group| group.channels());
    groups.is_empty() || channels.any(|channel| layout.channels.contains(channel))
}

/// One present speaker; `None` while the receiver has not reported the value or the read did
/// not answer its list (`level_read`, `distance_read`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeakerRow {
    pub channel: KnownChannel,
    pub level: Option<ChannelLevel>,
    pub distance_raw: Option<u16>,
    pub level_read: bool,
    pub distance_read: bool,
}

/// The present speakers (`SpeakerSetup::present_channels`) with their level and distance as far
/// as `read` answered them.
pub fn speaker_rows(setup: &SpeakerSetup, read: &SpeakerSetupRead) -> Vec<SpeakerRow> {
    let level_read = is_read(read, SpeakerSetupKind::Levels);
    let distance_read = is_read(read, SpeakerSetupKind::Distances);
    setup
        .present_channels(read.layout.as_ref())
        .into_iter()
        .map(|channel| SpeakerRow {
            channel,
            level: setup
                .levels
                .get(&Channel::Known(channel))
                .copied()
                .filter(|_| level_read),
            distance_raw: setup
                .distances
                .get(&Channel::Known(channel))
                .copied()
                .filter(|_| distance_read),
            level_read,
            distance_read,
        })
        .collect()
}

/// One step of the unit (0.01 m, 0.1 ft, 0.1 ms); `None` at the range end and in a unit that
/// is not settable (`DistanceUnit::is_settable`). Feet step from the shown tenth to the next
/// one; a step past the maximum lands on it, as in the Web Control app (59.1 ft would be
/// 1801 cm, the cap is 1800).
pub fn distance_step(raw: u16, layout: &SpeakerLayout, up: bool) -> Option<u16> {
    let unit = layout.unit;
    if !unit.is_settable() {
        return None;
    }
    let next = match unit {
        DistanceUnit::Feet(_) => {
            let step = if up { FEET_STEP } else { -FEET_STEP };
            unit.raw(unit.value(raw)? + step)?
        }
        DistanceUnit::Metres | DistanceUnit::Milliseconds => {
            if up {
                raw.checked_add(1)?
            } else {
                raw.checked_sub(1)?
            }
        }
    };
    let maximum = unit.maximum_raw(layout.maximum_milliseconds);
    // Above the maximum (a value set elsewhere), "up" has nowhere to go and must not shrink it.
    if up && raw >= maximum {
        return None;
    }
    if up {
        return Some(next.min(maximum));
    }
    Some(next)
}

/// The receiver takes the setup while a Dirac filter is active, but its calibration then no
/// longer matches; the setup stays settable and shows this warning.
pub fn dirac_warning(state: &ReceiverState) -> bool {
    matches!(state.audio.dirac_active_slot, Some(Some(_)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use denon_core::{CrossoverSetting, FeetRatio, SetupEntry, SetupQuery, SetupValue};

    use super::*;

    const TRUE_FEET: DistanceUnit = DistanceUnit::Feet(FeetRatio::TrueFoot);

    fn probe_layout(unit: DistanceUnit) -> SpeakerLayout {
        SpeakerLayout {
            unit,
            maximum_milliseconds: 50,
            channels: vec![
                KnownChannel::FrontLeft,
                KnownChannel::FrontRight,
                KnownChannel::Subwoofer,
                KnownChannel::Subwoofer2,
                KnownChannel::SurroundLeft,
                KnownChannel::SurroundRight,
            ],
        }
    }

    /// A read in which the receiver answered every list.
    fn answered_read(layout: Option<SpeakerLayout>) -> SpeakerSetupRead {
        SpeakerSetupRead {
            layout,
            answered: SpeakerSetupKind::ALL
                .map(QueryTarget::SpeakerSetup)
                .to_vec(),
        }
    }

    fn probe_setup() -> SpeakerSetup {
        let mut setup = SpeakerSetup::default();
        for channel in KnownChannel::ALL {
            setup.levels.insert(
                Channel::Known(*channel),
                ChannelLevel::from_decibels(0.0).unwrap(),
            );
            setup.distances.insert(Channel::Known(*channel), 300);
        }
        setup.levels.insert(
            Channel::Known(KnownChannel::FrontLeft),
            ChannelLevel::from_decibels(-0.5).unwrap(),
        );
        setup
            .distances
            .insert(Channel::Known(KnownChannel::SurroundLeft), 40);
        for group in CrossoverGroup::ALL {
            setup.crossovers.insert(group, CrossoverSetting::Hertz(80));
        }
        setup
    }

    fn configuration_of(lines: &[(&str, &str)], count: Option<&str>) -> SpeakerSetup {
        let mut setup = SpeakerSetup::default();
        for (name, value) in lines {
            setup
                .configuration
                .insert((*name).to_owned(), (*value).to_owned());
        }
        setup.surround_back_count = count.map(str::to_owned);
        setup
    }

    fn shown(language: Language, setup: &SpeakerSetup) -> Vec<String> {
        configuration_rows(setup)
            .iter()
            .map(|row| format!("{} {}", row.label.text(language), row.value.text(language)))
            .collect()
    }

    /// The recorded `SSSPC ?` answer of the X3800H (preset 1): the configuration list showed the
    /// tokens "CEN NO", "FRO YES", "SBK 2SP" instead of the receiver menu's words.
    #[test]
    fn configuration_rows_use_the_receiver_menu_words() {
        let setup = configuration_of(
            &[
                ("FRO", "YES"),
                ("CEN", "NO"),
                ("SUA", "YES"),
                ("SBK", "NO"),
                ("SWF", "2SP"),
                ("SWM", "STD"),
                ("SWL", "2LR"),
            ],
            Some("2SP"),
        );
        assert_eq!(
            shown(Language::German, &setup),
            [
                "Front Ja",
                "Center Nein",
                "Surround Ja",
                "Surround Back Nein",
                "Subwoofer 2 Lautsprecher",
                "Subwoofer-Modus Standard",
            ]
        );
        assert_eq!(
            shown(Language::English, &setup)[2..5],
            ["Surround Yes", "Surround back No", "Subwoofer 2 speakers"]
        );
    }

    /// The recorded read with the menu on "Directional" and "Front/back".
    #[test]
    fn directional_mode_shows_the_subwoofer_layout() {
        let setup = configuration_of(
            &[
                ("FRO", "YES"),
                ("CEN", "NO"),
                ("SUA", "YES"),
                ("SBK", "NO"),
                ("SWM", "DRC"),
                ("SWL", "2FR"),
                ("SWF", "2SP"),
            ],
            Some("2SP"),
        );
        assert_eq!(
            shown(Language::German, &setup),
            [
                "Front Ja",
                "Center Nein",
                "Surround Ja",
                "Surround Back Nein",
                "Subwoofer 2 Lautsprecher",
                "Subwoofer-Modus Gerichtet",
                "Subwoofer-Anordnung Vorne/Hinten",
            ]
        );
        let left_right = configuration_of(&[("SWM", "DRC"), ("SWL", "2LR")], None);
        assert_eq!(
            shown(Language::English, &left_right)[1],
            "Subwoofer layout Left/right"
        );
        let unseen = configuration_of(&[("SWM", "DRC"), ("SWL", "9XX")], None);
        assert_eq!(shown(Language::English, &unseen)[1], "Subwoofer layout 9XX");
    }

    #[test]
    fn present_surround_back_shows_its_count() {
        let setup = configuration_of(&[("SBK", "YES")], Some("2SP"));
        assert_eq!(
            shown(Language::German, &setup),
            ["Surround Back 2 Lautsprecher"]
        );
    }

    /// A receiver that sends `SSSPCSBK` once, with a count only, showed no Surround Back row.
    #[test]
    fn a_count_without_a_presence_line_shows_the_surround_back_row() {
        let setup = configuration_of(&[], Some("2SP"));
        assert_eq!(
            shown(Language::German, &setup),
            ["Surround Back 2 Lautsprecher"]
        );
        let absent = configuration_of(&[("SBK", "NO")], Some("2SP"));
        assert_eq!(shown(Language::German, &absent), ["Surround Back Nein"]);
    }

    #[test]
    fn subwoofer_none_reads_as_no_and_unknown_tokens_stay_raw() {
        let setup = configuration_of(&[("SWF", "NON"), ("XYZ", "ABC"), ("FRO", "1SP")], None);
        assert_eq!(
            shown(Language::German, &setup),
            ["Front 1SP", "Subwoofer Nein", "XYZ ABC"]
        );
    }

    #[test]
    fn crossover_groups_are_named_like_the_configuration() {
        let names: Vec<String> = [
            CrossoverGroup::Front,
            CrossoverGroup::Surround,
            CrossoverGroup::FrontHeight,
        ]
        .map(|group| crossover_name(group).text(Language::German))
        .to_vec();
        assert_eq!(names, ["Front", "Surround", "Front Height"]);
    }

    #[test]
    fn every_crossover_group_has_a_name() {
        for group in CrossoverGroup::ALL {
            let name = crossover_name(group);
            assert!(matches!(name, SetupWord::Known(_)), "{group:?}");
        }
    }

    fn single(token: &str) -> SetupValue {
        SetupValue::Single(token.to_owned())
    }

    fn list(entries: &[(&str, &str)]) -> SetupValue {
        let entry = |(name, value): &(&str, &str)| SetupEntry {
            name: (*name).to_owned(),
            value: (*value).to_owned(),
        };
        SetupValue::List(entries.iter().map(entry).collect())
    }

    fn told(values: &[(SetupValueKind, SetupValue)]) -> ReceiverState {
        ReceiverState {
            setup_values: values.iter().cloned().collect(),
            ..ReceiverState::default()
        }
    }

    /// `answered_read` that also answered `queries`.
    fn read_with(layout: Option<SpeakerLayout>, queries: &[SetupQuery]) -> SpeakerSetupRead {
        let mut read = answered_read(layout);
        read.answered
            .extend(queries.iter().copied().map(QueryTarget::SetupValues));
        read
    }

    fn lines(state: &ReceiverState, read: &SpeakerSetupRead) -> Vec<String> {
        let language = Language::English;
        speaker_sections(language, state, read)
            .iter()
            .flat_map(|section| {
                let rows = section.rows.iter().map(|row| match &row.value {
                    SectionValue::NotRead => format!("{} not read", row.label),
                    SectionValue::Text(text) => format!("{} {text}", row.label),
                    SectionValue::Bands(bands) => format!("{} {}", row.label, bands.join(" ")),
                });
                std::iter::once(format!("# {}", tr(language, section.title)))
                    .chain(rows)
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn the_sections_show_the_groups_with_a_speaker() {
        use SetupValueKind as Kind;
        // Front, surround and two subwoofers.
        let layout = probe_layout(DistanceUnit::Metres);
        let state = told(&[
            (Kind::LfeLowPass, single("120")),
            (Kind::SubwooferOutput, single("L+M")),
            (
                Kind::LfeDistribution,
                list(&[("FRO", "OFF"), ("CEN", "OFF"), ("SUR", "ON")]),
            ),
            (
                Kind::BassExtraction,
                list(&[("SUA", "080"), ("FRH", "080")]),
            ),
            (Kind::AmplifierAssignment, single("PRE")),
            (
                Kind::SpeakerOutputs,
                list(&[("FRO", "PRE"), ("FRL", "PRE"), ("NEW", "S+P")]),
            ),
            (Kind::DolbySpeakerDistance, list(&[("FRD", "0180")])),
        ]);
        let read = read_with(Some(layout), &SetupQuery::ALL);
        assert_eq!(
            lines(&state, &read),
            [
                "# Subwoofer and LFE",
                "LFE low-pass 120 Hz",
                "Subwoofer output LFE + Main",
                "# LFE distribution",
                "Front Off",
                "Surround On",
                "# Bass extraction (low-pass)",
                "Surround 80 Hz",
                "# Speaker outputs",
                "Amp assignment Preamplifier",
                "Front Pre-out only",
                "NEW Speaker + pre-out",
            ]
        );
        assert_eq!(
            lines(&told(&[]), &read),
            Vec::<String>::new(),
            "a model that tells none"
        );
    }

    /// A subwoofer output the read did not answer may have changed since: it marks nothing.
    #[test]
    fn bass_extraction_is_marked_while_the_subwoofer_output_is_lfe() {
        let state = told(&[
            (SetupValueKind::SubwooferOutput, single("LFE")),
            (SetupValueKind::BassExtraction, list(&[("FRO", "080")])),
        ]);
        let reason = Some(Text::NoEffectSubwooferOutputLfe);
        for (answered, expected) in [
            (&SetupQuery::ALL[..], reason),
            (&[SetupQuery::BassExtraction], None),
        ] {
            let read = read_with(None, answered);
            let sections = speaker_sections(Language::English, &state, &read);
            let marks: Vec<Option<Text>> = sections
                .iter()
                .flat_map(|section| section.rows.iter().map(|row| row.no_effect))
                .collect();
            assert_eq!(marks, [None, expected], "{answered:?}");
        }
    }

    #[test]
    fn the_height_groups_follow_their_speakers() {
        let state = told(&[(
            SetupValueKind::SpeakerOutputs,
            list(&[
                ("FRL", "PRE"),
                ("MIL", "PRE"),
                ("REL", "PRE"),
                ("TSC", "PRE"),
            ]),
        )]);
        for (channel, shown) in [
            (KnownChannel::TopFrontLeft, "Front heights Pre-out only"),
            (KnownChannel::TopMiddleLeft, "Middle heights Pre-out only"),
            (KnownChannel::RearHeightLeft, "Rear heights Pre-out only"),
            (
                KnownChannel::CenterHeight,
                "Top surround / center height Pre-out only",
            ),
        ] {
            let mut layout = probe_layout(DistanceUnit::Metres);
            layout.channels.push(channel);
            let read = read_with(Some(layout), &SetupQuery::ALL);
            assert_eq!(lines(&state, &read)[1..], [shown], "{channel:?}");
        }
        // Without the distances page nobody knows which speakers there are.
        let read = read_with(None, &SetupQuery::ALL);
        assert_eq!(lines(&state, &read).len(), 5);
    }

    #[test]
    fn an_equaliser_curve_is_flat_or_nine_values() {
        let flat = ["500"; 9].join(":");
        let bent = "515:500:500:500:500:500:500:500:464";
        let state = told(&[(
            SetupValueKind::EqualizerCurves,
            list(&[("FRO", &flat), ("SUR", bent), ("SUA", "500:500")]),
        )]);
        let layout = probe_layout(DistanceUnit::Metres);
        let read = read_with(Some(layout), &[SetupQuery::EqualizerCurves]);
        assert_eq!(
            lines(&state, &read)[1..],
            [
                "Front Flat",
                "Surround +1.5 0.0 0.0 0.0 0.0 0.0 0.0 0.0 -3.6",
                "Surround 500:500",
            ]
        );
    }

    /// Either generation's spelling of a query counts as its answer; a setting the last read did
    /// not answer is marked instead of showing the value known before.
    #[test]
    fn a_setting_the_read_did_not_answer_is_not_read() {
        let state = told(&[
            (SetupValueKind::LfeLowPass, single("120")),
            (SetupValueKind::SubwooferOutput, single("LFE")),
            (SetupValueKind::LfeDistribution, list(&[("FRO", "OFF")])),
        ]);
        let read = read_with(None, &[SetupQuery::SubwooferOutputX3600h]);
        assert_eq!(
            lines(&state, &read),
            [
                "# Subwoofer and LFE",
                "LFE low-pass not read",
                "Subwoofer output LFE",
                "# LFE distribution",
                "Front not read",
            ]
        );
    }

    #[test]
    fn rows_follow_the_layout() {
        let rows = speaker_rows(
            &probe_setup(),
            &answered_read(Some(probe_layout(DistanceUnit::Milliseconds))),
        );
        let channels: Vec<KnownChannel> = rows.iter().map(|row| row.channel).collect();
        assert_eq!(channels, probe_layout(DistanceUnit::Milliseconds).channels);
        assert_eq!(
            rows[0].level,
            Some(ChannelLevel::from_decibels(-0.5).unwrap())
        );
        assert_eq!(rows[4].distance_raw, Some(40));
    }

    #[test]
    fn rows_without_layout_list_reported_channels() {
        let mut setup = SpeakerSetup::default();
        setup.levels.insert(
            Channel::Known(KnownChannel::SurroundRight),
            ChannelLevel::from_decibels(1.0).unwrap(),
        );
        setup.levels.insert(
            Channel::Known(KnownChannel::FrontLeft),
            ChannelLevel::from_decibels(0.0).unwrap(),
        );
        let rows = speaker_rows(&setup, &answered_read(None));
        let channels: Vec<KnownChannel> = rows.iter().map(|row| row.channel).collect();
        assert_eq!(
            channels,
            [KnownChannel::FrontLeft, KnownChannel::SurroundRight]
        );
        assert_eq!(rows[0].distance_raw, None);
    }

    /// A read that left the distances unanswered showed the distances known before as read.
    #[test]
    fn a_list_the_read_left_unanswered_gives_no_values() {
        let mut read = answered_read(Some(probe_layout(DistanceUnit::Milliseconds)));
        read.answered
            .retain(|list| *list != QueryTarget::SpeakerSetup(SpeakerSetupKind::Distances));
        let rows = speaker_rows(&probe_setup(), &read);
        assert!(rows.iter().all(|row| !row.distance_read));
        assert!(rows.iter().all(|row| row.distance_raw.is_none()));
        assert!(rows.iter().all(|row| row.level_read && row.level.is_some()));
        assert!(!is_read(&read, SpeakerSetupKind::Distances));
        assert!(is_read(&read, SpeakerSetupKind::Crossovers));
    }

    #[test]
    fn crossover_groups_of_present_speakers() {
        let layout = probe_layout(DistanceUnit::Metres);
        let groups = probe_setup().present_crossovers(Some(&layout), None);
        assert_eq!(
            groups,
            BTreeMap::from([
                (CrossoverGroup::Front, CrossoverSetting::Hertz(80)),
                (CrossoverGroup::Surround, CrossoverSetting::Hertz(80))
            ])
        );
        assert_eq!(
            probe_setup().present_crossovers(None, None).len(),
            CrossoverGroup::ALL.len()
        );
    }

    /// The X3600H with Large fronts and no subwoofer reported `SSCFRFRO 040`; its Web Control
    /// page shows the front as Full Band (Denon: a Large speaker has no crossover unless a
    /// subwoofer takes the bass of every channel), the dialog showed 40 Hz to change.
    #[test]
    fn large_speakers_without_a_subwoofer_play_full_band() {
        let mut setup = configuration_of(
            &[
                ("FRO", "LAR"),
                ("CEN", "SMA"),
                ("SUA", "SMA"),
                ("SWF", "NON"),
            ],
            None,
        );
        for (group, hertz) in [
            (CrossoverGroup::Front, 40),
            (CrossoverGroup::Center, 80),
            (CrossoverGroup::Surround, 200),
        ] {
            setup
                .crossovers
                .insert(group, CrossoverSetting::Hertz(hertz));
        }
        let x3600h = BTreeMap::from([
            (CrossoverGroup::Front, CrossoverSetting::FullBand),
            (CrossoverGroup::Center, CrossoverSetting::Hertz(80)),
            (CrossoverGroup::Surround, CrossoverSetting::Hertz(200)),
        ]);
        assert_eq!(setup.present_crossovers(None, None), x3600h);
        // With a subwoofer, "LFE+Main" gives Large speakers a crossover too.
        setup
            .configuration
            .insert("SWF".to_owned(), "1SP".to_owned());
        assert_eq!(
            setup.present_crossovers(None, None)[&CrossoverGroup::Front],
            CrossoverSetting::Hertz(40)
        );
    }

    /// 59.1 ft is 1801 cm, above the 1800 cm cap; the Web Control app
    /// clamps the step to the cap instead of refusing it.
    #[test]
    fn feet_step_reaches_the_largest_distance() {
        let feet = probe_layout(TRUE_FEET);
        assert_eq!(distance_step(1798, &feet, true), Some(1800));
        assert_eq!(distance_step(1800, &feet, true), None);
    }

    /// A value already above the maximum must not become smaller on
    /// "up"; down still steps by one unit.
    #[test]
    fn step_from_above_the_maximum_never_moves_against_its_direction() {
        let milliseconds = probe_layout(DistanceUnit::Milliseconds);
        assert_eq!(distance_step(600, &milliseconds, true), None);
        assert_eq!(distance_step(600, &milliseconds, false), Some(599));
    }

    #[test]
    fn distance_steps_per_unit() {
        let metres = probe_layout(DistanceUnit::Metres);
        assert_eq!(distance_step(40, &metres, true), Some(41));
        assert_eq!(distance_step(40, &metres, false), Some(39));
        assert_eq!(distance_step(1800, &metres, true), None);
        assert_eq!(distance_step(0, &metres, false), None);
        let milliseconds = probe_layout(DistanceUnit::Milliseconds);
        assert_eq!(distance_step(40, &milliseconds, true), Some(41));
        assert_eq!(distance_step(500, &milliseconds, true), None);
        let feet = probe_layout(TRUE_FEET);
        assert_eq!(distance_step(40, &feet, true), Some(43));
        assert_eq!(distance_step(40, &feet, false), Some(37));
    }

    /// The X3600H's page converts with a 30 cm foot (`M2FConvertRatio` 3000): 420 cm are
    /// 14.0 ft there, not the 13.8 ft of the true foot. Its feet were never recorded on a
    /// receiver, so they are shown and not stepped; feet of an unknown ratio show the raw value.
    #[test]
    fn feet_follow_the_pages_ratio_and_step_only_with_the_true_foot() {
        let thirty_centimetres = DistanceUnit::Feet(FeetRatio::ThirtyCentimetres);
        let unknown = DistanceUnit::Feet(FeetRatio::Unknown);
        let text = |unit| distance_text(Language::English, 420, Some(unit));
        assert_eq!(text(thirty_centimetres), "14.0 ft");
        assert_eq!(text(TRUE_FEET), "13.8 ft");
        assert_eq!(text(unknown), "420");
        for unit in [thirty_centimetres, unknown] {
            let layout = probe_layout(unit);
            assert_eq!(distance_step(420, &layout, true), None, "{unit:?}");
            assert_eq!(distance_step(420, &layout, false), None, "{unit:?}");
        }
        assert_eq!(
            distance_step(420, &probe_layout(TRUE_FEET), true),
            Some(424)
        );
    }
}

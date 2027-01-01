//! The dashboard as data: every tab, section and item has a fixed identity, so what is shown is
//! decided and filtered in the model while the UI only draws.

use denon_core::{
    Channel, DeviceDetail, DeviceDetailKind, KnownChannel, SetupValueKind, SoundDetailKind,
    SpeakerMap, SpeakerSelection, Zone,
};

use super::dashboard::{
    DashboardTab, shows_audyssey_values, shows_tone_levels, shows_zone2_controls, signal_chips,
    signal_line, tabs_for,
};
use super::device::DeviceModel;
use super::device_details::{
    DEVICE_KINDS, DetailRow, SIGNAL_KINDS, device_detail_rows, label as device_detail_label,
    signal_detail_rows,
};
use super::graphic_eq;
use super::hdmi::{HdmiSettingKind, HdmiSignalRow, setting_rows, signal_rows};
use super::hdmi_diagnostics;
use super::setup_values::{
    self, HDMI_CONTROL_KINDS, ON_SCREEN_KINDS, VOLUME_KINDS, ZONE2_KINDS,
    label as setup_value_label,
};
use super::sound_details::{label as sound_detail_label, sound_detail_rows};
use super::zone2_settings::{zone2_setting_rows, zone2_steppers};
use crate::text::Text;

/// Subwoofer level rows: the receiver reports up to four subwoofers (`SW` to `SW4`).
#[cfg(test)]
const SUBWOOFER_NUMBERS: std::ops::RangeInclusive<u8> = 1..=4;
const KEY_SEPARATOR: char = '.';
const TAB_PREFIX: &str = "tab";
const SECTION_PREFIX: &str = "section";
const ITEM_PREFIX: &str = "item";
/// The key name `item_key` gives `ItemId::ChannelLevel`.
#[cfg(test)]
const CHANNEL_LEVEL_NAME: &str = "channel_level";

#[cfg(test)]
const ZONES: [Zone; 2] = [Zone::Main, Zone::Zone2];

/// A signal value shown as a status chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SignalValue {
    InputFormat,
    SampleRate,
    ChannelLayout,
    InputResolution,
    OutputResolution,
}

impl SignalValue {
    pub fn label(self) -> Text {
        match self {
            Self::InputFormat => Text::InputFormat,
            Self::SampleRate => Text::SampleRate,
            Self::ChannelLayout => Text::ChannelLayout,
            Self::InputResolution => Text::InputResolution,
            Self::OutputResolution => Text::OutputResolution,
        }
    }

    pub const ALL: [Self; 5] = [
        Self::InputFormat,
        Self::SampleRate,
        Self::ChannelLayout,
        Self::InputResolution,
        Self::OutputResolution,
    ];
}

/// A network service or lock the Device tab shows as a status chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServiceKind {
    AirPlay,
    SpotifyConnect,
    SetupLock,
    MenuLock,
}

impl ServiceKind {
    pub const ALL: [Self; 4] = [
        Self::AirPlay,
        Self::SpotifyConnect,
        Self::SetupLock,
        Self::MenuLock,
    ];
}

/// One row of the zone 2 settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone2Row {
    Bass,
    Treble,
    FrontLeft,
    FrontRight,
    Channels,
    HighPass,
    HdmiAudio,
    AutoStandby,
}

impl Zone2Row {
    pub const ALL: [Self; 8] = [
        Self::Bass,
        Self::Treble,
        Self::FrontLeft,
        Self::FrontRight,
        Self::Channels,
        Self::HighPass,
        Self::HdmiAudio,
        Self::AutoStandby,
    ];
}

/// A channel level row: a channel the receiver names that this program does not know keeps its
/// token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelKey {
    Known(KnownChannel),
    Raw(String),
}

/// One drawable row, chip or block of the dashboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemId {
    SignalLine,
    /// The Listen tab's copies of the Sound card's rows: hidden separately.
    ListenSoundMode,
    ListenDiracSlot,
    Power(Zone),
    ZoneOffNotice(Zone),
    Volume(Zone),
    Mute(Zone),
    Source(Zone),
    QuickSelect(Zone),
    Sleep(Zone),
    Zone2Line,
    SoundMode,
    DiracSlot,
    DiracFilter,
    ToneControl,
    Bass,
    Treble,
    Subwoofer(u8),
    SubwooferMode,
    Lfe,
    AudysseyValues,
    AudysseyNote,
    SoundDetail(SoundDetailKind),
    ChannelLevel(ChannelKey),
    Cover,
    Song,
    Artist,
    Album,
    Station,
    MusicSource,
    PlaybackButtons,
    Position,
    Queue,
    Library,
    SignalChip(SignalValue),
    DeviceDetail(DeviceDetailKind),
    InputSignalGrid,
    ActiveSpeakersGrid,
    Zone2Setting(Zone2Row),
    Dimmer,
    AutoStandby,
    EcoChip,
    Service(ServiceKind),
    /// Every TV on the HDMI outputs, one block each.
    HdmiTelevision,
    HdmiSignal(HdmiSignalRow),
    HdmiSetting(HdmiSettingKind),
    /// Opens the window of the HDMI diagnostics.
    HdmiDiagnostics,
    /// A setting of the receiver's own setup menu.
    SetupValue(SetupValueKind),
}

/// A card or a sub-section inside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SectionId {
    SignalLine,
    MainZone,
    Zone2,
    ListenSound,
    NowPlaying,
    TrackDetails,
    Playback,
    Queue,
    Sound,
    Audyssey,
    SoundDetails,
    ChannelLevels,
    Signal,
    InputSignal,
    ActiveSpeakers,
    Hdmi,
    Device,
    VolumeSettings,
    OnScreenDisplay,
    HdmiControl,
}

impl SectionId {
    #[cfg(test)]
    pub const ALL: [Self; 20] = [
        Self::SignalLine,
        Self::MainZone,
        Self::Zone2,
        Self::ListenSound,
        Self::NowPlaying,
        Self::TrackDetails,
        Self::Playback,
        Self::Queue,
        Self::Sound,
        Self::Audyssey,
        Self::SoundDetails,
        Self::ChannelLevels,
        Self::Signal,
        Self::InputSignal,
        Self::ActiveSpeakers,
        Self::Hdmi,
        Self::Device,
        Self::VolumeSettings,
        Self::OnScreenDisplay,
        Self::HdmiControl,
    ];
}

/// What a customisation names: a whole tab, a section or one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomKey {
    Tab(DashboardTab),
    Section(SectionId),
    Item(ItemId),
}

impl CustomKey {
    /// The stable text stored in the state file; never built from a display text.
    pub fn key(&self) -> String {
        match self {
            Self::Tab(tab) => joined(TAB_PREFIX, &snake_case(tab)),
            Self::Section(section) => joined(SECTION_PREFIX, &snake_case(section)),
            Self::Item(item) => joined(ITEM_PREFIX, &item_key(item)),
        }
    }

    #[cfg(test)]
    pub fn from_key(key: &str) -> Option<CustomKey> {
        let (prefix, rest) = key.split_once(KEY_SEPARATOR)?;
        match prefix {
            TAB_PREFIX => [DashboardTab::Home]
                .into_iter()
                .chain(DashboardTab::ALL)
                .find(|tab| snake_case(tab) == rest)
                .map(Self::Tab),
            SECTION_PREFIX => SectionId::ALL
                .into_iter()
                .find(|section| snake_case(section) == rest)
                .map(Self::Section),
            ITEM_PREFIX => item_from_key(rest).map(Self::Item),
            _ => None,
        }
    }
}

#[cfg(test)]
fn item_from_key(rest: &str) -> Option<ItemId> {
    if let Some(token) = rest
        .strip_prefix(CHANNEL_LEVEL_NAME)
        .and_then(|after| after.strip_prefix(KEY_SEPARATOR))
    {
        let channel = Channel::from_token(&token.to_uppercase());
        return Some(ItemId::ChannelLevel(channel_key(&channel)));
    }
    every_item().into_iter().find(|item| item_key(item) == rest)
}

/// The variant name, then its payload: `sound_detail.dialogue_enhancer`, `power.zone2`.
fn item_key(item: &ItemId) -> String {
    let debug = format!("{item:?}");
    let variant = debug.split('(').next().unwrap_or_default();
    let name = words_joined(variant);
    match item_payload(item) {
        Some(payload) => joined(&name, &payload),
        None => name,
    }
}

fn item_payload(item: &ItemId) -> Option<String> {
    match item {
        ItemId::Power(zone)
        | ItemId::ZoneOffNotice(zone)
        | ItemId::Volume(zone)
        | ItemId::Mute(zone)
        | ItemId::Source(zone)
        | ItemId::QuickSelect(zone)
        | ItemId::Sleep(zone) => Some(snake_case(zone)),
        ItemId::Subwoofer(number) => Some(number.to_string()),
        ItemId::SoundDetail(kind) => Some(snake_case(kind)),
        // Known and unknown channels share the token, so a channel learnt later keeps its key.
        ItemId::ChannelLevel(ChannelKey::Known(channel)) => Some(channel.token().to_lowercase()),
        ItemId::ChannelLevel(ChannelKey::Raw(token)) => Some(token.to_lowercase()),
        ItemId::SignalChip(value) => Some(snake_case(value)),
        ItemId::DeviceDetail(kind) => Some(snake_case(kind)),
        ItemId::Zone2Setting(kind) => Some(snake_case(kind)),
        ItemId::Service(kind) => Some(snake_case(kind)),
        ItemId::HdmiSignal(row) => Some(snake_case(row)),
        ItemId::HdmiSetting(kind) => Some(snake_case(kind)),
        ItemId::SetupValue(kind) => Some(snake_case(kind)),
        _ => None,
    }
}

fn joined(first: &str, second: &str) -> String {
    format!("{first}{KEY_SEPARATOR}{second}")
}

/// `FrontLeft` → `front_left`, `Zone2` → `zone2`; from the Rust name, never from a display text.
fn snake_case(value: &impl std::fmt::Debug) -> String {
    words_joined(&format!("{value:?}"))
}

fn words_joined(name: &str) -> String {
    let mut result = String::new();
    for (index, character) in name.chars().enumerate() {
        let starts_word = character.is_uppercase() && index > 0;
        if starts_word {
            result.push('_');
        }
        result.extend(character.to_lowercase());
    }
    result
}

/// A card or a sub-section: its items, then its sub-sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub id: SectionId,
    pub items: Vec<ItemId>,
    pub subsections: Vec<Section>,
}

/// One tab: its `TAB_COLUMNS` columns of cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabLayout {
    pub tab: DashboardTab,
    pub columns: Vec<Vec<Section>>,
}

/// Every tab has this many columns; apart from Listen's, the second is empty until the user
/// fills it.
pub const TAB_COLUMNS: usize = 2;
/// The column a tab starts with; it is never left empty by a move.
pub const LEFT_COLUMN: usize = 0;

/// The card a sub-section belongs to, as the cards below are built (a test keeps the two in
/// step); a detached sub-section goes back there.
pub fn parent_card(id: SectionId) -> Option<SectionId> {
    match id {
        SectionId::Audyssey | SectionId::SoundDetails | SectionId::ChannelLevels => {
            Some(SectionId::Sound)
        }
        SectionId::InputSignal | SectionId::ActiveSpeakers => Some(SectionId::Signal),
        SectionId::TrackDetails | SectionId::Playback => Some(SectionId::NowPlaying),
        _ => None,
    }
}

/// The signal line spans the Listen columns and is drawn above them, so it never moves.
pub fn spans_columns(id: SectionId) -> bool {
    id == SectionId::SignalLine
}

/// Which parts a layout holds: those that apply right now, every part the model can show (the
/// catalogue of the add parts panel), or both together, for the dashboard that shows what does
/// not apply greyed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutScope {
    Now,
    Possible,
    NowAndPossible,
}

/// Every part the model can show, also what does not apply right now; notices are left out.
pub fn catalogue(model: &DeviceModel) -> Vec<TabLayout> {
    dashboard_layout_in(model, LayoutScope::Possible)
}

/// What applies now with every other part the model can show; the notes that explain the current
/// state stay.
pub fn layout_with_unavailable(model: &DeviceModel) -> Vec<TabLayout> {
    dashboard_layout_in(model, LayoutScope::NowAndPossible)
}

impl LayoutScope {
    /// Whether a part whose condition is `applies` belongs to the layout.
    fn keeps(self, applies: bool) -> bool {
        applies || self.lists_every_part()
    }

    fn lists_every_part(self) -> bool {
        self != LayoutScope::Now
    }

    fn keeps_notices(self) -> bool {
        self != LayoutScope::Possible
    }
}

/// The tabs, sections and items that apply to `model` now.
pub fn dashboard_layout(model: &DeviceModel) -> Vec<TabLayout> {
    dashboard_layout_in(model, LayoutScope::Now)
}

pub fn dashboard_layout_in(model: &DeviceModel, scope: LayoutScope) -> Vec<TabLayout> {
    tabs_for(model)
        .into_iter()
        .map(|tab| TabLayout {
            tab,
            columns: columns(model, tab, scope)
                .into_iter()
                .map(|column| column.into_iter().filter(Section::has_content).collect())
                .collect(),
        })
        .collect()
}

/// Whether the volume row of `zone` carries the zone's mute part as a button: where a card's
/// `items` hold both, outside Customise.
pub fn mute_in_volume_row(items: &[ItemId], zone: Zone) -> bool {
    items.contains(&ItemId::Volume(zone)) && items.contains(&ItemId::Mute(zone))
}

/// The items of a card with a row of their own outside Customise.
pub fn own_rows(items: &[ItemId]) -> impl Iterator<Item = &ItemId> {
    items
        .iter()
        .filter(|item| !matches!(item, ItemId::Mute(zone) if mute_in_volume_row(items, *zone)))
}

impl Section {
    fn new(id: SectionId, items: Vec<ItemId>) -> Self {
        Self {
            id,
            items,
            subsections: Vec::new(),
        }
    }

    fn with_subsections(mut self, subsections: Vec<Section>) -> Self {
        self.subsections = subsections
            .into_iter()
            .filter(Section::has_content)
            .collect();
        self
    }

    pub(crate) fn has_content(&self) -> bool {
        !self.items.is_empty() || !self.subsections.is_empty()
    }
}

fn columns(model: &DeviceModel, tab: DashboardTab, scope: LayoutScope) -> Vec<Vec<Section>> {
    match tab {
        DashboardTab::Listen => vec![
            vec![
                signal_line_section(model),
                zone_section(model, Zone::Main, scope),
                listen_sound_section(model),
            ],
            [now_playing_section(model, scope)]
                .into_iter()
                .chain(queue_section(model, scope))
                .collect(),
        ],
        DashboardTab::Sound => vec![vec![sound_section(model, scope)], Vec::new()],
        DashboardTab::Signal => vec![
            vec![
                signal_section(model, scope),
                hdmi_section(model, scope),
                setup_value_section(model, SectionId::HdmiControl, &HDMI_CONTROL_KINDS),
            ],
            Vec::new(),
        ],
        DashboardTab::Zone2 => vec![vec![zone_section(model, Zone::Zone2, scope)], Vec::new()],
        DashboardTab::Device => vec![
            vec![
                device_section(model, scope),
                setup_value_section(model, SectionId::VolumeSettings, &VOLUME_KINDS),
                setup_value_section(model, SectionId::OnScreenDisplay, &ON_SCREEN_KINDS),
            ],
            Vec::new(),
        ],
        // Built from the collected parts of the other tabs, not from the receiver.
        DashboardTab::Home => Vec::new(),
    }
}

/// The settings of `kinds` the receiver told, in every scope: one it never told is most likely one
/// the model does not have, so it is neither greyed out nor offered.
fn setup_value_items<'a>(
    model: &'a DeviceModel,
    kinds: &'a [SetupValueKind],
) -> impl Iterator<Item = ItemId> + 'a {
    kinds
        .iter()
        .filter(|kind| setup_values::reported(&model.state, **kind).is_some())
        .map(|kind| ItemId::SetupValue(*kind))
}

fn setup_value_section(model: &DeviceModel, id: SectionId, kinds: &[SetupValueKind]) -> Section {
    Section::new(id, setup_value_items(model, kinds).collect())
}

fn signal_line_section(model: &DeviceModel) -> Section {
    let has_line = !signal_line(&model.state.signal).is_empty();
    let items = if has_line {
        vec![ItemId::SignalLine]
    } else {
        Vec::new()
    };
    Section::new(SectionId::SignalLine, items)
}

fn has_dirac(model: &DeviceModel) -> bool {
    model
        .capabilities
        .as_ref()
        .is_some_and(|capabilities| capabilities.has_dirac)
}

/// The filter of the active Dirac slot, once the receiver reported its type or state.
fn has_dirac_filter(model: &DeviceModel) -> bool {
    let audio = &model.state.audio;
    let Some(Some(active)) = audio.dirac_active_slot else {
        return false;
    };
    audio
        .dirac_slots
        .get(&active)
        .is_some_and(|slot| slot.filter_type.is_some() || slot.filter_loaded.is_some())
}

fn zone_section(model: &DeviceModel, zone: Zone, scope: LayoutScope) -> Section {
    let mut items = vec![ItemId::Power(zone)];
    let switched_off = model.zone_is_on(zone) == Some(false);
    if switched_off && scope.keeps_notices() {
        items.push(ItemId::ZoneOffNotice(zone));
    }
    let controls_apply = zone == Zone::Main || shows_zone2_controls(model);
    if scope.keeps(controls_apply) {
        items.extend([
            ItemId::Volume(zone),
            ItemId::Mute(zone),
            ItemId::Source(zone),
            ItemId::QuickSelect(zone),
            ItemId::Sleep(zone),
        ]);
    }
    match zone {
        Zone::Main if model.zone_available(Zone::Zone2) => items.push(ItemId::Zone2Line),
        Zone::Main => {}
        Zone::Zone2 => {
            items.extend(zone2_setting_items(model, scope));
            items.extend(setup_value_items(model, &ZONE2_KINDS));
        }
    }
    let id = match zone {
        Zone::Main => SectionId::MainZone,
        Zone::Zone2 => SectionId::Zone2,
    };
    Section::new(id, items)
}

/// The settings the receiver reported: a model that never answers shows no empty steppers.
fn zone2_setting_items(model: &DeviceModel, scope: LayoutScope) -> Vec<ItemId> {
    if scope.lists_every_part() {
        return Zone2Row::ALL.map(ItemId::Zone2Setting).to_vec();
    }
    let settings = &model.state.zone2_settings;
    let steppers = zone2_steppers(settings)
        .into_iter()
        .filter(|stepper| stepper.decibels.is_some())
        .map(|stepper| ItemId::Zone2Setting(stepper.target.row()));
    let choices = zone2_setting_rows(settings).into_iter().map(|row| row.item);
    steppers.into_iter().chain(choices).collect()
}

fn listen_sound_section(model: &DeviceModel) -> Section {
    let mut items = vec![ItemId::ListenSoundMode];
    if has_dirac(model) {
        items.push(ItemId::ListenDiracSlot);
    }
    Section::new(SectionId::ListenSound, items)
}

/// Two groups, each row a part of its own: what is playing, and how to
/// control it.
fn now_playing_section(model: &DeviceModel, scope: LayoutScope) -> Section {
    let media = model.state.media.as_ref();
    let reported = |value: fn(&denon_core::NowPlaying) -> bool| media.is_some_and(value);
    let has_source = reported(|media| media.source_name.is_some() || media.source_id.is_some());
    let track = [
        (reported(|media| media.image_url.is_some()), ItemId::Cover),
        (reported(|media| media.song.is_some()), ItemId::Song),
        (reported(|media| media.artist.is_some()), ItemId::Artist),
        (reported(|media| media.album.is_some()), ItemId::Album),
        (reported(|media| media.station.is_some()), ItemId::Station),
        (has_source, ItemId::MusicSource),
    ];
    let playback = model.state.playback.as_ref();
    let controls = [
        (playback.is_some(), ItemId::PlaybackButtons),
        (
            playback.is_some_and(|playback| playback.progress.is_some()),
            ItemId::Position,
        ),
        (true, ItemId::Library),
    ];
    let group = |id: SectionId, rows: &[(bool, ItemId)]| {
        let items = rows
            .iter()
            .filter(|(shown, _)| scope.keeps(*shown))
            .map(|(_, item)| item.clone())
            .collect();
        Section::new(id, items)
    };
    let subsections = [
        group(SectionId::TrackDetails, &track),
        group(SectionId::Playback, &controls),
    ]
    .into_iter()
    .filter(|section| !section.items.is_empty())
    .collect();
    Section {
        id: SectionId::NowPlaying,
        items: Vec::new(),
        subsections,
    }
}

/// The queue as a card of its own, shown while HEOS reports a player, also
/// when the queue is empty.
fn queue_section(model: &DeviceModel, scope: LayoutScope) -> Option<Section> {
    let has_player = model.state.playback.is_some();
    scope
        .keeps(has_player)
        .then(|| Section::new(SectionId::Queue, vec![ItemId::Queue]))
}

fn sound_section(model: &DeviceModel, scope: LayoutScope) -> Section {
    let audio = &model.state.audio;
    let mut items = vec![ItemId::SoundMode];
    if has_dirac(model) {
        items.push(ItemId::DiracSlot);
        if scope.keeps(has_dirac_filter(model)) {
            items.push(ItemId::DiracFilter);
        }
    }
    items.push(ItemId::ToneControl);
    if scope.keeps(shows_tone_levels(audio)) {
        items.extend([ItemId::Bass, ItemId::Treble]);
    }
    items.extend(
        audio
            .subwoofer_levels
            .keys()
            .copied()
            .map(ItemId::Subwoofer),
    );
    items.extend([ItemId::SubwooferMode, ItemId::Lfe]);
    let calibrated = shows_audyssey_values(audio);
    let mut audyssey = Vec::new();
    if !calibrated && scope.keeps_notices() {
        audyssey.push(ItemId::AudysseyNote);
    }
    if scope.keeps(calibrated) {
        audyssey.push(ItemId::AudysseyValues);
    }
    let offered: Vec<ItemId> = sound_detail_rows(audio)
        .into_iter()
        .map(|row| row.item)
        .collect();
    // In `ALL` order, so each keeps its place whatever else applies.
    let details = SoundDetailKind::ALL
        .into_iter()
        .flat_map(|kind| {
            let detail = ItemId::SoundDetail(kind);
            let listed = scope.keeps(offered.contains(&detail));
            let followers = setup_value_items(model, setup_values_after(kind));
            listed.then_some(detail).into_iter().chain(followers)
        })
        .collect();
    let levels = audio
        .channel_volumes
        .keys()
        .map(|channel| ItemId::ChannelLevel(channel_key(channel)))
        .collect();
    Section::new(SectionId::Sound, items).with_subsections(vec![
        Section::new(SectionId::Audyssey, audyssey),
        Section::new(SectionId::SoundDetails, details),
        Section::new(SectionId::ChannelLevels, levels),
    ])
}

/// The setup menu setting that belongs to a sound detail and stands right behind it.
fn setup_values_after(kind: SoundDetailKind) -> &'static [SetupValueKind] {
    match kind {
        SoundDetailKind::AudioDelay => &[SetupValueKind::AutoLipSync],
        SoundDetailKind::GraphicEq => &[SetupValueKind::EqualizerSpeakers],
        _ => &[],
    }
}

fn channel_key(channel: &Channel) -> ChannelKey {
    match channel {
        Channel::Known(known) => ChannelKey::Known(*known),
        Channel::Unknown(token) => ChannelKey::Raw(token.clone()),
    }
}

/// Read-only rows are chips; the Signal card shows its chips before its settings.
fn signal_section(model: &DeviceModel, scope: LayoutScope) -> Section {
    let chips = signal_chips(&model.state.signal)
        .into_iter()
        .map(|(value, _)| ItemId::SignalChip(value));
    let (settable, read_only) = split_by_control(signal_detail_rows(&model.state.device));
    let now: Vec<ItemId> = chips
        .chain(read_only)
        .chain(setup_value_items(model, &[SetupValueKind::VideoSelect]))
        .chain(settable)
        .collect();
    let items = match scope {
        LayoutScope::Now => now,
        LayoutScope::Possible | LayoutScope::NowAndPossible => with_missing(
            now,
            SignalValue::ALL
                .map(ItemId::SignalChip)
                .into_iter()
                .chain(SIGNAL_KINDS.map(ItemId::DeviceDetail)),
        ),
    };
    let grids_apply = model.state.speaker_map.is_some() || model.awaits_speaker_map();
    // Without a map there is nothing to grey out, only empty cards; the catalogue still offers them.
    let grids = if grids_apply || scope == LayoutScope::Possible {
        vec![
            Section::new(SectionId::InputSignal, vec![ItemId::InputSignalGrid]),
            Section::new(SectionId::ActiveSpeakers, vec![ItemId::ActiveSpeakersGrid]),
        ]
    } else {
        Vec::new()
    };
    Section::new(SectionId::Signal, items).with_subsections(grids)
}

/// The TV and signal parts unless the model left the first read unanswered, then the playing
/// source's settings.
fn hdmi_section(model: &DeviceModel, scope: LayoutScope) -> Section {
    let blocks = model
        .shows_hdmi_blocks()
        .then(|| {
            std::iter::once(ItemId::HdmiTelevision).chain(
                signal_rows(&model.state.hdmi.signal)
                    .into_iter()
                    .map(ItemId::HdmiSignal),
            )
        })
        .into_iter()
        .flatten();
    let settings = setting_rows(model)
        .into_iter()
        .map(|row| ItemId::HdmiSetting(row.kind));
    // In every scope: a model without the diagnostics can never show them.
    let diagnostics = hdmi_diagnostics::is_offered(model).then_some(ItemId::HdmiDiagnostics);
    let now: Vec<ItemId> = blocks.chain(settings).chain(diagnostics.clone()).collect();
    let items = match scope {
        LayoutScope::Now => now,
        // Every part in the card's own order: appended, a greyed-out signal row would stand
        // after the settings.
        LayoutScope::Possible | LayoutScope::NowAndPossible => {
            every_hdmi_item().chain(diagnostics).collect()
        }
    };
    Section::new(SectionId::Hdmi, items)
}

fn every_hdmi_item() -> impl Iterator<Item = ItemId> {
    std::iter::once(ItemId::HdmiTelevision)
        .chain(HdmiSignalRow::ALL.map(ItemId::HdmiSignal))
        .chain(HdmiSettingKind::ALL.map(ItemId::HdmiSetting))
}

const SPEAKER_SELECTION: ItemId = ItemId::DeviceDetail(DeviceDetailKind::SpeakerSelection);

/// The receiver reports "Height + floor" even without height speakers, where the choice between
/// playing with and without them means nothing. An unread speaker map hides nothing. While they
/// are switched off the map may leave them out, and the way back must stay.
fn speaker_selection_applies(model: &DeviceModel) -> bool {
    let state = &model.state;
    let kind = DeviceDetailKind::SpeakerSelection;
    let floor = DeviceDetail::SpeakerSelection(SpeakerSelection::Floor);
    let is_switched_off = state.device.details.get(&kind) == Some(&floor);
    let map = state.speaker_map.as_ref();
    is_switched_off || map.is_none_or(SpeakerMap::has_height_speakers)
}

/// The Device card shows its settings before its chips.
fn device_section(model: &DeviceModel, scope: LayoutScope) -> Section {
    let (settable, read_only) = split_by_control(device_detail_rows(&model.state.device));
    let (setup_shown, setup_settable): (Vec<ItemId>, Vec<ItemId>) =
        setup_value_items(model, &setup_values::DEVICE_KINDS)
            .partition(|item| is_chip(model, item));
    let now: Vec<ItemId> = [ItemId::Dimmer, ItemId::AutoStandby]
        .into_iter()
        .chain(settable)
        .chain(setup_value_items(model, &[SetupValueKind::MenuLanguage]))
        .chain(setup_settable)
        .chain([ItemId::EcoChip])
        .chain(read_only)
        .chain(setup_shown)
        .filter(|item| *item != SPEAKER_SELECTION || speaker_selection_applies(model))
        .collect();
    let items = match scope {
        LayoutScope::Now => now,
        LayoutScope::Possible | LayoutScope::NowAndPossible => with_missing(
            now,
            DEVICE_KINDS
                .map(ItemId::DeviceDetail)
                .into_iter()
                .chain(ServiceKind::ALL.map(ItemId::Service)),
        ),
    };
    Section::new(SectionId::Device, items)
}

/// The parts shown now in their usual order, then every other possible one: the catalogue and the
/// greyed-out dashboard keep a card's order where it knows it.
fn with_missing(now: Vec<ItemId>, every: impl IntoIterator<Item = ItemId>) -> Vec<ItemId> {
    let mut items = now;
    for item in every {
        if !items.contains(&item) {
            items.push(item);
        }
    }
    items
}

fn split_by_control(rows: Vec<DetailRow>) -> (Vec<ItemId>, Vec<ItemId>) {
    let (settable, read_only): (Vec<DetailRow>, Vec<DetailRow>) =
        rows.into_iter().partition(|row| row.control.is_some());
    let items = |rows: Vec<DetailRow>| rows.into_iter().map(|row| row.item).collect();
    (items(settable), items(read_only))
}

/// Read-only values are status chips: the signal values, the ECO mode, the Dirac filter, and the
/// setup menu settings and detail rows the receiver takes no set for.
pub fn is_chip(model: &DeviceModel, item: &ItemId) -> bool {
    match item {
        ItemId::SignalChip(_) | ItemId::EcoChip | ItemId::DiracFilter | ItemId::Service(_) => true,
        ItemId::SetupValue(SetupValueKind::EqualizerSpeakers) => !graphic_eq::is_adjustable(model),
        ItemId::SetupValue(kind) => setup_values::is_only_shown(model, *kind),
        ItemId::DeviceDetail(_) => detail_row(model, item).is_some_and(|row| row.control.is_none()),
        _ => false,
    }
}

/// The detail row (Signal, Device or zone 2 card) that draws `item`.
pub fn detail_row(model: &DeviceModel, item: &ItemId) -> Option<DetailRow> {
    let device = &model.state.device;
    signal_detail_rows(device)
        .into_iter()
        .chain(device_detail_rows(device))
        .chain(zone2_setting_rows(&model.state.zone2_settings))
        .find(|row| &row.item == item)
}

impl From<&ChannelKey> for Channel {
    fn from(key: &ChannelKey) -> Self {
        match key {
            ChannelKey::Known(known) => Channel::Known(*known),
            ChannelKey::Raw(token) => Channel::from_token(token),
        }
    }
}

/// What the user reads as a part's name: in its checkbox and its menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartName {
    Text(Text),
    /// "Subwoofer 2".
    Numbered(Text, u8),
    /// A channel's own token ("FL", or one this program does not know).
    Token(String),
}

pub fn part_name(key: &CustomKey) -> PartName {
    match key {
        CustomKey::Tab(tab) => PartName::Text(tab.title()),
        CustomKey::Section(section) => PartName::Text(section_name(*section)),
        CustomKey::Item(item) => item_name(item),
    }
}

fn section_name(section: SectionId) -> Text {
    match section {
        SectionId::SignalLine => Text::SignalLine,
        SectionId::MainZone => Text::MainZone,
        SectionId::Zone2 => Text::Zone2,
        SectionId::ListenSound | SectionId::Sound => Text::Sound,
        SectionId::NowPlaying => Text::NowPlaying,
        SectionId::TrackDetails => Text::TrackDetails,
        SectionId::Playback => Text::Playback,
        SectionId::Queue => Text::Queue,
        SectionId::Audyssey => Text::Audyssey,
        SectionId::SoundDetails => Text::SoundDetails,
        SectionId::ChannelLevels => Text::ChannelLevels,
        SectionId::Signal => Text::Signal,
        SectionId::InputSignal => Text::InputSignal,
        SectionId::ActiveSpeakers => Text::ActiveSpeakers,
        SectionId::Hdmi => Text::HdmiCard,
        SectionId::Device => Text::Device,
        SectionId::VolumeSettings => Text::Volume,
        SectionId::OnScreenDisplay => Text::OnScreenDisplay,
        SectionId::HdmiControl => Text::HdmiControl,
    }
}

fn item_name(item: &ItemId) -> PartName {
    let text = match item {
        ItemId::Subwoofer(number) => return PartName::Numbered(Text::Subwoofer, *number),
        ItemId::ChannelLevel(ChannelKey::Known(channel)) => {
            return PartName::Token(channel.token().to_owned());
        }
        ItemId::ChannelLevel(ChannelKey::Raw(token)) => return PartName::Token(token.clone()),
        ItemId::SignalLine => Text::SignalLine,
        ItemId::ListenSoundMode | ItemId::SoundMode => Text::SoundMode,
        ItemId::ListenDiracSlot | ItemId::DiracSlot => Text::DiracSlot,
        ItemId::Power(_) => Text::Power,
        ItemId::ZoneOffNotice(_) => Text::ZoneIsOff,
        ItemId::Volume(_) => Text::Volume,
        ItemId::Mute(_) => Text::Mute,
        ItemId::Source(_) => Text::Source,
        ItemId::QuickSelect(_) => Text::QuickSelect,
        ItemId::Sleep(_) => Text::SleepTimer,
        ItemId::Zone2Line => Text::Zone2Line,
        ItemId::DiracFilter => Text::DiracFilter,
        ItemId::ToneControl => Text::ToneControl,
        ItemId::Bass => Text::Bass,
        ItemId::Treble => Text::Treble,
        ItemId::SubwooferMode => Text::SubwooferMode,
        ItemId::Lfe => Text::Lfe,
        ItemId::AudysseyValues | ItemId::AudysseyNote => Text::Audyssey,
        ItemId::SoundDetail(kind) => sound_detail_label(*kind),
        ItemId::Cover => Text::Cover,
        ItemId::Song => Text::Song,
        ItemId::Artist => Text::Artist,
        ItemId::Album => Text::Album,
        ItemId::Station => Text::Station,
        ItemId::MusicSource => Text::MusicSource,
        ItemId::PlaybackButtons => Text::PlaybackButtons,
        ItemId::Position => Text::Position,
        ItemId::Queue => Text::Queue,
        ItemId::Library => Text::LibraryPart,
        ItemId::SignalChip(value) => value.label(),
        ItemId::DeviceDetail(kind) => device_detail_label(*kind),
        ItemId::InputSignalGrid => Text::InputSignal,
        ItemId::ActiveSpeakersGrid => Text::ActiveSpeakers,
        ItemId::Zone2Setting(row) => zone2_row_name(*row),
        ItemId::Dimmer => Text::Dimmer,
        ItemId::AutoStandby => Text::AutoStandby,
        ItemId::EcoChip => Text::EcoMode,
        ItemId::Service(kind) => service_name(*kind),
        ItemId::HdmiTelevision => Text::Television,
        ItemId::HdmiSignal(row) => row.label(),
        ItemId::HdmiSetting(kind) => kind.label(),
        ItemId::HdmiDiagnostics => Text::HdmiDiagnostics,
        ItemId::SetupValue(kind) => setup_value_label(*kind),
    };
    PartName::Text(text)
}

fn zone2_row_name(row: Zone2Row) -> Text {
    match row {
        Zone2Row::Bass => Text::Bass,
        Zone2Row::Treble => Text::Treble,
        Zone2Row::FrontLeft => Text::FrontLeft,
        Zone2Row::FrontRight => Text::FrontRight,
        Zone2Row::Channels => Text::Zone2Channels,
        Zone2Row::HighPass => Text::HighPassFilter,
        Zone2Row::HdmiAudio => Text::HdmiAudio,
        Zone2Row::AutoStandby => Text::AutoStandby,
    }
}

fn service_name(kind: ServiceKind) -> Text {
    match kind {
        ServiceKind::AirPlay => Text::AirPlay,
        ServiceKind::SpotifyConnect => Text::SpotifyConnect,
        ServiceKind::SetupLock => Text::SetupLock,
        ServiceKind::MenuLock => Text::MenuLock,
    }
}

/// The setup menu settings with a place on the dashboard; the others are in a window.
#[cfg(test)]
fn dashboard_setup_values() -> impl Iterator<Item = SetupValueKind> {
    [
        SetupValueKind::AutoLipSync,
        SetupValueKind::EqualizerSpeakers,
        SetupValueKind::VideoSelect,
        SetupValueKind::MenuLanguage,
    ]
    .into_iter()
    .chain(setup_values::ZONE2_KINDS)
    .chain(setup_values::HDMI_CONTROL_KINDS)
    .chain(setup_values::DEVICE_KINDS)
    .chain(setup_values::VOLUME_KINDS)
    .chain(setup_values::ON_SCREEN_KINDS)
}

/// Every item with a closed set of identities; raw channels are open and not listed.
#[cfg(test)]
pub(super) fn every_item() -> Vec<ItemId> {
    let mut items = vec![
        ItemId::SignalLine,
        ItemId::ListenSoundMode,
        ItemId::ListenDiracSlot,
        ItemId::Zone2Line,
        ItemId::SoundMode,
        ItemId::DiracSlot,
        ItemId::DiracFilter,
        ItemId::ToneControl,
        ItemId::Bass,
        ItemId::Treble,
        ItemId::SubwooferMode,
        ItemId::Lfe,
        ItemId::AudysseyValues,
        ItemId::AudysseyNote,
        ItemId::Cover,
        ItemId::Song,
        ItemId::Artist,
        ItemId::Album,
        ItemId::Station,
        ItemId::MusicSource,
        ItemId::PlaybackButtons,
        ItemId::Position,
        ItemId::Queue,
        ItemId::Library,
        ItemId::InputSignalGrid,
        ItemId::ActiveSpeakersGrid,
        ItemId::Dimmer,
        ItemId::AutoStandby,
        ItemId::EcoChip,
    ];
    for zone in ZONES {
        items.extend([
            ItemId::Power(zone),
            ItemId::ZoneOffNotice(zone),
            ItemId::Volume(zone),
            ItemId::Mute(zone),
            ItemId::Source(zone),
            ItemId::QuickSelect(zone),
            ItemId::Sleep(zone),
        ]);
    }
    items.extend(SUBWOOFER_NUMBERS.map(ItemId::Subwoofer));
    items.extend(SoundDetailKind::ALL.map(ItemId::SoundDetail));
    items.extend(
        KnownChannel::ALL
            .iter()
            .map(|channel| ItemId::ChannelLevel(ChannelKey::Known(*channel))),
    );
    items.extend(SignalValue::ALL.map(ItemId::SignalChip));
    items.extend(DeviceDetailKind::ALL.map(ItemId::DeviceDetail));
    items.extend(Zone2Row::ALL.map(ItemId::Zone2Setting));
    items.extend(ServiceKind::ALL.map(ItemId::Service));
    items.extend(every_hdmi_item());
    items.push(ItemId::HdmiDiagnostics);
    items.extend(dashboard_setup_values().map(ItemId::SetupValue));
    items
}

/// Every tab, section and closed item key.
#[cfg(test)]
fn every_custom_key() -> Vec<CustomKey> {
    [DashboardTab::Home]
        .into_iter()
        .chain(DashboardTab::ALL)
        .map(CustomKey::Tab)
        .chain(SectionId::ALL.map(CustomKey::Section))
        .chain(every_item().into_iter().map(CustomKey::Item))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use denon_core::{
        Availability, Capabilities, Channel, ChannelCell, ChannelLevel, ChannelPresence,
        ConnectionState, DeviceDetail, DiracSlotState, HdmiList, NO_SAMPLE_RATE, ReceiverState,
        SetupValue, Snapshot, SoundDetail, SpeakerSelection,
    };

    use super::*;
    use crate::model::speaker_setup::speaker_values;

    fn capabilities(zones: u8, has_dirac: bool) -> Capabilities {
        Capabilities {
            model: "Test".to_owned(),
            mac: None,
            zones,
            has_dirac,
            has_audyssey: true,
            maximum_volume: None,
            supported_commands: Default::default(),
            sources: Vec::new(),
            quick_select_slots: None,
        }
    }

    fn level() -> ChannelLevel {
        ChannelLevel::from_telnet("50").expect("0 dB")
    }

    fn fixture_state() -> ReceiverState {
        let mut state = ReceiverState::default();
        state.main.power = Some(true);
        state.zone2.power = Some(true);
        state.audio.tone_control = Some(true);
        state.audio.audyssey_calibrated = Some(true);
        state.audio.dirac_active_slot = Some(Some(1));
        state.audio.dirac_slots = BTreeMap::from([(
            1,
            DiracSlotState {
                filter_loaded: Some(true),
                ..DiracSlotState::default()
            },
        )]);
        state.zone2_settings.bass = Some(0);
        state.zone2_settings.treble = Some(0);
        state.audio.subwoofer_levels = BTreeMap::from([(1, level())]);
        state.audio.channel_volumes = BTreeMap::from([
            (Channel::Known(KnownChannel::FrontLeft), level()),
            (Channel::from_token("XYZ"), level()),
        ]);
        state.signal.input_format = Some("PCM".to_owned());
        state.speaker_map = Some(SpeakerMap {
            input_signal: Vec::new(),
            active_speakers: Vec::new(),
            skipped_entries: 0,
        });
        state
    }

    fn model_with(zones: u8, has_dirac: bool, state: ReceiverState) -> DeviceModel {
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: Some(capabilities(zones, has_dirac)),
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        )
    }

    fn fixture() -> DeviceModel {
        model_with(2, true, fixture_state())
    }

    fn tab(model: &DeviceModel, wanted: DashboardTab) -> TabLayout {
        dashboard_layout(model)
            .into_iter()
            .find(|layout| layout.tab == wanted)
            .unwrap_or_else(|| panic!("{wanted:?} in the layout"))
    }

    fn card(model: &DeviceModel, wanted: DashboardTab, id: SectionId) -> Section {
        tab(model, wanted)
            .columns
            .into_iter()
            .flatten()
            .find(|section| section.id == id)
            .unwrap_or_else(|| panic!("{id:?} on {wanted:?}"))
    }

    fn ids(sections: &[Section]) -> Vec<SectionId> {
        sections.iter().map(|section| section.id).collect()
    }

    #[test]
    fn the_layout_lists_every_tab_for_a_receiver_with_zone2() {
        let tabs: Vec<DashboardTab> = dashboard_layout(&fixture())
            .iter()
            .map(|layout| layout.tab)
            .collect();
        assert_eq!(
            tabs,
            [
                DashboardTab::Listen,
                DashboardTab::Sound,
                DashboardTab::Signal,
                DashboardTab::Zone2,
                DashboardTab::Device
            ]
        );
        let single_zone = model_with(1, true, fixture_state());
        assert!(
            dashboard_layout(&single_zone)
                .iter()
                .all(|layout| layout.tab != DashboardTab::Zone2)
        );
    }

    #[test]
    fn the_listen_tab_has_controls_beside_now_playing() {
        let listen = tab(&fixture(), DashboardTab::Listen);
        let columns: Vec<Vec<SectionId>> =
            listen.columns.iter().map(|column| ids(column)).collect();
        assert_eq!(
            columns,
            [
                vec![
                    SectionId::SignalLine,
                    SectionId::MainZone,
                    SectionId::ListenSound
                ],
                vec![SectionId::NowPlaying]
            ]
        );
        assert_eq!(
            card(&fixture(), DashboardTab::Listen, SectionId::MainZone).items,
            [
                ItemId::Power(Zone::Main),
                ItemId::Volume(Zone::Main),
                ItemId::Mute(Zone::Main),
                ItemId::Source(Zone::Main),
                ItemId::QuickSelect(Zone::Main),
                ItemId::Sleep(Zone::Main),
                ItemId::Zone2Line,
            ]
        );
        assert_eq!(
            card(&fixture(), DashboardTab::Listen, SectionId::ListenSound).items,
            [ItemId::ListenSoundMode, ItemId::ListenDiracSlot]
        );
        let now_playing = card(&fixture(), DashboardTab::Listen, SectionId::NowPlaying);
        assert!(now_playing.items.is_empty());
        assert_eq!(ids(&now_playing.subsections), [SectionId::Playback]);
        assert_eq!(now_playing.subsections[0].items, [ItemId::Library]);
    }

    /// The rows of "Now playing" in two visible groups, each row on its own.
    #[test]
    fn now_playing_groups_its_rows_in_two_sub_sections() {
        let mut state = fixture_state();
        state.media = Some(denon_core::NowPlaying {
            song: Some("Song".to_owned()),
            artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            station: Some("Station".to_owned()),
            source_name: Some("Local Music".to_owned()),
            image_url: Some("http://images.example/cover.jpg".to_owned()),
            ..denon_core::NowPlaying::default()
        });
        state.playback = Some(denon_core::HeosPlayback {
            state: denon_core::PlayState::Play,
            mode: Some(denon_core::PlayMode {
                repeat: denon_core::Repeat::Off,
                shuffle: false,
            }),
            progress: Some(denon_core::Progress {
                position: std::time::Duration::from_secs(1),
                duration: None,
            }),
            queue_count: 4,
            ..denon_core::HeosPlayback::default()
        });
        let now_playing = card(
            &model_with(2, true, state),
            DashboardTab::Listen,
            SectionId::NowPlaying,
        );
        assert_eq!(
            ids(&now_playing.subsections),
            [SectionId::TrackDetails, SectionId::Playback]
        );
        assert_eq!(
            now_playing.subsections[0].items,
            [
                ItemId::Cover,
                ItemId::Song,
                ItemId::Artist,
                ItemId::Album,
                ItemId::Station,
                ItemId::MusicSource
            ]
        );
        assert_eq!(
            now_playing.subsections[1].items,
            [ItemId::PlaybackButtons, ItemId::Position, ItemId::Library]
        );
    }

    #[test]
    fn the_cover_is_a_part_only_with_an_image_url() {
        let mut state = fixture_state();
        state.media = Some(denon_core::NowPlaying {
            song: Some("Song".to_owned()),
            ..denon_core::NowPlaying::default()
        });
        let now_playing = card(
            &model_with(2, true, state),
            DashboardTab::Listen,
            SectionId::NowPlaying,
        );
        assert_eq!(now_playing.subsections[0].items, [ItemId::Song]);
    }

    fn with_heos_player(queue_count: usize) -> DeviceModel {
        let mut state = fixture_state();
        state.playback = Some(denon_core::HeosPlayback {
            queue_count,
            ..denon_core::HeosPlayback::default()
        });
        model_with(2, true, state)
    }

    fn listen_columns(layout: &[TabLayout]) -> Vec<Vec<SectionId>> {
        layout
            .iter()
            .find(|tab| tab.tab == DashboardTab::Listen)
            .expect("Listen tab")
            .columns
            .iter()
            .map(|column| ids(column))
            .collect()
    }

    /// The queue is a card of its own, below Now playing.
    #[test]
    fn the_queue_card_needs_a_heos_player() {
        assert!(
            tab(&fixture(), DashboardTab::Listen)
                .columns
                .iter()
                .flatten()
                .all(|section| section.id != SectionId::Queue)
        );
        let empty = with_heos_player(0);
        assert_eq!(
            listen_columns(&dashboard_layout(&empty))[1],
            [SectionId::NowPlaying, SectionId::Queue]
        );
        assert_eq!(
            card(&empty, DashboardTab::Listen, SectionId::Queue).items,
            [ItemId::Queue]
        );
    }

    #[test]
    fn the_queue_card_is_offered_in_the_parts_catalogue() {
        let keys = keys_of(&catalogue(&fixture()));
        assert!(keys.contains("section.queue"), "{keys:?}");
        assert!(keys.contains("item.queue"), "{keys:?}");
    }

    /// The card keeps the key of the folded list it replaces, so a stored hide still applies.
    #[test]
    fn a_hidden_queue_part_stays_hidden_in_the_card() {
        let mut customisation = crate::model::customisation::Customisation::default();
        customisation.hide(&CustomKey::Item(ItemId::Queue));
        let shown = crate::model::customisation::shown_layout(
            dashboard_layout(&with_heos_player(3)),
            Some(&customisation),
            false,
        );
        assert_eq!(listen_columns(&shown)[1], [SectionId::NowPlaying]);
    }

    #[test]
    fn a_home_copy_of_the_queue_still_shows_it() {
        let mut customisation = crate::model::customisation::Customisation::default();
        customisation.collect(&CustomKey::Item(ItemId::Queue));
        let home = crate::model::customisation::home_tab(
            &dashboard_layout(&with_heos_player(3)),
            Some(&customisation),
        )
        .expect("home");
        let queue = home
            .columns
            .iter()
            .flatten()
            .find(|section| section.id == SectionId::Queue)
            .expect("queue card on Home");
        assert_eq!(queue.items, [ItemId::Queue]);
    }

    #[test]
    fn stored_listen_columns_place_the_card_after_now_playing() {
        let mut customisation = crate::model::customisation::Customisation::default();
        customisation.columns.insert(
            CustomKey::Tab(DashboardTab::Listen).key(),
            vec![
                vec![
                    "section.signal_line".to_owned(),
                    "section.main_zone".to_owned(),
                ],
                vec![
                    "section.now_playing".to_owned(),
                    "section.listen_sound".to_owned(),
                ],
            ],
        );
        let shown = crate::model::customisation::shown_layout(
            dashboard_layout(&with_heos_player(3)),
            Some(&customisation),
            false,
        );
        assert_eq!(
            listen_columns(&shown)[1],
            [
                SectionId::NowPlaying,
                SectionId::Queue,
                SectionId::ListenSound
            ]
        );
    }

    #[test]
    fn the_sound_tab_items_for_the_fixture() {
        let sound = card(&fixture(), DashboardTab::Sound, SectionId::Sound);
        assert_eq!(
            sound.items,
            [
                ItemId::SoundMode,
                ItemId::DiracSlot,
                ItemId::DiracFilter,
                ItemId::ToneControl,
                ItemId::Bass,
                ItemId::Treble,
                ItemId::Subwoofer(1),
                ItemId::SubwooferMode,
                ItemId::Lfe,
            ]
        );
        assert_eq!(
            ids(&sound.subsections),
            [SectionId::Audyssey, SectionId::ChannelLevels]
        );
        assert_eq!(sound.subsections[0].items, [ItemId::AudysseyValues]);
        assert_eq!(
            sound.subsections[1].items,
            [
                ItemId::ChannelLevel(ChannelKey::Known(KnownChannel::FrontLeft)),
                ItemId::ChannelLevel(ChannelKey::Raw("XYZ".to_owned())),
            ]
        );
    }

    #[test]
    fn tone_control_off_drops_bass_and_treble() {
        let mut state = fixture_state();
        state.audio.tone_control = Some(false);
        let sound = card(
            &model_with(2, true, state),
            DashboardTab::Sound,
            SectionId::Sound,
        );
        assert!(!sound.items.contains(&ItemId::Bass));
        assert!(!sound.items.contains(&ItemId::Treble));
    }

    #[test]
    fn an_uncalibrated_audyssey_is_one_note() {
        let mut state = fixture_state();
        state.audio.audyssey_calibrated = Some(false);
        let sound = card(
            &model_with(2, true, state),
            DashboardTab::Sound,
            SectionId::Sound,
        );
        assert_eq!(sound.subsections[0].items, [ItemId::AudysseyNote]);
    }

    #[test]
    fn a_reported_sound_detail_is_an_item_unless_the_mode_does_not_offer_it() {
        let mut state = fixture_state();
        state.audio.sound_details = BTreeMap::from([
            (SoundDetailKind::BassSync, SoundDetail::BassSync(0)),
            (SoundDetailKind::GraphicEq, SoundDetail::GraphicEq(false)),
        ]);
        state.audio.sound_detail_availability =
            BTreeMap::from([(SoundDetailKind::GraphicEq, Availability::NotAvailable)]);
        let sound = card(
            &model_with(2, true, state),
            DashboardTab::Sound,
            SectionId::Sound,
        );
        let details = sound
            .subsections
            .iter()
            .find(|section| section.id == SectionId::SoundDetails)
            .expect("sound details");
        assert_eq!(
            details.items,
            [ItemId::SoundDetail(SoundDetailKind::BassSync)]
        );
    }

    #[test]
    fn without_dirac_there_is_no_dirac_row() {
        let sound = card(
            &model_with(2, false, fixture_state()),
            DashboardTab::Sound,
            SectionId::Sound,
        );
        assert!(!sound.items.contains(&ItemId::DiracSlot));
        assert!(!sound.items.contains(&ItemId::DiracFilter));
    }

    #[test]
    fn zone2_off_keeps_power_notice_and_settings() {
        let mut state = fixture_state();
        state.zone2.power = Some(false);
        let zone2 = card(
            &model_with(2, true, state),
            DashboardTab::Zone2,
            SectionId::Zone2,
        );
        assert_eq!(
            zone2.items,
            [
                ItemId::Power(Zone::Zone2),
                ItemId::ZoneOffNotice(Zone::Zone2),
                ItemId::Zone2Setting(Zone2Row::Bass),
                ItemId::Zone2Setting(Zone2Row::Treble),
            ]
        );
    }

    #[test]
    fn the_signal_tab_shows_known_chips_and_the_speaker_grids() {
        let mut state = fixture_state();
        state.signal.sample_rate = Some(NO_SAMPLE_RATE.to_owned());
        let signal = card(
            &model_with(2, true, state),
            DashboardTab::Signal,
            SectionId::Signal,
        );
        assert_eq!(
            signal.items,
            [
                ItemId::SignalChip(SignalValue::InputFormat),
                ItemId::SignalChip(SignalValue::ChannelLayout),
                ItemId::SignalChip(SignalValue::InputResolution),
                ItemId::SignalChip(SignalValue::OutputResolution),
            ]
        );
        assert_eq!(
            ids(&signal.subsections),
            [SectionId::InputSignal, SectionId::ActiveSpeakers]
        );
    }

    #[test]
    fn speaker_selection_is_left_out_without_height_speakers() {
        let item = ItemId::DeviceDetail(DeviceDetailKind::SpeakerSelection);
        let speaker = |label, index| ChannelCell {
            label,
            index,
            row: 0,
            column: 0,
            presence: ChannelPresence::Inactive,
        };
        let front_left = speaker("FL", 0);
        let front_wide = speaker("FWR", 11);
        let front_height = speaker("FHL", 12);
        let map = |active_speakers| {
            Some(SpeakerMap {
                input_signal: vec![front_height.clone()],
                active_speakers,
                skipped_entries: 0,
            })
        };
        let cases = [
            (None, SpeakerSelection::HeightAndFloor, true),
            (
                map(vec![front_left.clone(), front_wide.clone()]),
                SpeakerSelection::HeightAndFloor,
                false,
            ),
            (
                map(vec![front_left.clone(), front_wide]),
                SpeakerSelection::Floor,
                true,
            ),
            (
                map(vec![front_left, front_height.clone()]),
                SpeakerSelection::HeightAndFloor,
                true,
            ),
        ];
        for (speaker_map, selection, listed) in cases {
            let mut state = fixture_state();
            state.speaker_map = speaker_map.clone();
            state.device.details.insert(
                DeviceDetailKind::SpeakerSelection,
                DeviceDetail::SpeakerSelection(selection),
            );
            let model = model_with(2, true, state);
            let device = card(&model, DashboardTab::Device, SectionId::Device);
            assert_eq!(device.items.contains(&item), listed, "{speaker_map:?}");
        }
    }

    #[test]
    fn the_device_tab_lists_its_settings_and_chips() {
        let device = card(&fixture(), DashboardTab::Device, SectionId::Device);
        assert_eq!(
            device.items,
            [
                ItemId::Dimmer,
                ItemId::AutoStandby,
                ItemId::EcoChip,
                ItemId::Service(ServiceKind::AirPlay),
                ItemId::Service(ServiceKind::SpotifyConnect),
                ItemId::Service(ServiceKind::SetupLock),
                ItemId::Service(ServiceKind::MenuLock),
            ]
        );
    }

    /// Hiding a row on Listen must not take it off the Sound tab as well.
    #[test]
    fn no_item_appears_in_two_sections() {
        let mut keys: Vec<String> = Vec::new();
        for tab in dashboard_layout(&fixture()) {
            for section in tab.columns.iter().flatten() {
                collect_item_keys(section, &mut keys);
            }
        }
        let unique: HashSet<&String> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len(), "{keys:?}");
    }

    fn collect_item_keys(section: &Section, keys: &mut Vec<String>) {
        keys.extend(
            section
                .items
                .iter()
                .map(|item| CustomKey::Item(item.clone()).key()),
        );
        for subsection in &section.subsections {
            collect_item_keys(subsection, keys);
        }
    }

    /// The stored keys never change with a renamed Rust name: every key is pinned here.
    #[test]
    fn every_key_is_pinned() {
        let keys: Vec<String> = every_custom_key().iter().map(CustomKey::key).collect();
        let pinned: Vec<&str> = PINNED_KEYS.lines().collect();
        assert_eq!(keys, pinned);
    }

    const PINNED_KEYS: &str = include_str!("custom_keys.txt");

    /// A channel the program learns later keeps the key it was stored under as an unknown one.
    #[test]
    fn an_unknown_channel_keeps_its_key_once_known() {
        let raw = CustomKey::Item(ItemId::ChannelLevel(ChannelKey::Raw("TFL".to_owned())));
        let known = CustomKey::Item(ItemId::ChannelLevel(ChannelKey::Known(
            KnownChannel::TopFrontLeft,
        )));
        assert_eq!(raw.key(), known.key());
    }

    #[test]
    fn every_key_round_trips() {
        let raw = CustomKey::Item(ItemId::ChannelLevel(ChannelKey::Raw("XYZ".to_owned())));
        for custom_key in every_custom_key().into_iter().chain([raw]) {
            assert_eq!(
                CustomKey::from_key(&custom_key.key()),
                Some(custom_key.clone()),
                "{custom_key:?} as {:?}",
                custom_key.key()
            );
        }
    }

    #[test]
    fn keys_are_unique() {
        let keys = every_custom_key();
        let unique: HashSet<String> = keys.iter().map(CustomKey::key).collect();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn keys_do_not_follow_display_texts() {
        assert_eq!(CustomKey::Item(ItemId::SoundMode).key(), "item.sound_mode");
        assert_eq!(CustomKey::Tab(DashboardTab::Zone2).key(), "tab.zone2");
        assert_eq!(
            CustomKey::Item(ItemId::SignalChip(SignalValue::InputResolution)).key(),
            "item.signal_chip.input_resolution"
        );
        assert_eq!(
            CustomKey::Item(ItemId::ChannelLevel(ChannelKey::Known(
                KnownChannel::FrontLeft
            )))
            .key(),
            "item.channel_level.fl"
        );
        assert_eq!(
            CustomKey::Item(ItemId::Power(Zone::Zone2)).key(),
            "item.power.zone2"
        );
    }

    #[test]
    fn an_unknown_key_is_none() {
        assert_eq!(CustomKey::from_key("item.future_item"), None);
        assert_eq!(CustomKey::from_key(""), None);
    }

    #[test]
    fn every_sub_section_names_its_card() {
        for tab in dashboard_layout(&fixture()) {
            for card in tab.columns.iter().flatten() {
                for subsection in &card.subsections {
                    assert_eq!(
                        parent_card(subsection.id),
                        Some(card.id),
                        "{:?}",
                        subsection.id
                    );
                }
            }
        }
    }

    /// Every tab offers a right column; only Listen fills it by default.
    #[test]
    fn every_tab_has_two_columns() {
        for tab in dashboard_layout(&fixture()) {
            assert_eq!(tab.columns.len(), TAB_COLUMNS, "{:?}", tab.tab);
            let right_filled = !tab.columns[1].is_empty();
            assert_eq!(
                right_filled,
                tab.tab == DashboardTab::Listen,
                "{:?}",
                tab.tab
            );
        }
    }

    fn keys_of(layout: &[TabLayout]) -> std::collections::BTreeSet<String> {
        fn collect(section: &Section, keys: &mut std::collections::BTreeSet<String>) {
            keys.insert(CustomKey::Section(section.id).key());
            keys.extend(
                section
                    .items
                    .iter()
                    .map(|item| CustomKey::Item(item.clone()).key()),
            );
            for subsection in &section.subsections {
                collect(subsection, keys);
            }
        }
        let mut keys = std::collections::BTreeSet::new();
        for tab in layout {
            for section in tab.columns.iter().flatten() {
                collect(section, &mut keys);
            }
        }
        keys
    }

    fn is_notice(key: &str) -> bool {
        key.starts_with("item.zone_off_notice") || key == "item.audyssey_note"
    }

    /// The add parts panel lists everything the receiver can show.
    #[test]
    fn the_catalogue_holds_everything_ever_shown() {
        // Taken while everything that can switch off is off, so nothing is there by chance.
        let mut off = fixture_state();
        off.audio.tone_control = Some(false);
        off.zone2.power = Some(false);
        off.audio.audyssey_calibrated = Some(false);
        let catalogue = keys_of(&catalogue(&model_with(2, true, off)));
        let mut variants = Vec::new();
        for tone in [true, false] {
            for zone2 in [true, false] {
                for calibrated in [true, false] {
                    let mut state = fixture_state();
                    state.audio.tone_control = Some(tone);
                    state.zone2.power = Some(zone2);
                    state.audio.audyssey_calibrated = Some(calibrated);
                    variants.push(model_with(2, true, state));
                }
            }
        }
        for model in &variants {
            for key in keys_of(&dashboard_layout(model)) {
                assert!(is_notice(&key) || catalogue.contains(&key), "{key}");
            }
        }
    }

    #[test]
    fn the_catalogue_leaves_out_notices() {
        let mut state = fixture_state();
        state.zone2.power = Some(false);
        state.audio.audyssey_calibrated = Some(false);
        let keys = keys_of(&catalogue(&model_with(2, true, state)));
        assert!(keys.iter().all(|key| !is_notice(key)), "{keys:?}");
    }

    #[test]
    fn the_catalogue_lists_every_sound_detail() {
        let keys = keys_of(&catalogue(&fixture()));
        for kind in SoundDetailKind::ALL {
            let key = CustomKey::Item(ItemId::SoundDetail(kind)).key();
            assert!(keys.contains(&key), "{key}");
        }
    }

    #[test]
    fn a_single_zone_catalogue_has_no_zone_2() {
        let catalogue = catalogue(&model_with(1, true, fixture_state()));
        assert!(catalogue.iter().all(|tab| tab.tab != DashboardTab::Zone2));
        assert!(!keys_of(&catalogue).contains(&CustomKey::Item(ItemId::Zone2Line).key()));
    }

    /// The catalogue lists a card's parts in the card's usual order first.
    #[test]
    fn the_catalogue_keeps_the_usual_order() {
        let model = fixture();
        for wanted in [DashboardTab::Signal, DashboardTab::Device] {
            let now = tab(&model, wanted);
            let possible = catalogue(&model)
                .into_iter()
                .find(|layout| layout.tab == wanted)
                .expect("tab in the catalogue");
            let now_items = &now.columns[0][0].items;
            let possible_items = &possible.columns[0][0].items;
            assert_eq!(
                &possible_items[..now_items.len()],
                &now_items[..],
                "{wanted:?}"
            );
        }
    }

    /// Greyed out, a grid without a map would be an empty card; the catalogue still offers it.
    #[test]
    fn without_a_map_the_greyed_out_dashboard_has_no_empty_grids() {
        let mut state = fixture_state();
        state.speaker_map = None;
        let model = model_with(2, true, state);
        let grids = |layout: Vec<TabLayout>| {
            layout
                .iter()
                .flat_map(|tab| tab.columns.iter().flatten())
                .flat_map(|section| section.subsections.iter())
                .any(|section| section.id == SectionId::InputSignal)
        };
        assert!(!grids(layout_with_unavailable(&model)));
        assert!(grids(catalogue(&model)));
    }

    /// `fixture_state` after the receiver told every setting of its setup menu.
    fn state_with_every_setup_value() -> ReceiverState {
        let mut state = fixture_state();
        let on = || SetupValue::Single("ON".to_owned());
        state
            .setup_values
            .extend(SetupValueKind::ALL.map(|kind| (kind, on())));
        state
    }

    const SCOPES: [LayoutScope; 3] = [
        LayoutScope::Now,
        LayoutScope::Possible,
        LayoutScope::NowAndPossible,
    ];

    fn setup_values_in(layout: &[TabLayout]) -> Vec<SetupValueKind> {
        fn collect(section: &Section, kinds: &mut Vec<SetupValueKind>) {
            kinds.extend(section.items.iter().filter_map(|item| match item {
                ItemId::SetupValue(kind) => Some(*kind),
                _ => None,
            }));
            for subsection in &section.subsections {
                collect(subsection, kinds);
            }
        }
        let mut kinds = Vec::new();
        for section in layout.iter().flat_map(|tab| tab.columns.iter().flatten()) {
            collect(section, &mut kinds);
        }
        kinds
    }

    /// Every setting is found once: on one card, or in one of the two setup windows.
    #[test]
    fn every_setup_value_has_exactly_one_place() {
        let model = model_with(2, true, state_with_every_setup_value());
        for scope in SCOPES {
            let mut placed = setup_values_in(&dashboard_layout_in(&model, scope));
            placed.extend(speaker_values());
            placed.extend([
                SetupValueKind::AnalogVideoInputs,
                // Shown as the value of Video Select.
                SetupValueKind::VideoSelectSource,
                // Decide whether Video Select can be changed, and to what.
                SetupValueKind::VideoSelectInputs,
                SetupValueKind::VideoSelectOffer,
                // Belong to the graphic EQ, without a row of their own.
                SetupValueKind::EqualizerCurveOfAll,
                SetupValueKind::EqualizerCurvesOfEach,
            ]);
            // In the window of the HDMI diagnostics.
            placed.extend(HdmiList::ALL.map(HdmiList::kind));
            placed.sort();
            assert_eq!(placed, SetupValueKind::ALL, "{scope:?}");
        }
    }

    /// A setting this model never told is neither greyed out nor offered, and leaves no empty
    /// card.
    #[test]
    fn a_setup_value_never_told_is_in_no_layout() {
        let model = fixture();
        for scope in SCOPES {
            let layout = dashboard_layout_in(&model, scope);
            assert_eq!(setup_values_in(&layout), [], "{scope:?}");
            let cards = layout.iter().flat_map(|tab| tab.columns.iter().flatten());
            for card in cards {
                assert!(
                    !matches!(
                        card.id,
                        SectionId::VolumeSettings
                            | SectionId::OnScreenDisplay
                            | SectionId::HdmiControl
                    ),
                    "{scope:?} {:?}",
                    card.id
                );
            }
        }
    }

    #[test]
    fn the_setup_values_stand_below_the_parts_they_belong_to() {
        let model = model_with(2, true, state_with_every_setup_value());
        let left = |wanted| ids(&tab(&model, wanted).columns[LEFT_COLUMN]);
        assert_eq!(
            left(DashboardTab::Signal),
            [SectionId::Signal, SectionId::Hdmi, SectionId::HdmiControl]
        );
        assert_eq!(
            left(DashboardTab::Device),
            [
                SectionId::Device,
                SectionId::VolumeSettings,
                SectionId::OnScreenDisplay
            ]
        );
        let zone2 = card(&model, DashboardTab::Zone2, SectionId::Zone2).items;
        assert_eq!(
            zone2[zone2.len() - setup_values::ZONE2_KINDS.len()..],
            setup_values::ZONE2_KINDS.map(ItemId::SetupValue)
        );
    }

    #[test]
    fn the_hdmi_control_card_starts_with_what_can_be_changed() {
        use SetupValueKind as Kind;
        let changeable = [
            Kind::HdmiControl,
            Kind::TvAudioSwitching,
            Kind::HdmiPowerOffControl,
            Kind::HdmiPowerSaving,
        ];
        for (control, rows) in [("ON", changeable.len()), ("OFF", 1)] {
            let mut state = state_with_every_setup_value();
            let told = SetupValue::Single(control.to_owned());
            state.setup_values.insert(Kind::HdmiControl, told);
            let model = model_with(2, true, state);
            let items = card(&model, DashboardTab::Signal, SectionId::HdmiControl).items;
            assert_eq!(items[..4], changeable.map(ItemId::SetupValue));
            let (first, rest) = items.split_at(rows);
            assert!(first.iter().all(|item| !is_chip(&model, item)), "{control}");
            assert!(rest.iter().all(|item| is_chip(&model, item)), "{control}");
        }
    }

    /// What can be changed stands before what is only shown, as for the other settings.
    #[test]
    fn settable_setup_values_stand_before_the_shown_ones() {
        let mut state = state_with_every_setup_value();
        // A fixed volume takes the choices of zone 2's limit and power-on volume away.
        let variable = SetupValue::Single("VAR".to_owned());
        let level = SetupValueKind::Zone2VolumeLevel;
        state.setup_values.insert(level, variable);
        let model = model_with(2, true, state);
        for (tab, section) in [
            (DashboardTab::Zone2, SectionId::Zone2),
            (DashboardTab::Device, SectionId::Device),
            (DashboardTab::Device, SectionId::VolumeSettings),
            (DashboardTab::Device, SectionId::OnScreenDisplay),
        ] {
            let items = card(&model, tab, section).items;
            let is_shown_only = |item: &&ItemId| is_chip(&model, item);
            let rows = items.iter().take_while(|item| !is_shown_only(item)).count();
            let (rows, chips) = items.split_at(rows);
            let settable = rows
                .iter()
                .any(|item| matches!(item, ItemId::SetupValue(_)));
            assert!(settable, "{section:?}: {rows:?}");
            assert!(chips.iter().all(|item| is_chip(&model, item)), "{chips:?}");
        }
        let device = card(&model, DashboardTab::Device, SectionId::Device).items;
        assert_eq!(
            device[..3],
            [
                ItemId::Dimmer,
                ItemId::AutoStandby,
                ItemId::SetupValue(SetupValueKind::MenuLanguage)
            ]
        );
    }

    /// Arranged while these settings were only shown; their keys are the same.
    #[test]
    fn a_saved_order_of_the_setup_values_is_kept() {
        use SetupValueKind as Kind;
        let saved = [
            Kind::VolumeScale,
            Kind::VolumeLimit,
            Kind::PowerOnVolume,
            Kind::MuteLevel,
        ]
        .map(ItemId::SetupValue);
        let mut customisation = crate::model::customisation::Customisation::default();
        customisation.order.insert(
            CustomKey::Section(SectionId::VolumeSettings).key(),
            saved
                .iter()
                .map(|item| CustomKey::Item(item.clone()).key())
                .collect(),
        );
        let shown = crate::model::customisation::shown_layout(
            dashboard_layout(&model_with(2, true, state_with_every_setup_value())),
            Some(&customisation),
            false,
        );
        let volume = shown
            .iter()
            .flat_map(|tab| tab.columns.iter().flatten())
            .find(|section| section.id == SectionId::VolumeSettings)
            .expect("volume card");
        assert_eq!(volume.items, saved);
    }

    /// A layout arranged before these settings existed keeps its order; they stand at their
    /// usual place.
    #[test]
    fn a_stored_layout_without_the_setup_values_shows_them_at_their_place() {
        let mut customisation = crate::model::customisation::Customisation::default();
        customisation.hide(&CustomKey::Item(ItemId::EcoChip));
        customisation.order.insert(
            CustomKey::Section(SectionId::Device).key(),
            vec![
                CustomKey::Item(ItemId::AutoStandby).key(),
                CustomKey::Item(ItemId::Dimmer).key(),
            ],
        );
        customisation.columns.insert(
            CustomKey::Tab(DashboardTab::Device).key(),
            vec![
                Vec::new(),
                vec![CustomKey::Section(SectionId::Device).key()],
            ],
        );
        let shown = crate::model::customisation::shown_layout(
            dashboard_layout(&model_with(2, true, state_with_every_setup_value())),
            Some(&customisation),
            false,
        );
        let device_tab = shown
            .iter()
            .find(|layout| layout.tab == DashboardTab::Device)
            .expect("device tab");
        let mut cards: Vec<&Section> = device_tab.columns.iter().flatten().collect();
        cards.sort_by_key(|card| card.id);
        let device = cards[0];
        let place = |item: ItemId| device.items.iter().position(|shown| *shown == item);
        assert!(place(ItemId::AutoStandby) < place(ItemId::Dimmer));
        assert!(!device.items.contains(&ItemId::EcoChip));
        let told = setup_values_in(&shown);
        for kind in dashboard_setup_values() {
            assert!(told.contains(&kind), "{kind:?}");
        }
        assert_eq!(
            cards.iter().map(|card| card.id).collect::<Vec<_>>(),
            [
                SectionId::Device,
                SectionId::VolumeSettings,
                SectionId::OnScreenDisplay
            ]
        );
    }

    /// Auto Lip Sync keeps its place behind a delay the sound mode does not offer.
    #[test]
    fn the_sound_setup_values_follow_the_detail_they_belong_to() {
        use SoundDetailKind::{AudioDelay, BassSync, GraphicEq, Restorer};
        let mut state = state_with_every_setup_value();
        state.audio.sound_details = BTreeMap::from([
            (AudioDelay, SoundDetail::AudioDelay(0)),
            (BassSync, SoundDetail::BassSync(0)),
            (GraphicEq, SoundDetail::GraphicEq(false)),
            (Restorer, SoundDetail::Restorer(denon_core::Intensity::Off)),
        ]);
        state.audio.sound_detail_availability =
            BTreeMap::from([(AudioDelay, Availability::NotAvailable)]);
        let sound = card(
            &model_with(2, true, state),
            DashboardTab::Sound,
            SectionId::Sound,
        );
        let details = sound
            .subsections
            .iter()
            .find(|section| section.id == SectionId::SoundDetails)
            .expect("sound details");
        assert_eq!(
            details.items,
            [
                ItemId::SetupValue(SetupValueKind::AutoLipSync),
                ItemId::SoundDetail(BassSync),
                ItemId::SoundDetail(GraphicEq),
                ItemId::SetupValue(SetupValueKind::EqualizerSpeakers),
                ItemId::SoundDetail(Restorer),
            ]
        );
    }

    /// A detail that stops being offered keeps its place greyed out instead of moving to the end.
    #[test]
    fn greyed_out_sound_details_keep_their_place() {
        let mut state = fixture_state();
        state.audio.sound_details = BTreeMap::from([
            (SoundDetailKind::BassSync, SoundDetail::BassSync(0)),
            (SoundDetailKind::GraphicEq, SoundDetail::GraphicEq(false)),
        ]);
        state.audio.sound_detail_availability =
            BTreeMap::from([(SoundDetailKind::BassSync, Availability::NotAvailable)]);
        let lip_sync = SetupValue::Single("ON".to_owned());
        state
            .setup_values
            .insert(SetupValueKind::AutoLipSync, lip_sync);
        let model = model_with(2, true, state);
        let details = layout_with_unavailable(&model)
            .into_iter()
            .flat_map(|tab| tab.columns.into_iter().flatten())
            .flat_map(|section| section.subsections)
            .find(|section| section.id == SectionId::SoundDetails)
            .expect("sound details")
            .items;
        let mut expected = SoundDetailKind::ALL.map(ItemId::SoundDetail).to_vec();
        let after_delay = expected
            .iter()
            .position(|item| *item == ItemId::SoundDetail(SoundDetailKind::AudioDelay))
            .expect("audio delay")
            + 1;
        expected.insert(after_delay, ItemId::SetupValue(SetupValueKind::AutoLipSync));
        assert_eq!(details, expected);
    }
}

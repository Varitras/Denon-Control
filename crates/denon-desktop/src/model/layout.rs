//! The dashboard as data: every tab, section and item has a fixed identity, so what is shown can
//! be filtered, ordered and moved in the model while the UI only draws.

use denon_core::{DeviceDetailKind, KnownChannel, SoundDetailKind, Zone};

use super::dashboard::DashboardTab;
use super::device::DeviceModel;

/// Subwoofer level rows: the receiver reports up to four subwoofers (`SW` to `SW4`).
const SUBWOOFER_NUMBERS: std::ops::RangeInclusive<u8> = 1..=4;
const KEY_SEPARATOR: char = '.';
const TAB_PREFIX: &str = "tab";
const SECTION_PREFIX: &str = "section";
const ITEM_PREFIX: &str = "item";
const RAW_CHANNEL_PREFIX: &str = "raw";
/// The key name `item_key` gives `ItemId::ChannelLevel`.
const CHANNEL_LEVEL_NAME: &str = "channel_level";

const TABS: [DashboardTab; 5] = [
    DashboardTab::Listen,
    DashboardTab::Sound,
    DashboardTab::Signal,
    DashboardTab::Zone2,
    DashboardTab::Device,
];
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
    NowPlayingInfo,
    MusicSource,
    Playback,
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
}

/// A card or a sub-section inside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SectionId {
    SignalLine,
    MainZone,
    Zone2,
    ListenSound,
    NowPlaying,
    Sound,
    Audyssey,
    SoundDetails,
    ChannelLevels,
    Signal,
    InputSignal,
    ActiveSpeakers,
    Device,
}

impl SectionId {
    pub const ALL: [Self; 13] = [
        Self::SignalLine,
        Self::MainZone,
        Self::Zone2,
        Self::ListenSound,
        Self::NowPlaying,
        Self::Sound,
        Self::Audyssey,
        Self::SoundDetails,
        Self::ChannelLevels,
        Self::Signal,
        Self::InputSignal,
        Self::ActiveSpeakers,
        Self::Device,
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

    pub fn from_key(key: &str) -> Option<CustomKey> {
        let (prefix, rest) = key.split_once(KEY_SEPARATOR)?;
        match prefix {
            TAB_PREFIX => TABS
                .into_iter()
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

fn item_from_key(rest: &str) -> Option<ItemId> {
    let raw_channel = joined(CHANNEL_LEVEL_NAME, RAW_CHANNEL_PREFIX);
    if let Some(token) = rest
        .strip_prefix(raw_channel.as_str())
        .and_then(|after| after.strip_prefix(KEY_SEPARATOR))
    {
        return Some(ItemId::ChannelLevel(ChannelKey::Raw(token.to_owned())));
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
        ItemId::ChannelLevel(ChannelKey::Known(channel)) => Some(channel.token().to_lowercase()),
        ItemId::ChannelLevel(ChannelKey::Raw(token)) => Some(joined(RAW_CHANNEL_PREFIX, token)),
        ItemId::SignalChip(value) => Some(snake_case(value)),
        ItemId::DeviceDetail(kind) => Some(snake_case(kind)),
        ItemId::Zone2Setting(kind) => Some(snake_case(kind)),
        ItemId::Service(kind) => Some(snake_case(kind)),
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

/// One tab: columns of cards (Listen has two, the others one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabLayout {
    pub tab: DashboardTab,
    pub columns: Vec<Vec<Section>>,
}

/// The tabs, sections and items that apply to `model` now.
pub fn dashboard_layout(_model: &DeviceModel) -> Vec<TabLayout> {
    Vec::new()
}

/// Every item with a closed set of identities; raw channels are open and not listed.
pub fn every_item() -> Vec<ItemId> {
    let mut items = vec![
        ItemId::SignalLine,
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
        ItemId::NowPlayingInfo,
        ItemId::MusicSource,
        ItemId::Playback,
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
    items
}

/// Every tab, section and closed item key.
pub fn every_custom_key() -> Vec<CustomKey> {
    TABS.map(CustomKey::Tab)
        .into_iter()
        .chain(SectionId::ALL.map(CustomKey::Section))
        .chain(every_item().into_iter().map(CustomKey::Item))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    use std::collections::BTreeMap;

    use denon_core::{
        Availability, Capabilities, Channel, ChannelLevel, ConnectionState, DiracSlotState,
        NO_SAMPLE_RATE, ReceiverState, Snapshot, SoundDetail, SpeakerMap,
    };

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
        state.audio.dirac_slots = BTreeMap::from([(1, DiracSlotState::default())]);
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
        let columns: Vec<Vec<SectionId>> = listen.columns.iter().map(|c| ids(c)).collect();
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
            [ItemId::SoundMode, ItemId::DiracSlot]
        );
        assert_eq!(
            card(&fixture(), DashboardTab::Listen, SectionId::NowPlaying).items,
            [ItemId::Library]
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
                ItemId::Zone2Setting(Zone2Row::FrontLeft),
                ItemId::Zone2Setting(Zone2Row::FrontRight),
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
}

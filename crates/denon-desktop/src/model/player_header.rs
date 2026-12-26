//! The strip of the "with header" layout: which form it takes, which parts of the tabs it stands
//! in for, and what it writes. The parts have their one owner here: drawing, moving and adding
//! parts ask [`HeaderStrip`], so none of them works on a row that is not on screen.

use std::collections::BTreeMap;

use denon_core::{NowPlaying, Zone, is_heos_source};

use super::auto_columns::{ColumnLimits, STACK_BELOW_WIDTH};
use super::cover::CoverColour;
use super::device::{DeviceModel, menu_sound_mode_text, sound_mode_text};
use super::layout::{ItemId, Section, TabLayout};
use crate::appearance::{Appearance, Rgb};
use crate::text::{Language, Text, tr};

/// Below this height the strip is one row, or the tabs would have no room.
const LOW_BELOW_HEIGHT: f32 = 420.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderForm {
    /// Cover, title and playback at the left, the volume at the right.
    Wide,
    /// A small cover, the volume below.
    Narrow,
    /// One row without a cover.
    Low,
}

impl HeaderForm {
    /// The form for the room the window has inside.
    pub fn for_window(width: f32, height: f32) -> Self {
        if height < LOW_BELOW_HEIGHT {
            return Self::Low;
        }
        if width < STACK_BELOW_WIDTH {
            return Self::Narrow;
        }
        Self::Wide
    }
}

/// The strip above the tabs and what it shows; absent in the classic layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeaderStrip {
    #[default]
    Absent,
    Shown {
        form: HeaderForm,
        /// The incoming signal takes the place of the playback buttons.
        shows_signal: bool,
    },
}

impl HeaderStrip {
    pub fn of(appearance: &Appearance, model: &DeviceModel, width: f32, height: f32) -> Self {
        if !appearance.has_player_header() {
            return Self::Absent;
        }
        let form = HeaderForm::for_window(width, height);
        let on_heos = is_heos_source(model.state.main.source.as_ref());
        Self::Shown {
            form,
            shows_signal: form != HeaderForm::Low && !on_heos,
        }
    }

    pub fn is_shown(self) -> bool {
        self != Self::Absent
    }

    pub fn is_low(self) -> bool {
        let low = HeaderForm::Low;
        matches!(self, Self::Shown { form, .. } if form == low)
    }

    pub fn column_limits(self) -> ColumnLimits {
        if self.is_shown() {
            ColumnLimits::PLAYER_HEADER
        } else {
            ColumnLimits::CLASSIC
        }
    }

    /// Whether the strip shows `item` with everything the item's row does, so the tabs leave the
    /// row out. No wildcard: a new part needs a decision.
    pub fn holds(self, item: &ItemId) -> bool {
        let Self::Shown { form, shows_signal } = self else {
            return false;
        };
        let has_room = form != HeaderForm::Low;
        match item {
            ItemId::Power(zone) | ItemId::Mute(zone) => *zone == Zone::Main,
            // The low strip has no room for the step buttons.
            ItemId::Volume(zone) => *zone == Zone::Main && has_room,
            ItemId::Cover
            | ItemId::Song
            | ItemId::Artist
            | ItemId::Album
            | ItemId::Station
            | ItemId::MusicSource
            | ItemId::PlaybackButtons
            | ItemId::Position
            | ItemId::Library => has_room,
            ItemId::SignalLine => shows_signal,
            ItemId::ListenSoundMode
            | ItemId::ListenDiracSlot
            | ItemId::ZoneOffNotice(_)
            | ItemId::Source(_)
            | ItemId::QuickSelect(_)
            | ItemId::Sleep(_)
            | ItemId::Zone2Line
            | ItemId::SoundMode
            | ItemId::DiracSlot
            | ItemId::DiracFilter
            | ItemId::ToneControl
            | ItemId::Bass
            | ItemId::Treble
            | ItemId::Subwoofer(_)
            | ItemId::SubwooferMode
            | ItemId::Lfe
            | ItemId::AudysseyValues
            | ItemId::AudysseyNote
            | ItemId::SoundDetail(_)
            | ItemId::ChannelLevel(_)
            | ItemId::Queue
            | ItemId::SignalChip(_)
            | ItemId::DeviceDetail(_)
            | ItemId::InputSignalGrid
            | ItemId::ActiveSpeakersGrid
            | ItemId::Zone2Setting(_)
            | ItemId::Dimmer
            | ItemId::AutoStandby
            | ItemId::EcoChip
            | ItemId::Service(_)
            | ItemId::HdmiTelevision
            | ItemId::HdmiSignal(_)
            | ItemId::HdmiSetting(_)
            | ItemId::HdmiDiagnostics
            | ItemId::SetupValue(_) => false,
        }
    }

    /// The tabs without the parts the strip holds. A card this empties goes, and so does a tab; a
    /// tab that was empty before stays, as in the classic layout.
    pub fn without_parts(self, tabs: Vec<TabLayout>) -> Vec<TabLayout> {
        if !self.is_shown() {
            return tabs;
        }
        tabs.into_iter()
            .filter_map(|tab| {
                let had_cards = has_cards(&tab);
                let left = TabLayout {
                    tab: tab.tab,
                    columns: tab
                        .columns
                        .into_iter()
                        .map(|column| self.without_parts_in(column))
                        .collect(),
                };
                (!had_cards || has_cards(&left)).then_some(left)
            })
            .collect()
    }

    fn without_parts_in(self, sections: Vec<Section>) -> Vec<Section> {
        sections
            .into_iter()
            .map(|mut section| {
                section.items.retain(|item| !self.holds(item));
                section.subsections = self.without_parts_in(section.subsections);
                section
            })
            .filter(Section::has_content)
            .collect()
    }
}

fn has_cards(tab: &TabLayout) -> bool {
    tab.columns.iter().any(|column| !column.is_empty())
}

/// What HEOS plays, while its source is the one heard.
pub fn playing_media(model: &DeviceModel) -> Option<&NowPlaying> {
    let on_heos = is_heos_source(model.state.main.source.as_ref());
    model.state.media.as_ref().filter(|_| on_heos)
}

/// While HEOS is heard but names no title, between two songs or after stop, the next title is
/// awaited like a cover on its way.
fn cover_colour(model: &DeviceModel) -> CoverColour {
    if !is_heos_source(model.state.main.source.as_ref()) {
        return CoverColour::Known(None);
    }
    let Some(media) = &model.state.media else {
        return CoverColour::Awaited;
    };
    let has_title = filled(&media.song).or(filled(&media.station)).is_some();
    match filled(&media.image_url) {
        Some(url) => model.covers.colour(&url),
        None if has_title => CoverColour::Known(None),
        None => CoverColour::Awaited,
    }
}

fn filled(text: &Option<String>) -> Option<String> {
    text.clone().filter(|text| !text.is_empty())
}

/// The accent each receiver's covers gave last. While the next title or its cover is awaited the
/// last one stays: the window would turn blue for a moment at every title.
#[derive(Debug, Default)]
pub struct CoverAccents {
    by_receiver: BTreeMap<String, Option<Rgb>>,
}

impl CoverAccents {
    /// Takes over what the covers of `devices` tell now; a receiver that is gone is forgotten.
    pub fn follow(&mut self, devices: &[DeviceModel]) {
        self.by_receiver
            .retain(|name, _| devices.iter().any(|model| model.name == *name));
        for model in devices {
            let CoverColour::Known(accent) = cover_colour(model) else {
                continue;
            };
            match self.by_receiver.get_mut(&model.name) {
                Some(known) => *known = accent,
                None => {
                    self.by_receiver.insert(model.name.clone(), accent);
                }
            }
        }
    }

    pub fn of(&self, model: &DeviceModel) -> Option<Rgb> {
        self.by_receiver.get(&model.name).copied().flatten()
    }
}

/// The words of the strip; an empty line has nothing to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeaderWords {
    /// The song, else the station, else the source; `None` while the source is not known.
    pub title: Option<String>,
    /// Artist and album, or how a source without HEOS is heard.
    pub details: String,
    /// The station and the music service the title comes from.
    pub origin: String,
}

const WORDS_SEPARATOR: &str = ", ";

fn joined(words: impl IntoIterator<Item = Option<String>>) -> String {
    let words: Vec<String> = words
        .into_iter()
        .flatten()
        .filter(|word| !word.is_empty())
        .collect();
    words.join(WORDS_SEPARATOR)
}

impl HeaderWords {
    pub fn of(model: &DeviceModel, language: Language) -> Self {
        let source = model.state.main.source.as_ref();
        let source_name = source.map(|source| model.source_name(&source.to_string()));
        if !is_heos_source(source) {
            let modes = [sound_mode(model, language), dirac_slot(model)];
            return Self {
                title: source_name,
                details: joined(modes),
                origin: String::new(),
            };
        }
        let Some(media) = playing_media(model) else {
            return Self {
                title: source_name,
                ..Self::default()
            };
        };
        let (song, station) = (filled(&media.song), filled(&media.station));
        let named_below = station.clone().filter(|_| song.is_some());
        Self {
            title: song.or(station).or(source_name),
            details: joined([media.artist.clone(), media.album.clone()]),
            origin: joined([named_below, music_service(media)]),
        }
    }
}

/// The music service's name, or its number while HEOS has not named it.
pub fn music_service(media: &NowPlaying) -> Option<String> {
    media
        .source_name
        .clone()
        .or_else(|| media.source_id.map(|identifier| identifier.to_string()))
}

/// The sound mode in the words its row uses.
fn sound_mode(model: &DeviceModel, language: Language) -> Option<String> {
    let audio = &model.state.audio;
    let reported = audio.sound_mode.as_ref();
    let menu = audio.sound_mode_menu.as_ref();
    match menu.filter(|menu| !menu.entries.is_empty()) {
        Some(menu) => menu_sound_mode_text(language, menu, reported),
        None => reported.map(|mode| sound_mode_text(language, mode)),
    }
}

fn dirac_slot(model: &DeviceModel) -> Option<String> {
    let slot = model.state.audio.dirac_active_slot.flatten()?;
    Some(format!("Dirac {}", model.dirac_slot_name(slot)))
}

/// `part` of the main zone as the strip's control is called: zone 2's own controls can stand
/// below with the plain names.
pub fn main_zone_control(language: Language, part: Text) -> String {
    format!("{}: {}", tr(language, Text::MainZone), tr(language, part))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use denon_core::{
        ConnectionState, DiracSlotState, HeosPlayback, KnownSoundMode, PlayState, Progress,
        ReceiverState, Snapshot, SoundMode, Source, SourceInfo, SpeakerMap,
    };

    use super::*;
    use crate::appearance::DashboardLayout;
    use crate::cover_image::CoverImage;
    use crate::model::auto_columns::spread_if;
    use crate::model::customisation::{Customisation, shown_layout};
    use crate::model::dashboard::DashboardTab;
    use crate::model::layout::{
        CustomKey, SectionId, catalogue, dashboard_layout, every_item, layout_with_unavailable,
        own_rows,
    };
    use crate::model::order::{
        Container, Placement, ShownTab, Step, accepts_column, can_change_column, can_move,
        move_part, place_part, to_other_column,
    };
    use crate::model::wide_moves::WideTab;

    const FORMS: [HeaderForm; 3] = [HeaderForm::Wide, HeaderForm::Narrow, HeaderForm::Low];

    fn strip(form: HeaderForm, shows_signal: bool) -> HeaderStrip {
        HeaderStrip::Shown { form, shows_signal }
    }

    fn model(source: &str, media: Option<NowPlaying>) -> DeviceModel {
        let mut state = ReceiverState {
            media,
            ..ReceiverState::default()
        };
        let named = SourceInfo {
            name: Some("Blu-ray".to_owned()),
            ..SourceInfo::default()
        };
        state.sources.insert("BD".to_owned(), named);
        state.main.source = Some(Source::from_token(source));
        state.signal.input_format = Some("PCM".to_owned());
        state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        state.audio.dirac_active_slot = Some(Some(1));
        let slot = DiracSlotState {
            name: Some("Movie".to_owned()),
            ..DiracSlotState::default()
        };
        state.audio.dirac_slots.insert(1, slot);
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: None,
                speaker_map_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        )
    }

    fn media() -> NowPlaying {
        NowPlaying {
            song: Some("Song".to_owned()),
            artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            station: Some("Station".to_owned()),
            source_name: Some("Service".to_owned()),
            image_url: Some("http://covers.test/1.jpg".to_owned()),
            ..NowPlaying::default()
        }
    }

    fn playing() -> DeviceModel {
        let mut model = model("NET", Some(media()));
        model.state.playback = Some(HeosPlayback {
            state: PlayState::Play,
            progress: Some(Progress {
                position: Duration::from_secs(1),
                duration: None,
            }),
            ..HeosPlayback::default()
        });
        model
    }

    fn keys(tab: &TabLayout) -> Vec<String> {
        fn walk(section: &Section, keys: &mut Vec<String>) {
            keys.push(CustomKey::Section(section.id).key());
            let rows = section.items.iter().cloned().map(CustomKey::Item);
            keys.extend(rows.map(|row| row.key()));
            for subsection in &section.subsections {
                walk(subsection, keys);
            }
        }
        let mut keys = Vec::new();
        for card in tab.columns.iter().flatten() {
            walk(card, &mut keys);
        }
        keys
    }

    #[test]
    fn the_room_in_the_window_chooses_the_form() {
        for (width, height, form) in [
            (1184.0, 780.0, HeaderForm::Wide),
            (900.0, 420.0, HeaderForm::Wide),
            (899.0, 480.0, HeaderForm::Narrow),
            (411.0, 320.0, HeaderForm::Low),
            (1184.0, 419.0, HeaderForm::Low),
        ] {
            assert_eq!(
                HeaderForm::for_window(width, height),
                form,
                "{width} {height}"
            );
        }
    }

    #[test]
    fn only_the_header_layout_has_the_strip() {
        let mut looks = Appearance::classic();
        let blu_ray = model("BD", None);
        let of = |looks: &Appearance, model| HeaderStrip::of(looks, model, 1184.0, 780.0);
        assert_eq!(of(&looks, &blu_ray), HeaderStrip::Absent);
        looks.layout = DashboardLayout::PlayerHeader;
        assert_eq!(of(&looks, &blu_ray), strip(HeaderForm::Wide, true));
        assert_eq!(of(&looks, &playing()), strip(HeaderForm::Wide, false));
        let low = HeaderStrip::of(&looks, &blu_ray, 1184.0, 320.0);
        assert_eq!(low, strip(HeaderForm::Low, false));
    }

    /// Every part the program knows: a row may only be left out where the strip does its work.
    #[test]
    fn the_strip_holds_exactly_these_parts() {
        let held = |strip: HeaderStrip| -> Vec<String> {
            let items = every_item().into_iter().filter(|item| strip.holds(item));
            let mut keys: Vec<String> = items.map(|item| CustomKey::Item(item).key()).collect();
            keys.sort();
            keys
        };
        let full = [
            "item.album",
            "item.artist",
            "item.cover",
            "item.library",
            "item.music_source",
            "item.mute.main",
            "item.playback_buttons",
            "item.position",
            "item.power.main",
            "item.song",
            "item.station",
            "item.volume.main",
        ];
        for form in [HeaderForm::Wide, HeaderForm::Narrow] {
            assert_eq!(held(strip(form, false)), full, "{form:?}");
            let mut with_signal: Vec<&str> = full.to_vec();
            with_signal.insert(9, "item.signal_line");
            assert_eq!(held(strip(form, true)), with_signal, "{form:?}");
        }
        assert_eq!(
            held(strip(HeaderForm::Low, false)),
            ["item.mute.main", "item.power.main"]
        );
        assert!(held(HeaderStrip::Absent).is_empty());
    }

    /// On every tab, in every form, for what applies now and for all a receiver can show.
    #[test]
    fn the_tabs_lose_the_strips_parts_and_the_cards_left_empty() {
        for model in [playing(), model("BD", None)] {
            for form in FORMS {
                for shows_signal in [true, false] {
                    let strip = strip(form, shows_signal);
                    for tabs in [
                        shown_layout(dashboard_layout(&model), None, false),
                        layout_with_unavailable(&model),
                        catalogue(&model),
                    ] {
                        check_filter(strip, tabs);
                    }
                }
            }
        }
    }

    fn check_filter(strip: HeaderStrip, tabs: Vec<TabLayout>) {
        let held: Vec<String> = every_item()
            .into_iter()
            .filter(|item| strip.holds(item))
            .map(|item| CustomKey::Item(item).key())
            .collect();
        let is_row = |key: &String| key.starts_with("item.");
        let left = strip.without_parts(tabs.clone());
        for tab in &tabs {
            let wanted: Vec<String> = keys(tab)
                .into_iter()
                .filter(|key| is_row(key) && !held.contains(key))
                .collect();
            let found = left.iter().find(|candidate| candidate.tab == tab.tab);
            let found_keys = found.map(keys).unwrap_or_default();
            let rows: Vec<String> = found_keys.into_iter().filter(is_row).collect();
            assert_eq!(rows, wanted, "{strip:?} {:?}", tab.tab);
            for card in found.iter().flat_map(|tab| tab.columns.iter().flatten()) {
                assert!(card.has_content(), "{strip:?} {:?}", card.id);
                assert!(card.subsections.iter().all(Section::has_content));
            }
        }
    }

    #[test]
    fn listen_keeps_its_other_cards() {
        let strip = strip(HeaderForm::Wide, false);
        let tabs = strip.without_parts(dashboard_layout(&playing()));
        let listen = tabs.iter().find(|tab| tab.tab == DashboardTab::Listen);
        let cards: Vec<Vec<SectionId>> = listen
            .expect("Listen")
            .columns
            .iter()
            .map(|column| column.iter().map(|card| card.id).collect())
            .collect();
        assert_eq!(
            cards,
            [
                vec![
                    SectionId::SignalLine,
                    SectionId::MainZone,
                    SectionId::ListenSound
                ],
                vec![SectionId::Queue]
            ]
        );
    }

    /// Home with nothing but the volume stood as a tab without a card.
    #[test]
    fn a_tab_the_strip_empties_is_left_out() {
        let volume = CustomKey::Item(ItemId::Volume(Zone::Main));
        let only_volume = Customisation {
            collected: Some([volume.key()].into()),
            ..Customisation::default()
        };
        let model = model("BD", None);
        let tabs = shown_layout(dashboard_layout(&model), Some(&only_volume), false);
        assert_eq!(tabs[0].tab, DashboardTab::Home);
        let left = strip(HeaderForm::Wide, true).without_parts(tabs.clone());
        assert!(left.iter().all(|tab| tab.tab != DashboardTab::Home));
        assert_eq!(left.len(), tabs.len() - 1);
        assert_eq!(HeaderStrip::Absent.without_parts(tabs.clone()), tabs);
        let empty = vec![TabLayout {
            tab: DashboardTab::Signal,
            columns: vec![Vec::new()],
        }];
        let kept = strip(HeaderForm::Wide, true).without_parts(empty.clone());
        assert_eq!(kept, empty, "empty by itself");
    }

    const RED: Rgb = Rgb([200, 0, 0]);
    const GREEN: Rgb = Rgb([0, 200, 0]);

    fn plays(model: &mut DeviceModel, url: &str) {
        model.state.media = Some(NowPlaying {
            image_url: Some(url.to_owned()),
            ..media()
        });
        model.covers.wants(url);
    }

    fn arrives(model: &mut DeviceModel, url: &str, accent: Option<Rgb>) {
        let picture = CoverImage {
            size: [1, 1],
            rgba: vec![0; 4],
            accent,
        };
        model.covers.receive(url, Ok(picture));
    }

    /// The window turned blue at every change of the title, until the next cover was there.
    #[test]
    fn the_last_accent_stays_while_the_next_cover_loads() {
        let mut accents = CoverAccents::default();
        let mut devices = [model("NET", None)];
        let mut now = |devices: &[DeviceModel]| {
            accents.follow(devices);
            accents.of(&devices[0])
        };
        plays(&mut devices[0], "http://a/1.jpg");
        assert_eq!(now(&devices), None, "nothing known yet");
        arrives(&mut devices[0], "http://a/1.jpg", Some(RED));
        assert_eq!(now(&devices), Some(RED));
        plays(&mut devices[0], "http://a/2.jpg");
        assert_eq!(now(&devices), Some(RED), "loading");
        arrives(&mut devices[0], "http://a/2.jpg", Some(GREEN));
        assert_eq!(now(&devices), Some(GREEN));
        plays(&mut devices[0], "http://a/3.jpg");
        devices[0]
            .covers
            .receive("http://a/3.jpg", Err("gone".to_owned()));
        assert_eq!(now(&devices), None, "failed");
    }

    #[test]
    fn the_accent_goes_with_the_title_and_the_source() {
        let mut accents = CoverAccents::default();
        let mut devices = [model("NET", None)];
        let red = |devices: &mut [DeviceModel], accents: &mut CoverAccents| {
            devices[0].state.main.source = Some(Source::from_token("NET"));
            plays(&mut devices[0], "http://a/1.jpg");
            arrives(&mut devices[0], "http://a/1.jpg", Some(RED));
            accents.follow(devices);
            assert_eq!(accents.of(&devices[0]), Some(RED));
        };
        // Between two songs and after stop HEOS has no title for a while.
        let empty_words = NowPlaying {
            song: Some(String::new()),
            image_url: Some(String::new()),
            ..NowPlaying::default()
        };
        for no_title in [None, Some(NowPlaying::default()), Some(empty_words)] {
            red(&mut devices, &mut accents);
            devices[0].state.media = no_title;
            accents.follow(&devices);
            assert_eq!(accents.of(&devices[0]), Some(RED), "no title");
        }
        devices[0].state.media = Some(NowPlaying {
            image_url: None,
            ..media()
        });
        accents.follow(&devices);
        assert_eq!(accents.of(&devices[0]), None, "a title without a cover");
        red(&mut devices, &mut accents);
        devices[0].state.main.source = Some(Source::from_token("BD"));
        accents.follow(&devices);
        assert_eq!(accents.of(&devices[0]), None, "another source");
        devices[0].state.main.source = Some(Source::from_token("NET"));
        devices[0].state.media = None;
        accents.follow(&devices);
        assert_eq!(accents.of(&devices[0]), None, "back without a title");
        red(&mut devices, &mut accents);
        arrives(&mut devices[0], "http://a/1.jpg", None);
        accents.follow(&devices);
        assert_eq!(accents.of(&devices[0]), None, "black and white");
    }

    #[test]
    fn each_receiver_has_its_own_accent() {
        let mut accents = CoverAccents::default();
        let mut devices = vec![model("NET", None), model("NET", None)];
        devices[1].name = "Studio".to_owned();
        for (device, colour) in devices.iter_mut().zip([RED, GREEN]) {
            plays(device, "http://a/1.jpg");
            arrives(device, "http://a/1.jpg", Some(colour));
        }
        accents.follow(&devices);
        assert_eq!(accents.of(&devices[0]), Some(RED));
        assert_eq!(accents.of(&devices[1]), Some(GREEN));
        let gone = devices.remove(1);
        accents.follow(&devices);
        assert_eq!(accents.of(&gone), None);
        assert_eq!(accents.of(&devices[0]), Some(RED));
    }

    #[test]
    fn a_song_is_named_with_its_station_and_service() {
        let words = HeaderWords::of(&playing(), Language::English);
        assert_eq!(words.title.as_deref(), Some("Song"));
        assert_eq!(words.details, "Artist, Album");
        assert_eq!(words.origin, "Station, Service");
    }

    #[test]
    fn a_station_without_a_song_is_the_title_once() {
        let station = NowPlaying {
            song: Some(String::new()),
            artist: None,
            album: None,
            source_name: None,
            source_id: Some(7),
            ..media()
        };
        let words = HeaderWords::of(&model("NET", Some(station)), Language::English);
        assert_eq!(words.title.as_deref(), Some("Station"));
        assert_eq!(words.details, "");
        assert_eq!(words.origin, "7");
    }

    #[test]
    fn without_a_title_the_source_is_named() {
        let silent = HeaderWords::of(&model("NET", None), Language::English);
        assert_eq!(silent.title.as_deref(), Some("NET"));
        assert_eq!(silent.details, "");
        // A title left over from HEOS says nothing about another source.
        let blu_ray = HeaderWords::of(&model("BD", Some(media())), Language::English);
        assert_eq!(blu_ray.title.as_deref(), Some("Blu-ray"));
        assert_eq!(blu_ray.details, "STEREO, Dirac Movie");
        assert_eq!(blu_ray.origin, "");
        let mut unknown = model("BD", None);
        unknown.state = ReceiverState::default();
        let nothing = HeaderWords::of(&unknown, Language::English);
        assert_eq!(nothing, HeaderWords::default());
    }

    /// A dashboard as the moves see it.
    struct Moving<'a> {
        model: &'a DeviceModel,
        customisation: &'a Customisation,
        shown: ShownTab,
        editing: bool,
        spread: bool,
    }

    impl Moving<'_> {
        /// The columns moves are stored in, the strip's parts and hidden ones included.
        fn stored(&self) -> Vec<TabLayout> {
            let layout = dashboard_layout(self.model);
            spread_if(
                shown_layout(layout, Some(self.customisation), true),
                self.spread,
            )
        }

        /// What can be told apart on screen with `customisation`: the tabs, and the rows and cards
        /// of the shown one by column.
        fn drawn(&self, customisation: &Customisation) -> Vec<Vec<String>> {
            let layout = dashboard_layout(self.model);
            let shown = shown_layout(layout, Some(customisation), self.editing);
            let tabs = self
                .shown
                .strip
                .without_parts(spread_if(shown, self.spread));
            let mut drawn = vec![
                tabs.iter()
                    .map(|tab| CustomKey::Tab(tab.tab).key())
                    .collect(),
            ];
            let tab = tabs.iter().find(|tab| tab.tab == self.shown.tab);
            let columns = tab.map(|tab| tab.columns.as_slice()).unwrap_or_default();
            drawn.extend(columns.iter().map(|column| {
                let mut rows = Vec::new();
                column.iter().for_each(|card| self.read(card, &mut rows));
                rows
            }));
            let line = customisation.line_below(self.shown.tab);
            drawn.push(vec![line.to_string()]);
            drawn
        }

        fn read(&self, section: &Section, rows: &mut Vec<String>) {
            rows.push(CustomKey::Section(section.id).key());
            if self.editing {
                rows.extend(keys_of(section.items.iter()));
            } else {
                rows.extend(keys_of(own_rows(&section.items)));
            }
            section
                .subsections
                .iter()
                .for_each(|inner| self.read(inner, rows));
        }

        fn classic(&self) -> Self {
            let shown = ShownTab {
                strip: HeaderStrip::Absent,
                ..self.shown
            };
            Moving { shown, ..*self }
        }

        /// Every menu move on the shown tab: refused, or seen on screen.
        fn check_every_move(&self) -> usize {
            let layout = self.stored();
            let before = self.drawn(self.customisation);
            let mut offered = 0;
            for key in all_keys(&layout, self.shown.tab) {
                for step in [Step::Earlier, Step::Later] {
                    let mut after = self.customisation.clone();
                    let (shown, skip) = (self.shown, !self.editing);
                    let model = self.model;
                    let can = can_move(Some(&after), model, &layout, shown, &key, step, skip);
                    let moved = move_part(&mut after, model, &layout, shown, &key, step, skip);
                    assert_eq!(can, moved, "{key:?} {step:?}");
                    let seen = self.drawn(&after) != before;
                    assert_eq!(moved, seen, "{key:?} {step:?} {shown:?}");
                    offered += usize::from(moved);
                }
                let mut after = self.customisation.clone();
                let (shown, skip) = (self.shown, !self.editing);
                let can = can_change_column(Some(&after), &layout, shown, &key, skip);
                let on_screen = before.iter().flatten().any(|drawn| *drawn == key.key());
                if can && on_screen {
                    assert!(to_other_column(&mut after, &layout, shown, &key, skip));
                    let seen = self.drawn(&after) != before;
                    // The last card of the right column goes back there where the tab is spread,
                    // in the classic layout too.
                    let classic = self.classic();
                    let classic_seen = classic.drawn(&after) != classic.drawn(self.customisation);
                    assert!(seen || !classic_seen, "{key:?} {shown:?}");
                }
            }
            offered
        }
    }

    fn keys_of<'a>(items: impl Iterator<Item = &'a ItemId>) -> Vec<String> {
        items
            .map(|item| CustomKey::Item(item.clone()).key())
            .collect()
    }

    /// The keys on the `shown` tab and those of the tabs.
    fn all_keys(layout: &[TabLayout], shown: DashboardTab) -> Vec<CustomKey> {
        let tabs = layout.iter().map(|tab| CustomKey::Tab(tab.tab));
        let on_shown = layout.iter().filter(|tab| tab.tab == shown);
        let on_shown = on_shown.flat_map(keys).collect::<Vec<_>>();
        tabs.chain(on_shown.iter().filter_map(|key| CustomKey::from_key(key)))
            .collect()
    }

    fn section_key(id: SectionId) -> String {
        CustomKey::Section(id).key()
    }

    /// Arrangements that put the strip's parts beside others.
    fn arrangements() -> Vec<Customisation> {
        let mut home = Customisation::default();
        for key in [
            CustomKey::Section(SectionId::NowPlaying),
            CustomKey::Item(ItemId::ToneControl),
            CustomKey::Item(ItemId::SoundMode),
        ] {
            home.collect(&key);
        }
        let mut other_columns = Customisation::default();
        let listen = CustomKey::Tab(DashboardTab::Listen).key();
        let columns = vec![
            vec![section_key(SectionId::MainZone)],
            vec![
                section_key(SectionId::Playback),
                section_key(SectionId::NowPlaying),
            ],
        ];
        other_columns.columns.insert(listen, columns);
        let mut hidden = Customisation::default();
        hidden.hide(&CustomKey::Section(SectionId::Queue));
        hidden.hide(&CustomKey::Item(ItemId::QuickSelect(Zone::Main)));
        hidden.hide(&CustomKey::Tab(DashboardTab::Sound));
        vec![Customisation::default(), home, other_columns, hidden]
    }

    /// "Move up" on the source swapped it with the mute row nobody saw: nothing changed on
    /// screen, but the classic layout's order did.
    #[test]
    fn every_menu_move_below_the_strip_shows() {
        let mut offered = 0;
        for model in [playing(), model("BD", None)] {
            for form in [HeaderForm::Wide, HeaderForm::Low] {
                for customisation in arrangements() {
                    for tab in [DashboardTab::Listen, DashboardTab::Home] {
                        for (editing, spread) in [(false, true), (true, false)] {
                            let shown = ShownTab {
                                tab,
                                strip: strip(form, form != HeaderForm::Low),
                            };
                            let moving = Moving {
                                model: &model,
                                customisation: &customisation,
                                shown,
                                editing,
                                spread,
                            };
                            offered += moving.check_every_move();
                        }
                    }
                }
            }
        }
        assert!(offered > 0);
    }

    #[test]
    fn in_three_columns_every_menu_move_below_the_strip_shows() {
        for model in [playing(), model("BD", None)] {
            let layout = dashboard_layout(&model);
            for customisation in arrangements() {
                for tab in [DashboardTab::Listen, DashboardTab::Home] {
                    let shown = ShownTab {
                        tab,
                        strip: strip(HeaderForm::Wide, true),
                    };
                    let moving = Moving {
                        model: &model,
                        customisation: &customisation,
                        shown,
                        editing: false,
                        spread: true,
                    };
                    let wide = WideTab {
                        layout: &layout,
                        customisation: Some(&customisation),
                        shown,
                    };
                    let read = |customisation: &Customisation| moving.drawn(customisation).concat();
                    let before = read(&customisation);
                    for key in all_keys(&moving.stored(), tab) {
                        for after in [
                            wide.moved(&model, &key, Step::Earlier),
                            wide.moved(&model, &key, Step::Later),
                            wide.in_other_column(&key),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            assert_ne!(read(&after), before, "{key:?} {tab:?}");
                        }
                    }
                }
            }
        }
    }

    /// With the strip's cards counted, Home had enough for three columns; without them its signal
    /// card is split again, and going back into it changes nothing on screen.
    #[test]
    fn a_way_back_into_the_card_is_offered_only_where_it_shows() {
        let mut model = playing();
        model.state.speaker_map = Some(SpeakerMap {
            input_signal: Vec::new(),
            active_speakers: Vec::new(),
            skipped_entries: 0,
        });
        let mut customisation = Customisation::default();
        for card in [SectionId::Signal, SectionId::NowPlaying] {
            customisation.collect(&CustomKey::Section(card));
        }
        let speakers = CustomKey::Section(SectionId::ActiveSpeakers);
        let home = CustomKey::Tab(DashboardTab::Home).key();
        let cards = [
            SectionId::MainZone,
            SectionId::NowPlaying,
            SectionId::Signal,
            SectionId::ActiveSpeakers,
        ];
        let columns = vec![cards.map(section_key).to_vec(), Vec::new()];
        customisation.columns.insert(home, columns);
        let layout = dashboard_layout(&model);
        for (strip, offered) in [
            (HeaderStrip::Absent, true),
            (strip(HeaderForm::Wide, false), false),
        ] {
            let wide = WideTab {
                layout: &layout,
                customisation: Some(&customisation),
                shown: ShownTab {
                    tab: DashboardTab::Home,
                    strip,
                },
            };
            let back = wide.back_in_card(&speakers);
            assert_eq!(back.is_some(), offered, "{strip:?}");
        }
    }

    #[test]
    fn a_row_moves_past_the_strips_rows_to_the_next_visible_one() {
        let model = playing();
        let mut customisation = Customisation::default();
        let layout = shown_layout(dashboard_layout(&model), None, true);
        let shown = ShownTab {
            tab: DashboardTab::Listen,
            strip: strip(HeaderForm::Wide, false),
        };
        let source = CustomKey::Item(ItemId::Source(Zone::Main));
        let quick_select = CustomKey::Item(ItemId::QuickSelect(Zone::Main));
        for skip_hidden in [false, true] {
            let can = |key, step| can_move(None, &model, &layout, shown, key, step, skip_hidden);
            assert!(!can(&source, Step::Earlier));
            assert!(can(&source, Step::Later));
        }
        let up = Step::Earlier;
        let moved = move_part(
            &mut customisation,
            &model,
            &layout,
            shown,
            &quick_select,
            up,
            true,
        );
        assert!(moved);
        // The volume's rows keep their places for the classic layout.
        let order = &customisation.order[&section_key(SectionId::MainZone)];
        assert_eq!(
            order[..5],
            [
                "item.power.main",
                "item.volume.main",
                "item.mute.main",
                "item.quick_select.main",
                "item.source.main"
            ]
        );
    }

    /// Dropped where it already is, a card passed the player's card nobody sees.
    #[test]
    fn a_drop_that_does_not_show_stores_nothing() {
        let model = playing();
        let mut customisation = arrangements().remove(2);
        let stored = customisation.clone();
        let layout = shown_layout(dashboard_layout(&model), Some(&customisation), true);
        let shown = ShownTab {
            tab: DashboardTab::Listen,
            strip: strip(HeaderForm::Wide, false),
        };
        let mut target = Placement {
            container: Container::Tab(DashboardTab::Listen),
            column: 1,
            index: 0,
        };
        let queue = CustomKey::Section(SectionId::Queue);
        let place = |customisation: &mut Customisation, target: &Placement| {
            place_part(customisation, &layout, shown, &queue, target)
        };
        assert!(!place(&mut customisation, &target));
        assert_eq!(customisation, stored);
        target.column = 0;
        assert!(place(&mut customisation, &target));
        assert_ne!(customisation, stored);
    }

    /// The left column keeps a card on screen; one of the strip's does not count.
    #[test]
    fn the_last_card_seen_in_the_left_column_stays_there() {
        let model = playing();
        let mut customisation = Customisation::default();
        let columns = vec![
            vec![
                section_key(SectionId::MainZone),
                section_key(SectionId::NowPlaying),
            ],
            vec![
                section_key(SectionId::ListenSound),
                section_key(SectionId::Queue),
            ],
        ];
        let listen = CustomKey::Tab(DashboardTab::Listen).key();
        customisation.columns.insert(listen, columns);
        let layout = shown_layout(dashboard_layout(&model), Some(&customisation), true);
        let main_zone = CustomKey::Section(SectionId::MainZone);
        for (form, leaves) in [(HeaderForm::Wide, false), (HeaderForm::Low, true)] {
            let shown = ShownTab {
                tab: DashboardTab::Listen,
                strip: strip(form, false),
            };
            for skip_hidden in [false, true] {
                let can = can_change_column(
                    Some(&customisation),
                    &layout,
                    shown,
                    &main_zone,
                    skip_hidden,
                );
                assert_eq!(can, leaves, "{form:?}");
            }
            assert_eq!(
                accepts_column(&layout, shown, &main_zone),
                leaves,
                "{form:?}"
            );
            let target = Placement {
                container: Container::Tab(DashboardTab::Listen),
                column: 1,
                index: 0,
            };
            let mut after = customisation.clone();
            let placed = place_part(&mut after, &layout, shown, &main_zone, &target);
            assert_eq!(placed, leaves, "{form:?}");
        }
    }
}

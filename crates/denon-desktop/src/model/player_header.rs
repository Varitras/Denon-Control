//! The strip of the "with header" layout: which form it takes, which parts of the tabs it stands
//! in for, and what it writes. The parts have their one owner here: drawing, moving and adding
//! parts ask [`HeaderStrip`], so none of them works on a row that is not on screen.

use denon_core::{NowPlaying, Zone, is_heos_source};

use super::device::{DeviceModel, menu_sound_mode_text, sound_mode_text};
use super::layout::{ItemId, Section, TabLayout};
use crate::appearance::Appearance;
use crate::text::{Language, Text, tr};

/// Below this width the volume stands under the title.
const NARROW_BELOW_WIDTH: f32 = 760.0;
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
        if width < NARROW_BELOW_WIDTH {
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
        let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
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
        ReceiverState, Snapshot, SoundMode, Source, SourceInfo,
    };

    use super::*;
    use crate::appearance::DashboardLayout;
    use crate::model::customisation::{Customisation, shown_layout};
    use crate::model::dashboard::DashboardTab;
    use crate::model::layout::{
        CustomKey, SectionId, catalogue, dashboard_layout, every_item, layout_with_unavailable,
    };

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
            (760.0, 420.0, HeaderForm::Wide),
            (759.0, 480.0, HeaderForm::Narrow),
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
        let mut looks = Appearance::default();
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
        let mut only_volume = Customisation::default();
        only_volume.collected = Some([CustomKey::Item(ItemId::Volume(Zone::Main)).key()].into());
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
}

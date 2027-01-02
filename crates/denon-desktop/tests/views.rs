//! The dashboard views with the app's fonts and theme, on hand-built device models. Every test
//! steps a fixed number of frames: nothing here waits on a thread or the clock.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use denon_core::MenuKey;
use denon_core::QuickSelectName;
use denon_core::{
    AutoStandby, Availability, BluetoothOutput, Capabilities, Channel, ChannelCell, ChannelLevel,
    ChannelPresence, ConnectionState, CrossoverGroup, CrossoverSetting, DeviceDetail,
    DeviceDetailKind, DimmerLevel, DiracChannel, DiracSlot, DiracSlotState, DistanceUnit,
    DynamicCompression, DynamicVolumeLevel, EcoMode, FeetRatio, HdmiAudioOutput, HeosPlayback,
    HistoryKind, Identity, Intensity, KnownAutoStandby, KnownChannel, KnownDimmerLevel,
    KnownDynamicVolumeLevel, KnownEcoMode, KnownMultEqMode, KnownSoundMode, KnownSoundModeCategory,
    KnownSource, LibraryIds, LibraryItem, LibraryItemKind, LibraryPage, LibrarySection,
    MAXIMUM_SET_DECIBELS, MediaKind, MultEqMode, NowPlaying, PlayMode, PlayState, PlaybackCommand,
    Progress, QueueCommand, QueueEntry, ReceiverState, Repeat, SetupEntry, SetupQuery, SetupValue,
    SetupValueKind, Snapshot, SoundDetail, SoundDetailKind, SoundMode, SoundModeCategory,
    SoundModeMenu, SoundModeMenuEntry, Source, SourceInfo, SpeakerLayout, SpeakerMap,
    SpeakerPreset, VideoProcessing, Volume, VolumeDisplay, Zone, Zone2Channels, Zone2HdmiAudio,
    Zone2Setting,
};
use denon_core::{
    BrowseContainer, BrowseEntry, BrowseEntryKind, BrowseLocation, MusicSource, MusicSourceKind,
    QueueMode, SearchCriterion,
};
use denon_core::{CableRate, CableTestRecord, CableTestRestore, CableTestRun};
use denon_core::{
    Colorimetry, ColourSpace, FrameRate, HdcpSetting, HdmiOffered, HdmiOutput, HdmiRead, HdmiState,
    HdmiTelevision, InOut, PixelDepth, Resolution, SignalFormat,
};
use denon_core::{
    Connector, ConnectorKind, Event, InputDefaults, InputField, InputPageSource, InputSetupPage,
    InputSetupRead, QueryTarget, SOURCE_SETUP_LISTS, SourceInputMode, SpeakerSetupKind,
    SpeakerSetupRead,
};
use denon_core::{EqualizerTarget, SpeakerCurves};
use denon_core::{Error, OverviewArea, OverviewEntry, OverviewGroup, OverviewPage};
use denon_core::{HdmiFault, HdmiFaultPart, HdmiTest, HdmiTestResult, HdmiTestRun};
use denon_desktop::Dashboard;
use denon_desktop::appearance::{
    Appearance, BaseColour, DashboardLayout, Rgb, StatusColour, ThemeChoice,
};
use denon_desktop::cover_image::CoverImage;
use denon_desktop::model::action::{Action, Origin, Outcome, Request};
use denon_desktop::model::customisation::DEFAULT_HOME;
use denon_desktop::model::dashboard::DashboardTab;
use denon_desktop::model::device::{
    DeviceModel, DiracDetails, InputSetupDetails, Notice, SpeakerSetupDetails,
};
use denon_desktop::model::hdmi::{HdmiSettingKind, HdmiSignalRow};
use denon_desktop::model::history::HistoryRow;
use denon_desktop::model::inputs::InputValue;
use denon_desktop::model::layout::{CustomKey, ItemId, SectionId, SignalValue};
use denon_desktop::model::library::{LibraryFailure, LibraryView};
use denon_desktop::model::pending::{PENDING_TIMEOUT_SECONDS, RequestId};
use denon_desktop::model::setup_overview::{OverviewRead, OverviewScope, OverviewSection};
use denon_desktop::model::sources::{
    ReadState, SourcesFailure, SourcesRead, SourcesView, begin_read,
};
use denon_desktop::model::window_reads::WindowRead;
use denon_desktop::settings::{KeptCableTest, StartTab, load_state};
use denon_desktop::text::{Language, Text, tr};
use denon_desktop::ui::history::{self, HistoryAnswer};
use denon_desktop::ui::icons;
use denon_desktop::ui::layout::CARD_WIDTH;
use denon_desktop::ui::remote;
use denon_desktop::ui::testing;
use denon_desktop::ui::theme::{FAMILY_MEDIUM, Tokens};
use denon_desktop::ui::widgets::UNKNOWN_VALUE;
use eframe::egui::accesskit::Toggled;
use eframe::egui::{
    Color32, Context, FontFamily, FontId, Key, Modifiers, OutputCommand, PointerButton, Pos2,
    RawInput, Rect, Role, TextStyle, Theme, Vec2,
};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

const LIVING_ROOM: &str = "Living room";
const STUDIO: &str = "Studio";
const WIDE: Vec2 = Vec2::new(1400.0, 900.0);
/// Room for three cards side by side.
const THREE_CARDS_WIDE: Vec2 = Vec2::new(1600.0, 900.0);
const NARROW: Vec2 = Vec2::new(700.0, 900.0);
/// Enough for fonts, theme, the first sizing passes and one reaction to a click.
const SETTLE_FRAMES: usize = 6;
/// Positions computed from the same row or column must agree to within this.
const SAME_LINE: f32 = 1.0;
/// The time of day the history shows for a submitted change.
const CLOCK: &str = "12:00:00";

struct Fixture {
    dashboard: Dashboard,
    devices: Vec<DeviceModel>,
    actions: Vec<(String, Action)>,
    /// The same requests with their origin, for tests that hand them to the model.
    requests: Vec<Request>,
    /// Hands each request to its model as the app does, and the receiver confirms it at once.
    confirms: bool,
    /// Each undo the dashboard asked for, as the app hands it to the model: its device, its
    /// actions and what `start_undo` decided.
    undos: Vec<(String, Vec<Action>, Option<Outcome>)>,
    /// The devices whose Inputs read the dashboard ended, each forgotten by its model as the app
    /// does in the same frame.
    input_setups_closed: Vec<String>,
    /// The same for the speaker setup read.
    speaker_setups_closed: Vec<String>,
    /// The setup value reads the dashboard asked for and no test answered yet, each started by
    /// its model in the same frame, after the ended ones, as the app does.
    setup_value_reads: Vec<(SetupValueKind, u64)>,
    /// Answers the reads of the graphic EQ's window at once.
    answers_graphic_eq: bool,
    /// Lets them fail instead.
    graphic_eq_fails: bool,
    graphic_eq_reads: usize,
    /// Each test's own state folder: the window remembers its tab there, and a shared folder
    /// would carry one test's tab into the next.
    _state_folder: Option<tempfile::TempDir>,
}

fn english(text: Text) -> &'static str {
    tr(Language::English, text)
}

fn volume(decibels: f32) -> Volume {
    Volume::from_decibels(decibels).expect("valid volume")
}

fn capabilities(zones: u8, has_dirac: bool) -> Capabilities {
    Capabilities {
        model: "Test".to_owned(),
        mac: None,
        zones,
        has_dirac,
        has_audyssey: !has_dirac,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: None,
    }
}

/// A receiver that is on, playing a Blu-ray in stereo.
fn playing_state() -> ReceiverState {
    let mut state = ReceiverState {
        system_power: Some(true),
        sources: BTreeMap::from([(
            "BD".to_owned(),
            SourceInfo {
                name: Some("Blu-ray".to_owned()),
                used: Some(true),
                ..SourceInfo::default()
            },
        )]),
        ..ReceiverState::default()
    };
    state.main.power = Some(true);
    state.main.volume = Some(volume(-30.0));
    state.main.muted = Some(false);
    state.main.source = Some(Source::from_token("BD"));
    state.zone2.power = Some(true);
    state.zone2.volume = Some(volume(-40.0));
    state.zone2.muted = Some(false);
    state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
    state.audio.tone_control = Some(false);
    state.audio.bass = Some(0);
    state.audio.treble = Some(0);
    state.audio.dirac_active_slot = Some(Some(1));
    state.audio.dirac_slots = BTreeMap::from([(
        1,
        DiracSlotState {
            name: Some("Movie".to_owned()),
            filter_loaded: Some(true),
            filter_type: None,
        },
    )]);
    state.signal.input_format = Some("Dolby Atmos".to_owned());
    state
}

fn device(name: &str, zones: u8, has_dirac: bool, state: ReceiverState) -> DeviceModel {
    DeviceModel::from_snapshot(
        name,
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

/// A speaker setup read in which the receiver answered every list.
fn speaker_read(layout: Option<SpeakerLayout>) -> SpeakerSetupDetails {
    SpeakerSetupDetails::Read(SpeakerSetupRead {
        layout,
        answered: SpeakerSetupKind::ALL
            .map(QueryTarget::SpeakerSetup)
            .to_vec(),
    })
}

/// A source setup read in which the receiver answered every list.
fn source_read(page: Option<InputSetupPage>) -> InputSetupDetails {
    InputSetupDetails::Read(InputSetupRead {
        page,
        answered: SOURCE_SETUP_LISTS.to_vec(),
    })
}

fn living_room() -> DeviceModel {
    device(LIVING_ROOM, 2, true, playing_state())
}

/// What the app's session does with a frame's requests, with the receiver confirming each.
fn confirm_requests(devices: &mut [DeviceModel], requests: &[Request]) {
    for request in requests {
        let Some(model) = devices
            .iter_mut()
            .find(|model| model.name == request.device)
        else {
            continue;
        };
        let outcome = model.submit(&request.action, request.origin, 0.0, CLOCK, false);
        if let Some(sent) = outcome.request() {
            model.on_result(sent, Ok(()));
        }
    }
}

/// What the app's session does for the graphic EQ's window.
fn follow_graphic_eq(fixture: &mut Fixture) {
    let closed = fixture.dashboard.take_graphic_eq_closes();
    let opened = fixture.dashboard.take_graphic_eq_opened();
    for model in &mut fixture.devices {
        if closed.contains(&model.name) {
            model.close_graphic_eq();
        }
        if opened.as_ref() == Some(&model.name) {
            model.open_graphic_eq();
        }
        let Some(read) = model.take_graphic_eq_read() else {
            continue;
        };
        fixture.graphic_eq_reads += 1;
        if fixture.graphic_eq_fails {
            model.answer_graphic_eq_read(read, WindowRead::Failed);
            continue;
        }
        if fixture.answers_graphic_eq {
            let curves = SetupQuery::EqualizerCurvesOfEach;
            let answered = vec![QueryTarget::SetupValues(curves)];
            model.answer_graphic_eq_read(read, WindowRead::Read(answered));
        }
    }
}

/// What the app's session does for the window of the HDMI diagnostics; no read is answered.
fn follow_hdmi_diagnostics(fixture: &mut Fixture) {
    let closed = fixture.dashboard.take_hdmi_diagnostics_close();
    let opened = fixture.dashboard.take_hdmi_diagnostics_opened();
    for model in &mut fixture.devices {
        if closed.as_ref() == Some(&model.name) {
            model.hdmi_diagnostics.reads.close();
        }
        if opened.as_ref() == Some(&model.name) {
            model.hdmi_diagnostics.reads.open();
        }
    }
}

fn harness_in(
    devices: Vec<DeviceModel>,
    language: Language,
    size: Vec2,
    state_folder: &Path,
) -> Harness<'static, Fixture> {
    let mut dashboard = Dashboard::new(language, state_folder.to_path_buf());
    // Every part has a place of its own in the classic layout, so tests get it unless they name one.
    let stored = std::fs::read_to_string(state_folder.join("denon-desktop.state.toml"));
    if !stored.is_ok_and(|content| content.contains("layout = ")) {
        dashboard.view.appearance.layout = DashboardLayout::Classic;
    }
    let fixture = Fixture {
        dashboard,
        devices,
        actions: Vec::new(),
        requests: Vec::new(),
        confirms: false,
        undos: Vec::new(),
        input_setups_closed: Vec::new(),
        speaker_setups_closed: Vec::new(),
        setup_value_reads: Vec::new(),
        answers_graphic_eq: true,
        graphic_eq_fails: false,
        graphic_eq_reads: 0,
        _state_folder: None,
    };
    let mut harness = Harness::builder().with_size(size).build_ui_state(
        |ui, fixture: &mut Fixture| {
            if !testing::ready(ui) {
                return;
            }
            for model in &mut fixture.devices {
                for entry in model.take_paused_undos() {
                    fixture.dashboard.undo_again(model.name.clone(), entry);
                }
            }
            let requests = fixture.dashboard.show(ui, &fixture.devices);
            let actions = requests
                .iter()
                .map(|request| (request.device.clone(), request.action.clone()));
            fixture.actions.extend(actions);
            if fixture.confirms {
                confirm_requests(&mut fixture.devices, &requests);
            }
            fixture.requests.extend(requests);
            let loud = fixture.dashboard.view.loud;
            for undo in fixture.dashboard.take_undo_requests() {
                let model = fixture
                    .devices
                    .iter_mut()
                    .find(|model| model.name == undo.device);
                let outcome = model.and_then(|model| {
                    let decided = undo.decided.clone();
                    model.start_undo(undo.entry, undo.actions.clone(), decided, 0.0, CLOCK, loud)
                });
                fixture.undos.push((undo.device, undo.actions, outcome));
            }
            for (device, token) in fixture.dashboard.take_ended_history_batches() {
                let model = fixture
                    .devices
                    .iter_mut()
                    .find(|model| model.name == device);
                if let Some(model) = model {
                    model.close_history_batch(token);
                }
            }
            for device in fixture.dashboard.take_input_setup_closes() {
                let model = fixture
                    .devices
                    .iter_mut()
                    .find(|model| model.name == device);
                if let Some(model) = model {
                    model.forget_input_setup();
                }
                fixture.input_setups_closed.push(device);
            }
            for device in fixture.dashboard.take_speaker_setup_closes() {
                let model = fixture
                    .devices
                    .iter_mut()
                    .find(|model| model.name == device);
                if let Some(model) = model {
                    model.forget_speaker_setup();
                }
                fixture.speaker_setups_closed.push(device);
            }
            follow_graphic_eq(fixture);
            follow_hdmi_diagnostics(fixture);
            for (device, kind) in fixture.dashboard.take_setup_value_read_ends() {
                let model = fixture
                    .devices
                    .iter_mut()
                    .find(|model| model.name == device);
                if let Some(model) = model {
                    model.forget_setup_value_read(kind);
                }
            }
            if let Some((device, kind)) = fixture.dashboard.take_setup_value_read_request() {
                let model = fixture
                    .devices
                    .iter_mut()
                    .find(|model| model.name == device);
                let read = model.expect("the device").start_setup_value_read(kind);
                fixture.setup_value_reads.push((kind, read));
            }
        },
        fixture,
    );
    harness.run_steps(SETTLE_FRAMES);
    harness
}

/// Most tests look at the receiver tabs: they start on the tab shown last (Listen at first),
/// with Home emptied for the test model; `fresh_harness` starts as a first run does.
const RECEIVER_TABS_STATE: &str = "start_tab = \"last_used\"

[customisations.Test]
collected = []
";

fn harness(devices: Vec<DeviceModel>, size: Vec2) -> Harness<'static, Fixture> {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        RECEIVER_TABS_STATE,
    )
    .expect("write");
    let mut harness = harness_in(devices, Language::English, size, folder.path());
    harness.state_mut()._state_folder = Some(folder);
    harness
}

/// `harness`, then `tab` chosen.
fn harness_on(tab: Text, devices: Vec<DeviceModel>, size: Vec2) -> Harness<'static, Fixture> {
    let mut harness = harness(devices, size);
    open_tab(&mut harness, tab);
    harness
}

fn open_tab(harness: &mut Harness<'_, Fixture>, tab: Text) {
    harness
        .get_by_role_and_label(Role::Tab, english(tab))
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

fn rect_of(harness: &Harness<'_, Fixture>, label: &str) -> Rect {
    harness.get_by_label(label).rect()
}

fn volume_slider<'a>(harness: &'a Harness<'_, Fixture>) -> egui_kittest::Node<'a> {
    harness
        .get_all_by_role_and_label(Role::Slider, english(Text::Volume))
        .next()
        .expect("volume slider")
}

/// The "+" of the volume row, which stands right above the slider.
fn louder_button(harness: &Harness<'_, Fixture>) -> Rect {
    let slider = volume_slider(harness).rect();
    harness
        .get_all_by_role_and_label(Role::Button, "+")
        .map(|button| button.rect())
        .filter(|button| button.bottom() <= slider.top())
        .max_by(|first, second| first.top().total_cmp(&second.top()))
        .expect("volume row")
}

fn in_volume_row(harness: &Harness<'_, Fixture>, rect: Rect) -> bool {
    (rect.center().y - louder_button(harness).center().y).abs() < SAME_LINE
}

/// The mute button beside the volume; the remote window has a key of the same name.
fn mute_button<'a>(harness: &'a Harness<'_, Fixture>) -> egui_kittest::Node<'a> {
    harness
        .get_all_by_role_and_label(Role::Button, english(Text::Mute))
        .find(|button| in_volume_row(harness, button.rect()))
        .expect("mute button")
}

/// How many of the volume row's buttons can be clicked, and how many cannot.
fn volume_buttons(harness: &Harness<'_, Fixture>) -> (usize, usize) {
    let (disabled, enabled): (Vec<_>, Vec<_>) = harness
        .get_all_by_role(Role::Button)
        .filter(|button| in_volume_row(harness, button.rect()))
        .partition(|button| button.accesskit_node().is_disabled());
    (enabled.len(), disabled.len())
}

fn first_switch_disabled(harness: &Harness<'_, Fixture>, label: &str) -> bool {
    harness
        .get_all_by_role_and_label(Role::Switch, label)
        .next()
        .expect("switch")
        .accesskit_node()
        .is_disabled()
}

#[test]
fn listen_puts_controls_beside_now_playing_on_a_wide_window() {
    let harness = harness(vec![living_room()], WIDE);
    let controls = rect_of(&harness, english(Text::MainZone));
    let playing = rect_of(&harness, english(Text::NowPlaying));
    assert!((controls.top() - playing.top()).abs() < SAME_LINE);
    assert!(controls.left() < playing.left());
    harness.check_accessibility();
}

#[test]
fn listen_stacks_on_a_narrow_window() {
    let harness = harness(vec![living_room()], NARROW);
    let controls = rect_of(&harness, english(Text::MainZone));
    let playing = rect_of(&harness, english(Text::NowPlaying));
    assert!((controls.left() - playing.left()).abs() < SAME_LINE);
    assert!(controls.top() < playing.top());
}

#[test]
fn switching_tab_shows_other_device() {
    let mut studio_state = playing_state();
    studio_state.signal.input_format = Some("PCM".to_owned());
    let studio = device(STUDIO, 1, false, studio_state);
    let mut harness = harness(vec![living_room(), studio], WIDE);
    assert!(harness.query_by_label("Dolby Atmos").is_some());
    assert!(harness.query_by_label("PCM").is_none());

    harness.get_by_label(STUDIO).click();
    harness.run_steps(SETTLE_FRAMES);

    assert_eq!(harness.state().dashboard.selected, 1);
    assert!(harness.query_by_label("PCM").is_some());
    assert!(harness.query_by_label("Dolby Atmos").is_none());
}

#[test]
fn standby_zone_dims_controls_but_keeps_power() {
    let mut state = playing_state();
    state.main.power = Some(false);
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, state)], WIDE);

    assert!(harness.query_by_label(english(Text::ZoneIsOff)).is_some());
    assert!(!first_switch_disabled(&harness, english(Text::Power)));
    assert!(mute_button(&harness).accesskit_node().is_disabled());
    let slider = harness.get_by_role(Role::Slider);
    assert!(slider.accesskit_node().is_disabled());

    harness
        .get_all_by_role_and_label(Role::Switch, english(Text::Power))
        .next()
        .expect("power switch")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::ZonePower {
                zone: Zone::Main,
                on: true
            }
        )]
    );
}

#[test]
fn offline_device_shows_reconnecting() {
    let mut model = living_room();
    model.resync(Snapshot {
        connection: ConnectionState::Disconnected,
        state: playing_state(),
        capabilities: Some(capabilities(2, true)),
        speaker_map_expected: false,
        details_expected: false,
        hdmi_read: Default::default(),
        dirac_slot_awaited: false,
    });
    let mut harness = harness(vec![model], WIDE);

    assert!(
        harness
            .query_by_label(english(Text::Reconnecting))
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Image, english(Text::StatusUnreachable))
            .is_some()
    );
    assert!(first_switch_disabled(&harness, english(Text::Power)));
    assert!(harness.query_by_label("Dolby Atmos").is_some());

    harness
        .get_all_by_role_and_label(Role::Switch, english(Text::Power))
        .next()
        .expect("power switch")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.is_empty());
}

#[test]
fn status_dot_describes_the_status_on_hover() {
    let mut model = living_room();
    model.resync(Snapshot {
        connection: ConnectionState::Disconnected,
        state: playing_state(),
        capabilities: Some(capabilities(2, true)),
        speaker_map_expected: false,
        details_expected: false,
        hdmi_read: Default::default(),
        dirac_slot_awaited: false,
    });
    let mut harness = harness(vec![model], WIDE);
    let tooltip = |harness: &Harness<'_, Fixture>| {
        harness
            .query_by_role_and_label(Role::Label, english(Text::StatusUnreachable))
            .is_some()
    };
    assert!(!tooltip(&harness));

    harness
        .get_by_role_and_label(Role::Image, english(Text::StatusUnreachable))
        .hover();
    harness.run_steps(SETTLE_FRAMES);

    assert!(tooltip(&harness));
}

#[test]
fn audio_states_are_translated_for_known_device_values() {
    let count_off = |state: ReceiverState| {
        let folder = tempfile::tempdir().expect("temporary folder");
        let model = device(LIVING_ROOM, 2, true, state);
        let mut harness = harness_in(vec![model], Language::German, WIDE, folder.path());
        let sound_tab = tr(Language::German, Text::TabSound);
        harness.get_by_role_and_label(Role::Tab, sound_tab).click();
        harness.run_steps(SETTLE_FRAMES);
        let off = tr(Language::German, Text::Off);
        let raw = harness.query_all_by_label("OFF").count();
        (harness.query_all_by_label(off).count(), raw)
    };
    let (before, _) = count_off(playing_state());
    let mut state = playing_state();
    state.audio.dynamic_volume = Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Off));
    state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Off));

    let (after, raw) = count_off(state);

    assert_eq!(raw, 0);
    assert_eq!(after, before + 2);
}

#[test]
fn synchronising_device_says_so_and_waits() {
    let model = DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection: ConnectionState::Synchronising,
            state: playing_state(),
            capabilities: Some(capabilities(2, true)),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    );
    let harness = harness(vec![model], WIDE);
    assert!(
        harness
            .query_by_role_and_label(Role::Label, english(Text::SynchronisationRunning))
            .is_some()
    );
    assert!(first_switch_disabled(&harness, english(Text::Power)));
}

#[test]
fn tab_of_a_synchronising_device_says_synchronising_not_connecting() {
    let tab_status = |connection: ConnectionState, text: Text| {
        let model = DeviceModel::from_snapshot(
            LIVING_ROOM,
            Snapshot {
                connection,
                state: playing_state(),
                capabilities: Some(capabilities(2, true)),
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        );
        let harness = harness(vec![model], WIDE);
        harness
            .query_by_role_and_label(Role::Image, english(text))
            .is_some()
    };
    assert!(tab_status(
        ConnectionState::Synchronising,
        Text::SynchronisationRunning
    ));
    assert!(tab_status(
        ConnectionState::Connecting,
        Text::StatusConnecting
    ));
}

/// The language is chosen in the settings; the header does not offer it.
#[test]
fn the_header_has_no_language_switch() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let harness = harness_in(vec![living_room()], Language::German, WIDE, folder.path());
    assert!(
        harness
            .query_by_label(tr(Language::German, Text::LanguageGerman))
            .is_none()
    );
    assert!(
        harness
            .query_by_label(tr(Language::German, Text::LanguageEnglish))
            .is_none()
    );
}

#[test]
fn changing_the_language_in_the_settings_changes_labels() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let mut harness = harness_in(vec![living_room()], Language::German, WIDE, folder.path());
    let german = tr(Language::German, Text::MainZone);
    assert!(harness.query_by_label(german).is_some());

    harness
        .get_by_label(tr(Language::German, Text::Settings))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(tr(Language::German, Text::LanguageNameEnglish))
        .click();
    harness.run_steps(SETTLE_FRAMES);

    assert!(harness.query_by_label(english(Text::MainZone)).is_some());
    assert!(harness.query_by_label(german).is_none());
    assert_eq!(harness.state().dashboard.view.language, Language::English);
    assert_eq!(load_state(folder.path()).language, Some(Language::English));
}

#[test]
fn slider_stops_at_zero_without_allow_loud() {
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, playing_state())], WIDE);
    let maximum = harness
        .get_by_role(Role::Slider)
        .accesskit_node()
        .max_numeric_value();
    assert_eq!(maximum, Some(0.0));

    harness.get_by_role(Role::Slider).set_value_accesskit(6.0);
    harness.run_steps(SETTLE_FRAMES);
    let quiet = Action::SetVolume {
        zone: Zone::Main,
        decibels: 0.0,
    };
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), quiet)]
    );

    harness
        .get_by_role_and_label(Role::Switch, english(Text::AllowLoud))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().dashboard.view.loud);
    let maximum = harness
        .get_by_role(Role::Slider)
        .accesskit_node()
        .max_numeric_value();
    assert_eq!(maximum, Some(f64::from(MAXIMUM_SET_DECIBELS)));

    harness.get_by_role(Role::Slider).set_value_accesskit(6.0);
    harness.run_steps(SETTLE_FRAMES);
    let loud = Action::SetVolume {
        zone: Zone::Main,
        decibels: 6.0,
    };
    assert_eq!(
        harness.state().actions.last(),
        Some(&(LIVING_ROOM.to_owned(), loud))
    );
}

#[test]
fn volume_above_the_ceiling_is_shown_without_sending() {
    let mut state = playing_state();
    state.main.volume = Some(volume(3.0));
    let harness = harness(vec![device(LIVING_ROOM, 1, true, state)], WIDE);
    assert!(harness.state().actions.is_empty());
    assert!(harness.query_by_label("3.0 dB").is_some());
    let reported = harness
        .get_by_role(Role::Slider)
        .accesskit_node()
        .numeric_value();
    assert_eq!(reported, Some(3.0));
}

#[test]
fn system_power_off_needs_confirmation() {
    let mut harness = harness(vec![living_room()], WIDE);
    let question = english(Text::ConfirmSwitchReceiverOff);

    for (answer, expected) in [
        (Text::Cancel, Vec::new()),
        (
            Text::SwitchOff,
            vec![(LIVING_ROOM.to_owned(), Action::SystemPower { on: false })],
        ),
    ] {
        harness.get_by_label(english(Text::DeviceMenu)).click();
        harness.run_steps(SETTLE_FRAMES);
        harness
            .get_by_label(english(Text::SwitchReceiverOff))
            .click();
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(question).is_some());
        assert!(harness.state().actions.is_empty());

        harness.get_by_label(english(answer)).click();
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(question).is_none(), "{answer:?}");
        assert_eq!(harness.state().actions, expected, "{answer:?}");
    }
}

fn cell(label: &'static str, index: u8, row: u8, column: u8, active: bool) -> ChannelCell {
    let presence = if active {
        ChannelPresence::Active
    } else {
        ChannelPresence::Inactive
    };
    ChannelCell {
        label,
        index,
        row,
        column,
        presence,
    }
}

fn with_speaker_map(skipped_entries: usize) -> DeviceModel {
    let mut state = playing_state();
    state.speaker_map = Some(SpeakerMap {
        input_signal: vec![
            cell("FHL", 12, 0, 0, false),
            cell("FL", 0, 1, 1, true),
            cell("C", 2, 1, 2, false),
            cell("FR", 1, 1, 3, true),
            cell("SL", 5, 2, 1, true),
        ],
        active_speakers: Vec::new(),
        skipped_entries,
    });
    device(LIVING_ROOM, 2, true, state)
}

#[test]
fn speaker_grid_places_cells_by_row_and_column() {
    let harness = harness_on(Text::TabSignal, vec![with_speaker_map(0)], WIDE);
    let cell_rect = |label: &str| harness.get_by_role_and_label(Role::Cell, label).rect();
    let (front_height_left, front_left, centre, front_right, surround_left) = (
        cell_rect("FHL"),
        cell_rect("FL"),
        cell_rect("C"),
        cell_rect("FR"),
        cell_rect("SL"),
    );

    assert!((front_left.top() - centre.top()).abs() < SAME_LINE);
    assert!((centre.top() - front_right.top()).abs() < SAME_LINE);
    assert!(front_left.right() < centre.left() && centre.right() < front_right.left());
    assert!((surround_left.left() - front_left.left()).abs() < SAME_LINE);
    assert!(surround_left.top() > front_left.bottom());
    assert!(front_height_left.right() < front_left.left());
    assert!(front_height_left.bottom() < front_left.top());
    let column_step = centre.left() - front_left.left();
    assert!((front_right.left() - centre.left() - column_step).abs() < SAME_LINE);
    assert!((front_left.left() - front_height_left.left() - column_step).abs() < SAME_LINE);
    assert_eq!(front_left.size(), centre.size());

    let toggled = |label: &str| {
        harness
            .get_by_role_and_label(Role::Cell, label)
            .accesskit_node()
            .toggled()
    };
    assert_eq!(toggled("FL"), Some(eframe::egui::accesskit::Toggled::True));
    assert_eq!(toggled("C"), Some(eframe::egui::accesskit::Toggled::False));
}

#[test]
fn skipped_speaker_entries_are_counted_only_when_present() {
    let skipped = english(Text::SkippedEntries);
    let none = harness_on(Text::TabSignal, vec![with_speaker_map(0)], WIDE);
    assert!(none.query_by_label_contains(skipped).is_none());
    let some = harness_on(Text::TabSignal, vec![with_speaker_map(2)], WIDE);
    assert!(some.query_by_label(&format!("{skipped}: 2")).is_some());
}

#[test]
fn zone2_card_hidden_on_single_zone_model() {
    let single = harness(vec![device(LIVING_ROOM, 1, true, playing_state())], WIDE);
    assert!(single.query_by_label(english(Text::Zone2)).is_none());
    let double = harness(vec![device(LIVING_ROOM, 2, true, playing_state())], WIDE);
    assert!(
        double
            .query_all_by_label(english(Text::Zone2))
            .next()
            .is_some()
    );
}

#[test]
fn dirac_hidden_on_model_without_dirac() {
    let without = harness(vec![device(LIVING_ROOM, 2, false, playing_state())], WIDE);
    assert!(without.query_by_label(english(Text::DiracSlot)).is_none());
    let with = harness(vec![device(LIVING_ROOM, 2, true, playing_state())], WIDE);
    assert!(with.query_by_label(english(Text::DiracSlot)).is_some());
}

fn mute_switches(harness: &Harness<'_, Fixture>) -> usize {
    harness
        .query_all_by_role_and_label(Role::Switch, english(Text::Mute))
        .count()
}

fn muted_state() -> ReceiverState {
    let mut state = playing_state();
    state.main.muted = Some(true);
    state
}

#[test]
fn the_volume_row_carries_mute_as_a_button() {
    let mut harness = harness_for(playing_state());
    let button = mute_button(&harness);
    let rect = button.rect();
    assert!((rect.width() - rect.height()).abs() < SAME_LINE, "{rect:?}");
    let plus = louder_button(&harness);
    assert!(rect.left() > plus.right(), "{rect:?} {plus:?}");
    assert!((rect.height() - plus.height()).abs() < SAME_LINE);
    assert_eq!(button.accesskit_node().toggled(), Some(Toggled::False));
    assert_eq!(mute_switches(&harness), 0);
    button.click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_actions(&mut harness),
        vec![(LIVING_ROOM.to_owned(), main_mute(true))]
    );
}

/// Muted, the volume looks quiet but still works, and a screen reader hears both.
#[test]
fn a_muted_zone_keeps_its_volume_usable() {
    let mut harness = harness_for(muted_state());
    let toggled = mute_button(&harness).accesskit_node().toggled();
    assert_eq!(toggled, Some(Toggled::True));
    assert_eq!(volume_buttons(&harness), (3, 0));
    let slider = volume_slider(&harness);
    assert!(!slider.accesskit_node().is_disabled());
    let spoken = slider.accesskit_node().value().unwrap_or_default();
    assert!(
        spoken.contains("dB") && spoken.contains("muted"),
        "{spoken}"
    );
    mute_button(&harness).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_actions(&mut harness),
        vec![(LIVING_ROOM.to_owned(), main_mute(false))]
    );
}

/// The colours of the texts painted inside `area`.
fn text_colours_in(harness: &Harness<'_, Fixture>, area: Rect) -> Vec<eframe::egui::Color32> {
    let mut colours = Vec::new();
    for clipped in &harness.output().shapes {
        let eframe::egui::Shape::Text(text) = &clipped.shape else {
            continue;
        };
        if !area.contains_rect(text.visual_bounding_rect()) {
            continue;
        }
        let section = text.galley.job.sections[0].format.color;
        colours.push(text.override_text_color.unwrap_or(section));
    }
    colours
}

/// Its symbol and its word took the card's colour, which a chosen warning colour can equal.
#[test]
fn a_muted_button_stays_readable_on_every_warning_colour() {
    use eframe::egui::Color32;
    for labels in ["symbols_and_text", "text"] {
        for (warning, expected) in [("#FCFCFC", Color32::BLACK), ("#202020", Color32::WHITE)] {
            let appearance = format!(
                "theme = \"light\"\nlabels = \"{labels}\"\n\
                 [appearance.colours.status]\nwarning = \"{warning}\""
            );
            let model = device(LIVING_ROOM, 2, true, muted_state());
            let harness = harness_with_appearance(model, &appearance);
            let button = mute_button(&harness).rect();
            let colours = text_colours_in(&harness, button);
            assert_eq!(colours, [expected], "{labels} {warning}");
        }
    }
}

#[test]
fn the_mute_button_works_by_keyboard() {
    let mut harness = harness_for(playing_state());
    mute_button(&harness).focus();
    harness.run_steps(SETTLE_FRAMES);
    harness.key_press(Key::Space);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_actions(&mut harness),
        vec![(LIVING_ROOM.to_owned(), main_mute(true))]
    );
}

#[test]
fn zone_2_has_its_mute_button_beside_its_volume() {
    let mut harness = harness_for_on(Text::TabZone2, playing_state());
    assert_eq!(mute_switches(&harness), 0);
    mute_button(&harness).click();
    harness.run_steps(SETTLE_FRAMES);
    let muted = Action::Mute {
        zone: Zone::Zone2,
        muted: true,
    };
    assert_eq!(
        take_actions(&mut harness),
        vec![(LIVING_ROOM.to_owned(), muted)]
    );
}

#[test]
fn mute_without_its_volume_keeps_its_switch() {
    let mut harness = harness_for(playing_state());
    hide(&mut harness, &CustomKey::Item(ItemId::Volume(Zone::Main)));
    assert_eq!(mute_switches(&harness), 1);
}

#[test]
fn customising_shows_volume_and_mute_as_rows_of_their_own() {
    let mut harness = harness_for(playing_state());
    start_customising(&mut harness);
    assert_eq!(mute_switches(&harness), 1);
    let mute = harness
        .get_by_role_and_label(Role::Switch, english(Text::Mute))
        .rect();
    assert!(!in_volume_row(&harness, mute));
    for part in [Text::Volume, Text::Mute] {
        let handle = handle_label(english(part));
        assert!(harness.query_by_label(&handle).is_some(), "{part:?}");
    }
}

/// The button keeps the menu of the part it stands for.
#[test]
fn the_mute_button_is_hidden_by_its_own_menu() {
    let mut harness = harness_for(playing_state());
    pick_from_context_menu(&mut harness, english(Text::Mute), Text::Hide);
    assert!(harness.query_by_label(english(Text::Mute)).is_none());
    assert!(volume_slider(&harness).rect().is_positive());
}

/// Mute and volume each added to Home on their own share a row there; the button's menu takes
/// off mute only.
#[test]
fn removing_the_mute_button_from_home_keeps_the_volume() {
    let mut harness = harness_for(playing_state());
    collect(&mut harness, &CustomKey::Item(ItemId::Volume(Zone::Main)));
    collect(&mut harness, &CustomKey::Item(ItemId::Mute(Zone::Main)));
    open_tab(&mut harness, Text::TabHome);
    pick_from_context_menu(&mut harness, english(Text::Mute), Text::RemoveFromHome);
    assert!(harness.query_by_label(english(Text::Mute)).is_none());
    assert!(volume_slider(&harness).rect().is_positive());
}

fn volume_stands_below_the_source(harness: &Harness<'_, Fixture>) -> bool {
    let source = harness
        .get_all_by_role_and_label(Role::ComboBox, english(Text::Source))
        .next()
        .expect("source row")
        .rect();
    volume_slider(harness).rect().top() > source.bottom()
}

/// A row moves past the mute part that has no row of its own: swapping with it changed nothing
/// on screen.
#[test]
fn a_row_moves_past_the_mute_part_in_the_volume_row() {
    let mut harness = harness_for(playing_state());
    pick_from_context_menu(&mut harness, english(Text::Volume), Text::MoveDown);
    assert!(volume_stands_below_the_source(&harness));

    let mut harness = harness_for(playing_state());
    collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
    open_tab(&mut harness, Text::TabHome);
    pick_from_context_menu(&mut harness, english(Text::Volume), Text::MoveDown);
    assert!(volume_stands_below_the_source(&harness));
}

#[test]
fn with_words_only_the_mute_button_shows_its_word() {
    let harness = harness_with_appearance(living_room(), "labels = \"text\"");
    let rect = mute_button(&harness).rect();
    assert!(rect.width() > rect.height() + SAME_LINE, "{rect:?}");
    assert!(harness.query_all_by_label(english(Text::Mute)).count() == 1);
}

/// Zone 2 off: its mute part is left out, or on request stands greyed out and does nothing.
#[test]
fn the_mute_button_of_a_zone_that_is_off_is_greyed_out_on_request() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    let zone2_tab = |appearance: &str| {
        let device = device(LIVING_ROOM, 2, true, state.clone());
        let mut harness = harness_with_appearance(device, appearance);
        open_tab(&mut harness, Text::TabZone2);
        harness
    };
    let left_out = zone2_tab("show_unavailable = false");
    assert!(left_out.query_by_label(english(Text::Mute)).is_none());

    let mut greyed = zone2_tab("show_unavailable = true");
    assert!(mute_button(&greyed).accesskit_node().is_disabled());
    take_actions(&mut greyed);
    mute_button(&greyed).click();
    greyed.run_steps(SETTLE_FRAMES);
    assert!(take_actions(&mut greyed).is_empty());
}

#[test]
fn pending_control_is_disabled_with_marker() {
    let mut model = living_room();
    let mute = Action::Mute {
        zone: Zone::Main,
        muted: true,
    };
    model.submit(&mute, Origin::Click, 0.0, CLOCK, false);
    let harness = harness(vec![model], WIDE);
    assert!(mute_button(&harness).accesskit_node().is_disabled());
    assert_eq!(
        volume_buttons(&harness),
        (2, 1),
        "the volume can be changed meanwhile"
    );
    assert!(!first_switch_disabled(&harness, english(Text::Power)));
    assert!(harness.query_by_label("…").is_some());
}

#[test]
fn refusal_shows_its_message() {
    let mut model = living_room();
    let loud = Action::SetVolume {
        zone: Zone::Main,
        decibels: 3.0,
    };
    model.submit(&loud, Origin::Click, 0.0, CLOCK, false);
    let harness = harness(vec![model], WIDE);
    assert!(
        harness
            .query_by_label(english(Text::NoticeAboveQuiet))
            .is_some()
    );
}

#[test]
fn theme_follows_the_system_light_mode() {
    let mut harness = harness(vec![living_room()], WIDE);
    assert!(harness.state().dashboard.view.dark);
    harness.input_mut().system_theme = Some(Theme::Light);
    harness.run_steps(SETTLE_FRAMES);
    assert!(!harness.state().dashboard.view.dark);
    assert_eq!(Tokens::get(&harness.ctx), Tokens::light());
}

#[test]
fn receiver_already_off_cannot_be_switched_off_again() {
    let mut state = playing_state();
    state.system_power = Some(false);
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    harness.get_by_label(english(Text::DeviceMenu)).click();
    harness.run_steps(SETTLE_FRAMES);
    let item = harness.get_by_role_and_label(Role::Button, english(Text::SwitchReceiverOff));
    assert!(item.accesskit_node().is_disabled());
}

/// The buttons on the same line as `label`.
fn buttons_in_row(harness: &Harness<'_, Fixture>, label: &str) -> Vec<bool> {
    let row = harness.get_by_label(label).rect();
    harness
        .get_all_by_role(Role::Button)
        .filter(|button| (button.rect().center().y - row.center().y).abs() < SAME_LINE)
        .map(|button| button.accesskit_node().is_disabled())
        .collect()
}

/// Shows only what applies: bass and treble go while tone control is off.
#[test]
fn tone_control_off_hides_bass_and_treble() {
    let mut state = playing_state();
    state.audio.tone_control = Some(false);
    let off = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 1, true, state)],
        WIDE,
    );
    for label in [Text::Bass, Text::Treble] {
        assert!(off.query_by_label(english(label)).is_none(), "{label:?}");
    }

    let mut state = playing_state();
    state.audio.tone_control = Some(true);
    let on = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    assert_eq!(buttons_in_row(&on, english(Text::Bass)), vec![false, false]);
}

#[test]
fn cells_outside_the_grid_are_counted_not_drawn() {
    let mut model = with_speaker_map(0);
    if let Some(map) = model.state.speaker_map.as_mut() {
        map.input_signal.push(cell("X", 40, 0, 5, true));
    }
    let harness = harness_on(Text::TabSignal, vec![model], WIDE);
    assert!(harness.query_by_role_and_label(Role::Cell, "X").is_none());
    let skipped = english(Text::SkippedEntries);
    assert!(harness.query_by_label(&format!("{skipped}: 1")).is_some());
}

#[test]
fn zone2_shows_its_source_and_quick_select() {
    let mut state = playing_state();
    state.sources.insert(
        "TUNER".to_owned(),
        SourceInfo {
            name: Some("Radio".to_owned()),
            used: Some(true),
            ..SourceInfo::default()
        },
    );
    state.zone2.source = Some(Source::from_token("TUNER"));
    state.zone2.quick_select = Some(2);
    let harness = harness_on(
        Text::TabZone2,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );

    assert_eq!(
        harness
            .query_all_by_label(english(Text::QuickSelect))
            .count(),
        1,
        "the zone 2 tab holds the zone 2 card alone"
    );
}

/// A source switches zone 2 on, and a quick select chooses one, so both wait until zone 2 is known
/// to be on; the other controls of a zone whose power is unknown stay usable.
#[test]
fn what_chooses_zone2s_source_is_greyed_while_its_power_is_unknown() {
    for (power, is_greyed) in [(Some(true), false), (None, true)] {
        let mut state = playing_state();
        state.zone2.power = power;
        let model = device(LIVING_ROOM, 2, true, state);
        let harness = harness_on(Text::TabZone2, vec![model], WIDE);
        let source = harness
            .get_all_by_role(Role::ComboBox)
            .map(|node| node.accesskit_node())
            .find(|node| {
                node.label()
                    .is_some_and(|text| text == english(Text::Source))
            })
            .expect("source drop-down");
        assert_eq!(source.is_disabled(), is_greyed, "{power:?}");
        let slot = harness.get_by_role_and_label(Role::Button, "3");
        let slot = slot.accesskit_node().is_disabled();
        assert_eq!(slot, is_greyed, "quick select, {power:?}");
        assert!(!mute_button(&harness).accesskit_node().is_disabled());
    }
}

/// Measured 2026-10-25: zone 2 tone and levels can be set while zone 2 is off.
#[test]
fn zone2_card_shows_level_steppers_while_zone2_is_off() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    state.zone2_settings.front_left = Some(0);
    state.zone2_settings.bass = Some(10);
    let harness = harness_on(
        Text::TabZone2,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    assert!(harness.query_by_label(english(Text::ZoneIsOff)).is_some());
    assert_eq!(
        buttons_in_row(&harness, english(Text::FrontLeft)),
        vec![false, false]
    );
    // Its volume, mute, source, quick select and timer do not apply while it is off.
    for label in [Text::Mute, Text::QuickSelect, Text::SleepTimer] {
        let shown = harness.query_all_by_label(english(label)).count();
        assert_eq!(shown, 0, "{label:?}");
    }
    assert!(harness.query_by_label(english(Text::FrontRight)).is_none());
}

#[test]
fn zone2_card_shows_hdmi_audio_through() {
    let mut state = playing_state();
    state.zone2_settings.hdmi_audio = Some(Zone2HdmiAudio::Through);
    let harness = harness_on(
        Text::TabZone2,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    assert_eq!(
        combo_value_in_row(&harness, english(Text::HdmiAudio)).as_deref(),
        Some(english(Text::Through))
    );
}

#[test]
fn sound_shows_lfe_compression_and_loudness_management() {
    let mut state = playing_state();
    state.audio.lfe = Some(-3);
    for detail in [
        SoundDetail::DynamicCompression(DynamicCompression::Low),
        SoundDetail::LoudnessManagement(true),
    ] {
        state.audio.sound_details.insert(detail.kind(), detail);
    }
    let harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );

    assert!(harness.query_by_label(english(Text::Lfe)).is_some());
    assert!(harness.query_by_label("-3.0 dB").is_some());
    assert!(
        harness
            .query_by_label(english(Text::DynamicCompression))
            .is_some()
    );
    assert!(
        harness
            .query_by_label(english(Text::LoudnessManagement))
            .is_some()
    );
}

/// A detail the mode does not offer is left out, not greyed.
#[test]
fn sound_details_hide_what_the_mode_does_not_offer() {
    let mut state = playing_state();
    state.audio.sound_details.insert(
        SoundDetailKind::DialogueEnhancer,
        SoundDetail::DialogueEnhancer(Intensity::Off),
    );
    state
        .audio
        .sound_details
        .insert(SoundDetailKind::AudioDelay, SoundDetail::AudioDelay(40));
    state.audio.sound_detail_availability.insert(
        SoundDetailKind::DialogueEnhancer,
        Availability::NotAvailable,
    );
    state
        .audio
        .sound_detail_availability
        .insert(SoundDetailKind::AudioDelay, Availability::Available);
    let harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );

    assert!(
        harness
            .query_by_label(english(Text::SoundDetails))
            .is_some()
    );
    assert!(harness.query_by_label("40 ms").is_some());
    assert!(
        harness
            .query_by_label(english(Text::DialogueEnhancer))
            .is_none()
    );
    let delay = harness.get_by_label(english(Text::AudioDelay));
    assert!(!delay.accesskit_node().is_disabled());
}

#[test]
fn sound_details_group_is_absent_without_details() {
    let harness = harness(vec![living_room()], WIDE);
    assert!(
        harness
            .query_by_label(english(Text::SoundDetails))
            .is_none()
    );
}

#[test]
fn signal_tab_shows_hdmi_audio_output() {
    let mut state = playing_state();
    state.device.details.insert(
        DeviceDetailKind::HdmiAudioOutput,
        DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
    );
    let harness = harness_on(
        Text::TabSignal,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );

    assert_eq!(
        combo_value_in_row(&harness, english(Text::HdmiAudioOutput)).as_deref(),
        Some(english(Text::Amplifier))
    );
}

#[test]
fn device_tab_lists_the_services() {
    let mut state = playing_state();
    state.device.services.airplay = Some(false);
    let harness = harness_on(
        Text::TabDevice,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );

    assert!(harness.query_by_label(english(Text::AirPlay)).is_some());
    assert!(
        harness
            .query_by_label(english(Text::SpotifyConnect))
            .is_some()
    );
}

#[test]
fn dirac_shows_the_filter_of_the_active_slot() {
    let mut state = playing_state();
    state.audio.dirac_slots.insert(
        1,
        DiracSlotState {
            name: Some("Movie".to_owned()),
            filter_loaded: Some(true),
            filter_type: Some("Bass Control".to_owned()),
        },
    );
    let harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );

    assert!(harness.query_by_label(english(Text::DiracFilter)).is_some());
    let expected = format!("Bass Control, {}", english(Text::FilterLoaded));
    assert!(harness.query_by_label(&expected).is_some());
}

#[test]
fn now_playing_names_its_music_source() {
    let mut state = playing_state();
    state.media = Some(NowPlaying {
        station: Some("STATION_NAME".to_owned()),
        source_id: Some(3),
        source_name: Some("TuneIn".to_owned()),
        ..NowPlaying::default()
    });
    let harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);

    assert!(harness.query_by_label("TuneIn").is_some());
}

#[test]
fn device_info_lists_identity_and_volume_settings() {
    let mut state = playing_state();
    state.identity = Some(Identity {
        model: "AVC-X3800H".to_owned(),
        mac: Some("00:05:CD:00:00:01".to_owned()),
        serial: None,
        firmware: BTreeMap::from([("AVR".to_owned(), "1.2.3".to_owned())]),
    });
    state.maximum_volume = Some(volume(10.0));
    state.main.volume_display = Some(VolumeDisplay::Relative);
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);

    harness.get_by_label(english(Text::DeviceInfo)).click();
    harness.run_steps(SETTLE_FRAMES);

    for label in [
        "AVC-X3800H",
        "00:05:CD:00:00:01",
        "1.2.3",
        "10.0 dB",
        english(Text::VolumeDisplayRelative),
        english(Text::SerialNumber),
    ] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
    let firmware = format!("{} AVR", english(Text::Firmware));
    assert!(harness.query_by_label(&firmware).is_some());

    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("1.2.3").is_none());
}

/// The button labelled `button` in the row labelled `row_label`.
fn click_in_row(harness: &mut Harness<'_, Fixture>, row_label: &str, button: &str) {
    let row = harness.get_by_label(row_label).rect();
    harness
        .get_all_by_label(button)
        .find(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE)
        .unwrap_or_else(|| panic!("no {button:?} in the {row_label:?} row"))
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

/// Whether the button labelled `button` in the row labelled `row_label` is enabled.
fn enabled_in_row(harness: &Harness<'_, Fixture>, row_label: &str, button: &str) -> bool {
    let row = harness.get_by_label(row_label).rect();
    let node = harness
        .get_all_by_label(button)
        .find(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE)
        .unwrap_or_else(|| panic!("no {button:?} in the {row_label:?} row"));
    !node.accesskit_node().is_disabled()
}

/// Opens the `nth` drop-down named `row_label` and picks `choice`.
fn choose_in_nth_row(
    harness: &mut Harness<'_, Fixture>,
    row_label: &str,
    nth: usize,
    choice: &str,
) {
    harness
        .get_all_by_role(Role::ComboBox)
        .filter(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|label| label == row_label)
        })
        .nth(nth)
        .unwrap_or_else(|| panic!("no drop-down {nth} named {row_label:?}"))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(choice).click();
    harness.run_steps(SETTLE_FRAMES);
}

/// Opens the drop-down in the row labelled `row_label` and picks `choice`.
fn choose_in_row(harness: &mut Harness<'_, Fixture>, row_label: &str, choice: &str) {
    let row = harness.get_by_label(row_label).rect();
    harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE)
        .unwrap_or_else(|| panic!("no drop-down in the {row_label:?} row"))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(choice).click();
    harness.run_steps(SETTLE_FRAMES);
}

/// Opens the drop-down in the row labelled `row_label` and picks `choice` from its list, which
/// opens below it; other widgets with the same text (quick select buttons) are left alone.
fn pick_in_row(harness: &mut Harness<'_, Fixture>, row_label: &str, choice: &str) {
    let row = harness.get_by_label(row_label).rect();
    let combo = harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE)
        .unwrap_or_else(|| panic!("no drop-down in the {row_label:?} row"));
    let combo_rect = combo.rect();
    combo.click();
    pick_below(harness, combo_rect, choice);
}

/// Picks `choice` from the list that opens below the drop-down at `combo_rect`.
fn pick_below(harness: &mut Harness<'_, Fixture>, combo_rect: Rect, choice: &str) {
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_all_by_label(choice)
        .find(|node| {
            let center = node.rect().center();
            center.y > combo_rect.bottom() && combo_rect.x_range().contains(center.x)
        })
        .unwrap_or_else(|| panic!("no {choice:?} below the drop-down"))
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

/// Like [`pick_in_row`], with the drop-down found by its own name: on a tab with cards side by
/// side another one can stand at the same height.
fn pick_in_named_combo(harness: &mut Harness<'_, Fixture>, label: &str, choice: &str) {
    let combo = harness.get_by_role_and_label(Role::ComboBox, label);
    let combo_rect = combo.rect();
    combo.click();
    pick_below(harness, combo_rect, choice);
}

/// What the drop-down in the row labelled `row_label` shows.
fn combo_value_in_row(harness: &Harness<'_, Fixture>, row_label: &str) -> Option<String> {
    let row = harness.get_by_label(row_label).rect();
    harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE)
        .and_then(|node| node.accesskit_node().value())
}

fn has_combo_in_row(harness: &Harness<'_, Fixture>, row_label: &str) -> bool {
    let row = harness.get_by_label(row_label).rect();
    harness
        .query_all_by_role(Role::ComboBox)
        .any(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE)
}

fn with_sound_detail(detail: SoundDetail) -> DeviceModel {
    let mut state = playing_state();
    state.audio.sound_details.insert(detail.kind(), detail);
    device(LIVING_ROOM, 2, true, state)
}

fn with_device_detail(detail: DeviceDetail) -> DeviceModel {
    let mut state = playing_state();
    state.device.details.insert(detail.kind(), detail);
    device(LIVING_ROOM, 2, true, state)
}

#[test]
fn dialogue_enhancer_choice_sends_the_value() {
    let model = with_sound_detail(SoundDetail::DialogueEnhancer(Intensity::Off));
    let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
    pick_in_row(
        &mut harness,
        english(Text::DialogueEnhancer),
        english(Text::CompressionLow),
    );
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::SetSoundDetail(SoundDetail::DialogueEnhancer(Intensity::Low))
        )]
    );
}

#[test]
fn compression_choice_sends_the_value() {
    let model = with_sound_detail(SoundDetail::DynamicCompression(DynamicCompression::Off));
    let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
    pick_in_row(
        &mut harness,
        english(Text::DynamicCompression),
        english(Text::CompressionHigh),
    );
    let high = SoundDetail::DynamicCompression(DynamicCompression::High);
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), Action::SetSoundDetail(high))]
    );
}

#[test]
fn audio_delay_step_sends_the_next_value() {
    let model = with_sound_detail(SoundDetail::AudioDelay(40));
    let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
    click_in_row(&mut harness, english(Text::AudioDelay), "+");
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::SetSoundDetail(SoundDetail::AudioDelay(41))
        )]
    );
}

/// Measured 2026-10-25: the zone 2 settings are taken with zone 2 off.
#[test]
fn zone2_channels_choice_works_while_zone2_is_off() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    state.zone2_settings.channels = Some(Zone2Channels::Stereo);
    let mut harness = harness_on(
        Text::TabZone2,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    pick_in_row(
        &mut harness,
        english(Text::Zone2Channels),
        english(Text::Mono),
    );
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::SetZone2Setting(Zone2Setting::Channels(Zone2Channels::Mono))
        )]
    );
}

#[test]
fn hdmi_audio_output_choice_sends_the_value() {
    let model = with_device_detail(DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier));
    let mut harness = harness_on(Text::TabSignal, vec![model], WIDE);
    pick_in_row(
        &mut harness,
        english(Text::HdmiAudioOutput),
        english(Text::Television),
    );
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::SetDeviceDetail(DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Television))
        )]
    );
}

#[test]
fn speaker_preset_needs_confirmation() {
    let model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    let mut harness = harness_on(Text::TabDevice, vec![model], WIDE);
    let question = english(Text::ConfirmSpeakerPreset);

    for (answer, expected) in [
        (Text::Cancel, Vec::new()),
        (
            Text::LoadPreset,
            vec![(
                LIVING_ROOM.to_owned(),
                Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two)),
            )],
        ),
    ] {
        pick_in_row(
            &mut harness,
            english(Text::SpeakerPreset),
            english(Text::OutputSecond),
        );
        assert!(harness.query_by_label(question).is_some(), "{answer:?}");
        assert!(harness.state().actions.is_empty(), "{answer:?}");

        harness.get_by_label(english(answer)).click();
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(question).is_none(), "{answer:?}");
        assert_eq!(harness.state().actions, expected, "{answer:?}");
    }
}

/// The held switch goes to the receiver it was picked on, even when another tab is shown when
/// the user confirms.
#[test]
fn speaker_preset_confirmation_goes_to_its_device() {
    let living_room = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    let studio = device(STUDIO, 1, false, playing_state());
    let mut harness = harness_on(Text::TabDevice, vec![living_room, studio], WIDE);
    pick_in_row(
        &mut harness,
        english(Text::SpeakerPreset),
        english(Text::OutputSecond),
    );
    harness.state_mut().dashboard.selected = 1;
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::LoadPreset)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two))
        )]
    );
}

/// Closing the question with Escape counts as cancelled.
#[test]
fn closing_the_preset_dialog_sends_nothing() {
    let model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    let mut harness = harness_on(Text::TabDevice, vec![model], WIDE);
    let question = english(Text::ConfirmSpeakerPreset);
    pick_in_row(
        &mut harness,
        english(Text::SpeakerPreset),
        english(Text::OutputSecond),
    );
    assert!(harness.query_by_label(question).is_some());
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(question).is_none());
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.is_empty());
}

#[test]
fn shown_only_details_have_no_combo() {
    let model = with_device_detail(DeviceDetail::VideoProcessing(VideoProcessing::Auto));
    let harness = harness_on(Text::TabSignal, vec![model], WIDE);
    assert!(reads_as_row(
        &harness,
        english(Text::VideoProcessing),
        english(Text::Automatic)
    ));
}

fn with_zone2_and_radio() -> DeviceModel {
    let mut state = playing_state();
    state.sources.insert(
        "TUNER".to_owned(),
        SourceInfo {
            name: Some("Radio".to_owned()),
            used: Some(true),
            ..SourceInfo::default()
        },
    );
    state.zone2.source = Some(Source::from_token("SOURCE"));
    state.zone2.quick_select = Some(0);
    device(LIVING_ROOM, 2, true, state)
}

/// The X3800H reports eleven inputs in use (read 2026-11-14); the drop-down showed seven and cut
/// off Phono, CBL/SAT, Tuner and TV Audio below a scroll bar that only appears on hover.
#[test]
fn the_last_of_eleven_sources_can_be_picked() {
    let mut state = playing_state();
    state.sources = [
        ("AUX1", "AUX1"),
        ("AUX2", "AUX2"),
        ("BD", "Blu-ray"),
        ("CD", "CD"),
        ("GAME1", "Game"),
        ("MPLAY", "Media Box"),
        ("NET", "NET"),
        ("PHONO", "Phono"),
        ("SAT/CBL", "CBL/SAT"),
        ("TUNER", "Tuner"),
        ("TV", "TV Audio"),
    ]
    .into_iter()
    .map(|(token, name)| {
        let info = SourceInfo {
            name: Some(name.to_owned()),
            used: Some(true),
            ..SourceInfo::default()
        };
        (token.to_owned(), info)
    })
    .collect();
    let mut harness = harness_for(state);
    choose_in_nth_row(&mut harness, english(Text::Source), 0, "TV Audio");
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), Action::Source("TV".to_owned()))]
    );
}

#[test]
fn zone2_source_and_quick_select_send_actions() {
    let mut harness = harness_on(Text::TabZone2, vec![with_zone2_and_radio()], WIDE);
    choose_in_nth_row(&mut harness, english(Text::Source), 0, "Radio");
    harness
        .get_all_by_label("3")
        .find(|node| node.accesskit_node().role() == Role::Button)
        .expect("zone 2 quick select 3")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![
            (
                LIVING_ROOM.to_owned(),
                Action::Zone2Source("TUNER".to_owned())
            ),
            (LIVING_ROOM.to_owned(), Action::Zone2QuickSelect(3)),
        ]
    );
}

#[test]
fn zone2_offers_following_the_main_zone() {
    let mut harness = harness_on(Text::TabZone2, vec![with_zone2_and_radio()], WIDE);
    choose_in_nth_row(
        &mut harness,
        english(Text::Source),
        0,
        english(Text::FollowMainZone),
    );
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::Zone2Source("SOURCE".to_owned())
        )]
    );
}

#[test]
fn lfe_and_channel_levels_step() {
    let mut state = playing_state();
    state.audio.lfe = Some(-3);
    state.audio.dirac_active_slot = Some(None);
    state.audio.channel_volumes.insert(
        Channel::Known(KnownChannel::FrontLeft),
        ChannelLevel::from_decibels(0.0).unwrap(),
    );
    let mut harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    click_in_row(&mut harness, english(Text::Lfe), "+");
    click_in_row(&mut harness, "FL", "+");
    assert_eq!(
        harness.state().actions,
        vec![
            (LIVING_ROOM.to_owned(), Action::Lfe(-2)),
            (
                LIVING_ROOM.to_owned(),
                Action::StepChannelLevel {
                    channel: KnownChannel::FrontLeft,
                    up: true
                }
            ),
        ]
    );
}

/// The receiver sends the levels with every source, also with one that has Dirac on.
#[test]
fn channel_levels_are_greyed_with_a_hint_while_dirac_is_on() {
    let hint = english(Text::ReasonDiracOn);
    for (slot, is_greyed) in [(Some(1), true), (None, false)] {
        let mut state = playing_state();
        state.audio.dirac_active_slot = Some(slot);
        state.audio.channel_volumes.insert(
            Channel::Known(KnownChannel::FrontLeft),
            ChannelLevel::from_decibels(0.0).unwrap(),
        );
        let model = device(LIVING_ROOM, 2, true, state);
        let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
        assert_eq!(shows_on_hover(&mut harness, "FL", hint), is_greyed);
        click_in_row(&mut harness, "FL", "+");
        assert_eq!(harness.state().actions.is_empty(), is_greyed);
    }
}

/// A longer text made one drop-down wider than those above and below it.
#[test]
fn the_choices_of_every_setting_fit_a_drop_down() {
    use denon_desktop::model::{device_details, setup_values, sound_details, zone2_settings};
    let mut state = playing_state();
    for detail in [
        DeviceDetail::HdmiMonitor(denon_core::HdmiMonitor::Auto),
        DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
        DeviceDetail::Upscaler(true),
        DeviceDetail::BluetoothTransmitter(true),
        DeviceDetail::BluetoothOutput(BluetoothOutput::WithSpeakers),
        DeviceDetail::BluetoothHeadphones(true),
        DeviceDetail::SpeakerPreset(SpeakerPreset::One),
    ] {
        state.device.details.insert(detail.kind(), detail);
    }
    state.audio.sound_details = with_every_row(true).state.audio.sound_details;
    let model = device(LIVING_ROOM, 2, true, state);
    let state = &model.state;
    for language in [Language::German, Language::English] {
        let mut rows = device_details::signal_detail_rows(&state.device);
        rows.extend(device_details::device_detail_rows(&state.device));
        rows.extend(zone2_settings::zone2_setting_rows(&state.zone2_settings));
        let choices = rows.into_iter().flat_map(|row| row.choices);
        let mut texts: Vec<String> = choices
            .map(|choice| tr(language, choice.text).to_owned())
            .collect();
        assert!(texts.len() > 10, "{texts:?}");
        let sound = sound_details::sound_detail_rows(&state.audio).into_iter();
        let sound = sound.flat_map(|row| row.choices);
        texts.extend(sound.map(|choice| sound_details::sound_detail_text(language, choice.text)));
        let setup = denon_core::SETTABLE_SETUP_VALUES
            .iter()
            .chain(denon_core::SETTABLE_ON_THE_X3800H);
        texts.extend(setup.flat_map(|(kind, tokens)| {
            let name = |token: &&str| setup_values::token_text(language, *kind, token);
            tokens.iter().map(name).collect::<Vec<_>>()
        }));
        let harness = harness(vec![device(LIVING_ROOM, 2, true, playing_state())], WIDE);
        let style = harness.ctx.global_style();
        let around = 2.0 * style.spacing.button_padding.x
            + style.spacing.icon_width
            + style.spacing.icon_spacing;
        let font = eframe::egui::TextStyle::Button.resolve(&style);
        let width = |text: &str| {
            let line = |fonts: &mut eframe::egui::epaint::text::FontsView<'_>| {
                fonts.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
            };
            harness.ctx.fonts_mut(line).size().x + around
        };
        let too_wide: Vec<(String, f32)> = texts
            .into_iter()
            .map(|text| (text.clone(), width(&text)))
            .filter(|(_, width)| *width > denon_desktop::ui::widgets::COMBO_WIDTH)
            .collect();
        assert!(too_wide.is_empty(), "{language:?}: {too_wide:?}");
    }
}

/// The receiver marks both as not adjustable while the transmitter is off (AppCommand0300, X3800H,
/// 2026-12-26).
#[test]
fn the_bluetooth_settings_are_greyed_with_a_hint_while_the_transmitter_is_off() {
    let hint = english(Text::ReasonBluetoothTransmitterOff);
    let labels = [Text::BluetoothOutput, Text::BluetoothHeadphones].map(english);
    for (label, is_on) in labels
        .into_iter()
        .flat_map(|label| [(label, false), (label, true)])
    {
        let mut state = playing_state();
        for detail in [
            DeviceDetail::BluetoothTransmitter(is_on),
            DeviceDetail::BluetoothOutput(BluetoothOutput::WithSpeakers),
            DeviceDetail::BluetoothHeadphones(false),
        ] {
            state.device.details.insert(detail.kind(), detail);
        }
        let mut harness = harness_for_on(Text::TabDevice, state);
        let choice = harness.get_by_role_and_label(Role::ComboBox, label);
        assert_eq!(choice.accesskit_node().is_disabled(), !is_on);
        assert_eq!(shows_on_hover(&mut harness, label, hint), !is_on);
    }
}

/// Without headphones the receiver keeps the value but takes no other one.
#[test]
fn the_headphone_eq_is_greyed_with_a_hint_without_headphones() {
    let (label, hint) = (
        english(Text::HeadphoneEq),
        english(Text::ReasonNeedsHeadphones),
    );
    for (offer, is_greyed) in [
        (Availability::NotAdjustable, true),
        (Availability::Available, false),
    ] {
        let mut state = playing_state();
        let detail = SoundDetail::HeadphoneEq(false);
        state.audio.sound_details.insert(detail.kind(), detail);
        let offers = &mut state.audio.sound_detail_availability;
        offers.insert(detail.kind(), offer);
        let model = device(LIVING_ROOM, 2, true, state);
        let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
        let choice = harness.get_by_role_and_label(Role::ComboBox, label);
        assert_eq!(choice.accesskit_node().is_disabled(), is_greyed);
        assert_eq!(shows_on_hover(&mut harness, label, hint), is_greyed);
    }
}

#[test]
fn lfe_cannot_step_above_zero() {
    let mut state = playing_state();
    state.audio.lfe = Some(0);
    let harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    assert!(enabled_in_row(&harness, english(Text::Lfe), "−"));
    assert!(!enabled_in_row(&harness, english(Text::Lfe), "+"));
}

#[test]
fn device_card_shows_eco_and_changes_dimmer_and_auto_standby() {
    let mut state = playing_state();
    state.device.eco = Some(EcoMode::Known(KnownEcoMode::Auto));
    state.device.dimmer = Some(DimmerLevel::Known(KnownDimmerLevel::Dark));
    state.device.auto_standby = Some(AutoStandby::Known(KnownAutoStandby::Off));
    let mut harness = harness_on(
        Text::TabDevice,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    assert!(harness.query_by_label(english(Text::EcoMode)).is_some());
    assert!(harness.query_by_label(english(Text::Automatic)).is_some());
    choose_in_row(
        &mut harness,
        english(Text::Dimmer),
        english(Text::DimmerBright),
    );
    choose_in_row(&mut harness, english(Text::AutoStandby), "30 min");
    assert_eq!(
        harness.state().actions,
        vec![
            (
                LIVING_ROOM.to_owned(),
                Action::Dimmer(KnownDimmerLevel::Bright)
            ),
            (
                LIVING_ROOM.to_owned(),
                Action::AutoStandby(KnownAutoStandby::Minutes30)
            ),
        ]
    );
}

#[test]
fn hidden_sources_can_be_chosen_too() {
    let mut state = playing_state();
    state.sources.insert(
        "CD".to_owned(),
        SourceInfo {
            name: Some("Old player".to_owned()),
            used: Some(false),
            ..SourceInfo::default()
        },
    );
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    choose_in_nth_row(&mut harness, english(Text::Source), 0, "Old player");
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), Action::Source("CD".to_owned()))]
    );
}

/// The windows that set up or describe the receiver.
const SETUP_WINDOWS: [Text; 6] = [
    Text::Inputs,
    Text::SpeakerSetup,
    Text::DiracDetails,
    Text::DeviceInfo,
    Text::History,
    Text::OverviewOpen,
];

/// The setup windows sat in the device menu among the receiver chores and were hard to find:
/// they are buttons in the header, and the menu keeps searching, renaming, removing and
/// switching off.
#[test]
fn setup_windows_open_from_the_header() {
    let mut harness = harness(vec![living_room()], WIDE);
    for text in SETUP_WINDOWS {
        let button = harness.query_by_role_and_label(Role::Button, english(text));
        assert!(button.is_some(), "{text:?} in the header");
    }
    harness.get_by_label(english(Text::DeviceMenu)).click();
    harness.run_steps(SETTLE_FRAMES);
    for text in SETUP_WINDOWS {
        let found = harness.query_all_by_label(english(text)).count();
        assert_eq!(found, 1, "{text:?} only in the header");
    }
    assert!(
        harness
            .query_by_label(english(Text::DeviceRename))
            .is_some()
    );
}

#[test]
fn a_receiver_without_dirac_has_no_dirac_button() {
    let harness = harness(vec![device(LIVING_ROOM, 2, false, playing_state())], WIDE);
    assert!(
        harness
            .query_by_label(english(Text::DiracDetails))
            .is_none()
    );
    assert!(harness.query_by_label(english(Text::Inputs)).is_some());
}

/// `living_room` at the smallest window, with the given label style.
fn smallest_header(language: Language, labels: &str) -> Harness<'static, Fixture> {
    let folder = tempfile::tempdir().expect("temporary folder");
    let state = format!("{RECEIVER_TABS_STATE}\n[appearance]\nlabels = \"{labels}\"\n");
    std::fs::write(folder.path().join("denon-desktop.state.toml"), state).expect("write");
    let mut harness = harness_in(
        vec![living_room()],
        language,
        SMALLEST_WINDOW,
        folder.path(),
    );
    harness.state_mut()._state_folder = Some(folder);
    harness
}

/// Spelled out, the buttons did not fit beside the receiver tab and were drawn past the window's
/// left edge: the ones without room go into the device menu instead, the last first.
#[test]
fn setup_windows_that_do_not_fit_move_into_the_menu() {
    for language in [Language::English, Language::German] {
        let mut harness = smallest_header(language, "text");
        let tab = harness.get_by_label(LIVING_ROOM).rect();
        let mut in_header = 0;
        for text in SETUP_WINDOWS {
            let Some(button) = harness.query_by_label(tr(language, text)) else {
                break;
            };
            let left = button.rect().left();
            assert!(left >= tab.right(), "{language:?} {text:?} at {left}");
            in_header += 1;
        }
        let in_menu = &SETUP_WINDOWS[in_header..];
        assert!(!in_menu.is_empty(), "{language:?}");
        for text in in_menu {
            let button = harness.query_by_label(tr(language, *text));
            assert!(button.is_none(), "{language:?} {text:?} in the header");
        }
        harness.get_by_label(tr(language, Text::DeviceMenu)).click();
        harness.run_steps(SETTLE_FRAMES);
        for text in SETUP_WINDOWS {
            let listed = harness.query_by_label(tr(language, text));
            assert!(listed.is_some(), "{language:?} {text:?} once");
        }
    }
}

#[test]
fn setup_symbols_fit_the_smallest_window() {
    let always = SETUP_WINDOWS
        .into_iter()
        .filter(|text| *text != Text::OverviewOpen);
    for language in [Language::English, Language::German] {
        let harness = smallest_header(language, "symbols_and_text");
        let tab = harness.get_by_label(LIVING_ROOM).rect();
        for text in always.clone() {
            let rect = harness
                .get_by_role_and_label(Role::Button, tr(language, text))
                .rect();
            let inside = rect.left() >= tab.right() && rect.right() <= SMALLEST_WINDOW.x;
            assert!(inside, "{language:?} {text:?} at {rect:?}");
        }
    }
}

#[test]
fn dirac_details_are_requested_and_shown() {
    let mut harness = harness(vec![living_room()], WIDE);
    harness.get_by_label(english(Text::DiracDetails)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state_mut().dashboard.take_dirac_read_request(),
        Some(LIVING_ROOM.to_owned())
    );
    assert!(
        harness
            .query_by_label(english(Text::DiracDetailsReading))
            .is_some()
    );

    let slot = DiracSlot {
        index: 1,
        name: "Movie".to_owned(),
        filter_type: "Bass Control".to_owned(),
        gains_delays: vec![DiracChannel {
            index: 2,
            gain_db: -1.5,
            delay_ms: 2.25,
        }],
    };
    harness.state_mut().devices[0].dirac_details = Some(DiracDetails::Read(vec![slot]));
    harness.run_steps(SETTLE_FRAMES);
    for label in ["Movie", "Bass Control", "-1.5 dB", "2.25 ms"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
    harness.state_mut().devices[0].dirac_details = Some(DiracDetails::Failed);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::DiracDetailsUnavailable))
            .is_some()
    );
}

/// The dialog behind the header button or menu entry `open`, in the smallest window.
fn dialog_in_the_smallest_window(model: DeviceModel, open: Text) -> Harness<'static, Fixture> {
    let mut harness = harness(vec![model], SMALLEST_WINDOW);
    if harness.query_by_label(english(open)).is_none() {
        harness.get_by_label(english(Text::DeviceMenu)).click();
        harness.run_steps(SETTLE_FRAMES);
    }
    harness.get_by_label(english(open)).scroll_to_me();
    harness.run_steps(SCROLL_FRAMES);
    harness.get_by_label(english(open)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness
}

fn close_button_is_inside(harness: &Harness<'_, Fixture>, case: &str) {
    let window = Rect::from_min_size(Pos2::ZERO, SMALLEST_WINDOW);
    let close = harness
        .get_by_role_and_label(Role::Button, english(Text::Close))
        .rect();
    assert!(window.contains_rect(close), "{case}: {close:?}");
}

/// The speaker setup's list alone was higher than the smallest window: Close was cut off.
#[test]
fn speaker_setup_fits_the_smallest_window() {
    let model = with_speaker_setup(Some(speaker_layout()));
    let harness = dialog_in_the_smallest_window(model, Text::SpeakerSetup);
    close_button_is_inside(&harness, "speaker setup");
}

#[test]
fn dirac_details_fit_the_smallest_window() {
    let channel = |index| DiracChannel {
        index,
        gain_db: -1.5,
        delay_ms: 2.25,
    };
    let slot = DiracSlot {
        index: 1,
        name: "Movie".to_owned(),
        filter_type: "Bass Control".to_owned(),
        gains_delays: (0..30).map(channel).collect(),
    };
    let mut model = living_room();
    model.dirac_details = Some(DiracDetails::Read(vec![slot]));
    let harness = dialog_in_the_smallest_window(model, Text::DiracDetails);
    close_button_is_inside(&harness, "Dirac details");
}

#[test]
fn library_fits_the_smallest_window() {
    let names: Vec<String> = (0..40).map(|place| format!("Station {place}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut model = living_room();
    model.library = Some(read_favourites(&names));
    let mut harness = dialog_in_the_smallest_window(model, Text::Library);
    close_button_is_inside(&harness, "favourites");

    let entries = names
        .iter()
        .map(|name| browse_entry(name, BrowseEntryKind::Station))
        .collect();
    let fixture = harness.state_mut();
    fixture.devices[0].library = None;
    fixture.devices[0].sources = Some(read_level(tunein(), entries, 40));
    harness.run_steps(SETTLE_FRAMES);
    close_button_is_inside(&harness, "sources");
}

#[test]
fn the_library_shows_rows_in_every_window_size() {
    for size in [FIRST_WINDOW, SMALLEST_WINDOW, SMALLEST_WINDOW_ZOOMED] {
        let mut model = living_room();
        model.library = Some(many_favourites());
        let mut harness = harness(vec![model], size);
        harness.get_by_label(english(Text::Library)).scroll_to_me();
        harness.run_steps(SCROLL_FRAMES);
        harness.get_by_label(english(Text::Library)).click();
        harness.run_steps(SETTLE_FRAMES);
        let area = library_area(&harness);
        let screen = harness.ctx.content_rect();
        assert!(screen.contains_rect(area), "{size}: {area}");
        let row = harness.get_by_label("Station 1").rect();
        assert!(area.contains_rect(row), "{size}: {row} in {area}");

        // The path and the search leave the rows less room.
        let stations =
            ["Station 0", "Station 1"].map(|name| browse_entry(name, BrowseEntryKind::Station));
        let fixture = harness.state_mut();
        fixture.devices[0].library = None;
        fixture.devices[0].sources = Some(read_level(tunein(), stations.to_vec(), 2));
        harness.run_steps(SETTLE_FRAMES);
        let area = library_area(&harness);
        let row = harness.get_by_label("Station 0").rect();
        assert!(area.contains_rect(row), "{size}, a source: {row} in {area}");
    }
}

#[test]
fn the_library_opens_as_high_as_meant() {
    let mut model = living_room();
    model.library = Some(many_favourites());
    let mut harness = harness(vec![model], Vec2::new(1400.0, 900.0));
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    let height = library_area(&harness).height();
    assert!((height - 520.0).abs() <= 1.0, "{height}");
}

/// The arrow keys went on to a button of the dashboard hidden under the window, and Enter
/// pressed it.
#[test]
fn the_arrow_keys_stay_in_the_library() {
    let mut model = player();
    model.library = Some(many_favourites());
    let mut harness = header_harness(vec![model], FIRST_WINDOW);
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label("Station 0").focus();
    harness.run_steps(SETTLE_FRAMES);
    let mut press = |key: Key, focused: &str| {
        harness.key_press(key);
        harness.run_steps(SCROLL_FRAMES);
        let widget = harness.get_by_label(focused);
        assert!(widget.is_focused(), "{key:?} to {focused}");
        assert!(
            library_area(&harness).contains_rect(widget.rect()),
            "{focused}"
        );
    };
    for place in 1..14 {
        press(Key::ArrowDown, &format!("Station {place}"));
    }
    let bin = |name: &str| for_entry(Text::RemoveFavourite, name);
    press(Key::ArrowRight, &bin("Station 13"));
    press(Key::ArrowRight, &bin("Station 13"));
    press(Key::ArrowUp, &bin("Station 12"));
    press(Key::ArrowLeft, "Station 12");
    for place in (0..12).rev() {
        press(Key::ArrowUp, &format!("Station {place}"));
    }
}

/// The bins above the rows on screen are scrolled to like the rows.
#[test]
fn shift_tab_walks_back_through_a_scrolled_library() {
    let mut harness = library_harness(playing_state(), many_favourites());
    harness.get_by_label("Station 0").focus();
    harness.run_steps(SETTLE_FRAMES);
    for _ in 0..26 {
        harness.key_press(Key::Tab);
        harness.run_steps(SCROLL_FRAMES);
    }
    for place in (0..13).rev() {
        let bin = for_entry(Text::RemoveFavourite, &format!("Station {place}"));
        for name in [bin, format!("Station {place}")] {
            harness.key_press_modifiers(eframe::egui::Modifiers::SHIFT, Key::Tab);
            harness.run_steps(SCROLL_FRAMES);
            let widget = harness.get_by_label(&name);
            assert!(widget.is_focused(), "{name}");
            assert!(
                library_area(&harness).contains_rect(widget.rect()),
                "{name}"
            );
        }
    }
}

/// The entry pressed is gone once the next list shows, and Tab began at the app's first button.
#[test]
fn the_keyboard_goes_on_in_the_list_it_opened() {
    let folder = BrowseEntry {
        container: true,
        playable: false,
        ..browse_entry("Trending", BrowseEntryKind::Container)
    };
    let mut harness = sources_harness(playing_state(), read_level(tunein(), vec![folder], 1));
    harness.get_by_label("Trending").focus();
    harness.run_steps(SETTLE_FRAMES);
    harness.key_press(Key::Enter);
    harness.run_steps(SETTLE_FRAMES);
    let read = take_sources_read(&mut harness).expect("the folder opens");
    harness.state_mut().devices[0].sources = Some(SourcesView::reading(&read));
    harness.run_steps(SETTLE_FRAMES);
    let station =
        |place: usize| browse_entry(&format!("Station {place}"), BrowseEntryKind::Station);
    let first_page: Vec<_> = (0..3).map(station).collect();
    harness.state_mut().devices[0].sources = Some(read_level(trending(), first_page, 6));
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.get_by_label("Station 0").is_focused(),
        "the folder's first entry"
    );

    harness.get_by_label(english(Text::SourcesLoadMore)).focus();
    harness.run_steps(SETTLE_FRAMES);
    harness.key_press(Key::Enter);
    harness.run_steps(SETTLE_FRAMES);
    let more = take_sources_read(&mut harness).expect("the next page is read");
    begin_read(&mut harness.state_mut().devices[0].sources, &more);
    harness.run_steps(SETTLE_FRAMES);
    let all: Vec<_> = (0..6).map(station).collect();
    harness.state_mut().devices[0].sources = Some(read_level(trending(), all, 6));
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.get_by_label("Station 3").is_focused(),
        "the first new entry"
    );
}

/// Only the keyboard's place moves on: after a click nothing is marked.
#[test]
fn a_clicked_folder_marks_no_entry() {
    let folder = BrowseEntry {
        container: true,
        playable: false,
        ..browse_entry("Trending", BrowseEntryKind::Container)
    };
    let mut harness = sources_harness(playing_state(), read_level(tunein(), vec![folder], 1));
    harness.get_by_label("Trending").click();
    harness.run_steps(SETTLE_FRAMES);
    let stations = vec![browse_entry("Station 0", BrowseEntryKind::Station)];
    harness.state_mut().devices[0].sources = Some(read_level(trending(), stations, 1));
    harness.run_steps(SETTLE_FRAMES);
    assert!(!harness.get_by_label("Station 0").is_focused());
}

/// The bins stand close together, and a favourite removed by mistake is gone.
#[test]
fn the_question_before_removing_names_the_favourite() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning", "Evening"]));
    let remove = for_entry(Text::RemoveFavourite, "Evening");
    harness.get_by_label(&remove).click();
    harness.run_steps(SETTLE_FRAMES);
    let question = format!("Evening\n{}", english(Text::RemoveFavouriteQuestion));
    assert!(harness.query_by_label(&question).is_some());
}

/// The other receiver's list opened where the first one was scrolled to.
#[test]
fn another_receivers_library_starts_at_its_top() {
    let models = [LIVING_ROOM, STUDIO].map(|name| {
        let mut model = device(name, 2, true, playing_state());
        model.library = Some(many_favourites());
        model
    });
    let mut harness = harness(models.to_vec(), WIDE);
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label("Station 0").focus();
    harness.run_steps(SETTLE_FRAMES);
    for _ in 0..26 {
        harness.key_press(Key::Tab);
        harness.run_steps(SCROLL_FRAMES);
    }
    assert!(harness.query_by_label("Station 0").is_none(), "scrolled");
    harness.get_by_label(STUDIO).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("Station 0").is_some());
}

/// The same sentence above the tabs and in the Dirac details.
#[test]
fn filters_at_risk_are_named_on_the_dashboard_and_in_the_dirac_details() {
    let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
    let mut model = living_room();
    model.state.device.details.insert(preset.kind(), preset);
    let warning = english(Text::DiracFiltersAtRisk);
    let shown = |harness: &Harness<'_, Fixture>| harness.query_all_by_label(warning).count();
    assert_eq!(shown(&harness(vec![model.clone()], WIDE)), 0);

    model.state.audio.dirac_layout_changed = BTreeMap::from([(SpeakerPreset::Two, true)]);
    let narrow = harness(vec![model.clone()], SMALLEST_WINDOW);
    let line = narrow.get_by_label(warning).rect();
    assert!(line.right() <= SMALLEST_WINDOW.x, "{line:?}");
    let mut harness = harness(vec![model], WIDE);
    assert_eq!(shown(&harness), 1);
    harness.get_by_label(english(Text::DiracDetails)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(shown(&harness), 2);
}

#[test]
fn missing_dirac_details_still_show_the_known_slots() {
    let mut living_room = living_room();
    living_room.state.audio.dirac_slots = BTreeMap::from([(
        1,
        DiracSlotState {
            name: Some("Evening".to_owned()),
            filter_loaded: Some(true),
            filter_type: Some("Example Filter".to_owned()),
        },
    )]);
    let mut harness = harness(vec![living_room], WIDE);
    harness.get_by_label(english(Text::DiracDetails)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("Example Filter").is_none());
    harness.state_mut().devices[0].dirac_details = Some(DiracDetails::Missing);
    harness.run_steps(SETTLE_FRAMES);
    for label in [
        english(Text::DiracDetailsMissing),
        "Evening",
        "Example Filter",
    ] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn audyssey_values_say_when_audyssey_is_not_calibrated() {
    let mut state = playing_state();
    state.audio.audyssey_calibrated = Some(false);
    state.audio.dynamic_eq = Some(false);
    let harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    assert!(
        harness
            .query_by_label(english(Text::AudysseyNotCalibrated))
            .is_some()
    );
    // One sentence instead of seven values nobody can change.
    assert!(harness.query_by_label(english(Text::DynamicEq)).is_none());
    let calibrated = {
        let mut state = playing_state();
        state.audio.audyssey_calibrated = Some(true);
        harness_for_on(Text::TabSound, state)
    };
    assert!(
        calibrated
            .query_by_label(english(Text::AudysseyNotCalibrated))
            .is_none()
    );
}

fn harness_for_on(tab: Text, state: ReceiverState) -> Harness<'static, Fixture> {
    harness_on(tab, vec![device(LIVING_ROOM, 2, true, state)], WIDE)
}

fn harness_for(state: ReceiverState) -> Harness<'static, Fixture> {
    harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE)
}

/// The menu of a PCM 5.1 signal (measured 2026-10-23), Multi Ch In active in Movie.
const PCM_MENU: &str =
    include_str!("../../denon-protocol/tests/fixtures/telnet/x3800h_sound_mode_menu.txt");

fn with_sound_mode_menu() -> DeviceModel {
    let entries = PCM_MENU
        .lines()
        .filter_map(|line| line.strip_prefix("OPSMLALL "))
        .filter(|entry| *entry != "END")
        .map(|entry| SoundModeMenuEntry {
            category: SoundModeCategory::from_token(&entry[..3]),
            number: entry[3..5].parse().unwrap(),
            active: &entry[5..6] == "1",
            name: entry[6..].to_owned(),
        })
        .collect();
    let mut state = playing_state();
    state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::MultiChIn));
    state.audio.sound_mode_menu = Some(SoundModeMenu {
        entries,
        category: Some(SoundModeCategory::Known(KnownSoundModeCategory::Movie)),
    });
    device(LIVING_ROOM, 2, true, state)
}

fn open_sound_mode_picker(harness: &mut Harness<'_, Fixture>) {
    let label = english(Text::SoundMode);
    harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|text| text == label)
        })
        .expect("sound mode drop-down")
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

#[test]
fn sound_mode_shows_the_active_menu_name() {
    let harness = harness(vec![with_sound_mode_menu()], WIDE);
    let label = english(Text::SoundMode);
    let combo = harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|text| text == label)
        })
        .expect("sound mode drop-down");
    assert_eq!(
        combo.accesskit_node().value().as_deref(),
        Some("Multi Ch In")
    );
}

/// The receiver takes no sound mode then, and the menu does not list All Zone Stereo.
#[test]
fn the_sound_mode_is_greyed_with_a_hint_while_all_zone_stereo_runs() {
    let hint = english(Text::ReasonAllZoneStereoRuns);
    let running = |mut device: DeviceModel| {
        device.state.audio.sound_mode = Some(SoundMode::from_token("ALL ZONE STEREO"));
        device
    };
    for tab in [Text::TabListen, Text::TabSound] {
        for device in [with_sound_mode_menu(), living_room()] {
            let stopped = harness_on(tab, vec![device.clone()], WIDE);
            let is_greyed = |harness: &Harness<'_, Fixture>| {
                let label = english(Text::SoundMode);
                let combo = harness.get_by_role_and_label(Role::ComboBox, label);
                combo.accesskit_node().is_disabled()
            };
            assert!(!is_greyed(&stopped), "{tab:?}");
            let mut harness = harness_on(tab, vec![running(device)], WIDE);
            let name = english(Text::AllZoneStereo);
            assert_eq!(shown_sound_mode(&harness).as_deref(), Some(name));
            assert!(is_greyed(&harness), "{tab:?}");
            // The hint also names the row for screen readers, so it is there without the pointer.
            let hints = |harness: &Harness<'_, Fixture>| harness.query_all_by_label(hint).count();
            let before = hints(&harness);
            harness
                .get_by_role_and_label(Role::ComboBox, english(Text::SoundMode))
                .hover();
            harness.run_steps(SETTLE_FRAMES);
            assert!(hints(&harness) > before, "{tab:?}");
        }
    }
}

#[test]
fn the_zone2_source_is_greyed_with_a_hint_while_all_zone_stereo_stops() {
    let kind = SetupValueKind::AllZoneStereo;
    let hint = english(Text::HistoryUndoWaiting);
    let mut model = living_room();
    tell_setup_value(&mut model, kind, "ON");
    for stops in [false, true] {
        if stops {
            let stop = setup_set(kind, "OFF");
            let outcome = model.submit(&stop, Origin::Click, 0.0, CLOCK, false);
            assert!(outcome.request().is_some());
        }
        let mut harness = harness_on(Text::TabZone2, vec![model.clone()], WIDE);
        let source = |harness: &Harness<'_, Fixture>| {
            let label = english(Text::Source);
            let combo = harness.get_by_role_and_label(Role::ComboBox, label);
            (combo.accesskit_node().is_disabled(), combo.rect().center())
        };
        let (is_greyed, place) = source(&harness);
        assert_eq!(is_greyed, stops);
        let hints = |harness: &Harness<'_, Fixture>| harness.query_all_by_label(hint).count();
        let before = hints(&harness);
        harness.hover_at(place);
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(hints(&harness) > before, stops);
    }
}

/// The menu the receiver sends while All Zone Stereo runs marks "Multi Ch Stereo".
fn with_the_menu_of_all_zone_stereo(reported: &str) -> DeviceModel {
    let mut device = with_sound_mode_menu();
    let audio = &mut device.state.audio;
    audio.sound_mode = Some(SoundMode::from_token(reported));
    let menu = audio.sound_mode_menu.as_mut().expect("a menu");
    let movie = SoundModeCategory::Known(KnownSoundModeCategory::Movie);
    for entry in &mut menu.entries {
        entry.active = entry.category == movie && entry.name == "Multi Ch Stereo";
    }
    device
}

fn shown_sound_mode(harness: &Harness<'_, Fixture>) -> Option<String> {
    let label = english(Text::SoundMode);
    let rows = harness.get_all_by_role(Role::ComboBox);
    rows.map(|node| node.accesskit_node())
        .find(|node| node.label().is_some_and(|text| text == label))
        .and_then(|node| node.value())
}

/// The new menu ends about 1.5 s after the line with the new mode.
#[test]
fn a_menu_older_than_the_sound_mode_does_not_name_it() {
    let stopped = harness(vec![with_the_menu_of_all_zone_stereo("STEREO")], WIDE);
    assert_eq!(shown_sound_mode(&stopped).as_deref(), Some("STEREO"));
    let chosen = harness(vec![with_the_menu_of_all_zone_stereo("MCH STEREO")], WIDE);
    assert_eq!(
        shown_sound_mode(&chosen).as_deref(),
        Some("Multi Ch Stereo")
    );

    let mut unmapped = with_the_menu_of_all_zone_stereo("STEREO");
    let menu = unmapped.state.audio.sound_mode_menu.as_mut().unwrap();
    let active = menu.entries.iter_mut().find(|entry| entry.active).unwrap();
    active.name = "Mehrkanal Stereo".to_owned();
    let unmapped = harness(vec![unmapped], WIDE);
    assert_eq!(
        shown_sound_mode(&unmapped).as_deref(),
        Some("Mehrkanal Stereo")
    );
}

/// The menu shown is the old source's until the new one's arrived. The fixed list names modes
/// every source takes, so it stays usable.
#[test]
fn the_sound_mode_menu_is_greyed_while_the_source_is_switched() {
    let label = english(Text::SoundMode);
    let is_greyed = |model: DeviceModel| {
        harness(vec![model], WIDE)
            .get_all_by_role(Role::ComboBox)
            .map(|node| node.accesskit_node())
            .find(|node| node.label().is_some_and(|text| text == label))
            .expect("sound mode drop-down")
            .is_disabled()
    };
    let switching = |mut model: DeviceModel| {
        let source = Action::Source("TV".to_owned());
        let outcome = model.submit(&source, Origin::Click, 0.0, CLOCK, false);
        assert!(outcome.request().is_some(), "{outcome:?}");
        model
    };
    assert!(!is_greyed(with_sound_mode_menu()));
    assert!(is_greyed(switching(with_sound_mode_menu())));
    assert!(!is_greyed(switching(living_room())));
}

/// Opened before the source changed, the list took a choice that was then dropped.
#[test]
fn an_open_sound_mode_menu_closes_when_the_source_is_switched() {
    let mut harness = harness(vec![with_sound_mode_menu()], WIDE);
    open_sound_mode_picker(&mut harness);
    assert!(harness.query_by_label("Multi In + DSurr").is_some());
    let source = Action::Source("TV".to_owned());
    harness.state_mut().devices[0].submit(&source, Origin::Click, 0.0, CLOCK, false);
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("Multi In + DSurr").is_none());
}

#[test]
fn category_button_changes_list_without_command() {
    let mut harness = harness(vec![with_sound_mode_menu()], WIDE);
    open_sound_mode_picker(&mut harness);
    assert!(harness.query_by_label("Rock Arena").is_none());
    harness
        .get_by_label(english(Text::SoundCategoryMusic))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("Rock Arena").is_some());
    assert!(harness.state().actions.is_empty());
}

#[test]
fn choosing_a_menu_entry_sends_it() {
    let mut harness = harness(vec![with_sound_mode_menu()], WIDE);
    open_sound_mode_picker(&mut harness);
    harness.get_by_label("Multi In + DSurr").click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::SoundModeEntry {
                category: KnownSoundModeCategory::Movie,
                name: "Multi In + DSurr".to_owned(),
            }
        )]
    );
}

#[test]
fn choosing_active_entry_is_silent() {
    let mut harness = harness(vec![with_sound_mode_menu()], WIDE);
    open_sound_mode_picker(&mut harness);
    let active = harness
        .get_all_by_label("Multi Ch In")
        .last()
        .expect("listed");
    active.click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.is_empty());
}

#[test]
fn menu_entries_sit_under_their_group() {
    let mut harness = harness(vec![with_sound_mode_menu()], WIDE);
    open_sound_mode_picker(&mut harness);
    let top = |label: &str| harness.get_by_label(label).rect().top();
    let multi_channel = top(english(Text::SoundGroupMultiChannelInput));
    let other = top(english(Text::SoundGroupOther));
    assert!(multi_channel < top("Multi In + DSurr"));
    assert!(top("Multi In + DSurr") < other);
    assert!(other < top("Multi In + Neural:X"));
}

#[test]
fn fallback_list_without_menu() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_sound_mode_picker(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::SoundCategoryMovie))
            .is_none()
    );
    assert!(harness.query_by_label("ROCK ARENA").is_some());
}

/// Without the receiver's menu only the modes it takes as a direct set are offered: the others
/// are ignored or land on another mode.
#[test]
fn fallback_list_offers_only_directly_settable_modes() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_sound_mode_picker(&mut harness);
    assert!(harness.query_by_label("MCH STEREO").is_some());
    assert!(harness.query_by_label("MULTI CH IN").is_none());
    assert!(harness.query_by_label("NEURAL:X").is_none());
}

fn speaker_layout() -> SpeakerLayout {
    SpeakerLayout {
        unit: DistanceUnit::Milliseconds,
        maximum_milliseconds: 50,
        channels: vec![
            KnownChannel::FrontLeft,
            KnownChannel::FrontRight,
            KnownChannel::SurroundLeft,
            KnownChannel::SurroundRight,
        ],
    }
}

/// `living_room` with a speaker setup read: levels and distances of every channel, SL at 4.0 ms.
fn with_speaker_setup(layout: Option<SpeakerLayout>) -> DeviceModel {
    let mut model = living_room();
    let setup = &mut model.state.speaker_setup;
    for channel in KnownChannel::ALL {
        let flat = ChannelLevel::from_decibels(0.0).unwrap();
        setup.levels.insert(Channel::Known(*channel), flat);
        setup.distances.insert(Channel::Known(*channel), 300);
    }
    setup
        .distances
        .insert(Channel::Known(KnownChannel::SurroundLeft), 40);
    let eighty = CrossoverSetting::Hertz(80);
    setup.crossovers.insert(CrossoverGroup::Front, eighty);
    setup.crossovers.insert(CrossoverGroup::Center, eighty);
    model.speaker_setup_details = Some(speaker_read(layout));
    model
}

fn open_speaker_setup(harness: &mut Harness<'_, Fixture>) {
    harness.get_by_label(english(Text::SpeakerSetup)).click();
    harness.run_steps(SETTLE_FRAMES);
}

fn row_label(channel: KnownChannel, text: Text) -> String {
    format!("{} {}", channel.token(), english(text))
}

#[test]
fn speaker_setup_is_requested_and_shown() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_speaker_setup(&mut harness);
    assert_eq!(
        harness
            .state_mut()
            .dashboard
            .take_speaker_setup_read_request(),
        Some(LIVING_ROOM.to_owned())
    );
    assert!(
        harness
            .query_by_label(english(Text::SpeakerSetupReading))
            .is_some()
    );
    harness.state_mut().devices[0].speaker_setup_details = Some(SpeakerSetupDetails::Failed);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::SpeakerSetupUnavailable))
            .is_some()
    );
}

#[test]
fn speaker_setup_dialog_lists_present_speakers() {
    let mut harness = harness(vec![with_speaker_setup(Some(speaker_layout()))], WIDE);
    open_speaker_setup(&mut harness);
    for channel in speaker_layout().channels {
        let label = row_label(channel, Text::SpeakerDistance);
        assert!(harness.query_by_label(&label).is_some(), "{label}");
    }
    let center = row_label(KnownChannel::Center, Text::SpeakerDistance);
    assert!(harness.query_by_label(&center).is_none());
    assert!(harness.query_by_label("4.0 ms").is_some());
    // Only the front group has a present speaker.
    assert!(harness.query_by_label("Front").is_some());
    assert!(harness.query_by_label("Center").is_none());
}

/// The dialog showed the receiver's tokens ("CEN NO", "SBK 2SP") instead of its menu words.
#[test]
fn speaker_setup_dialog_shows_the_configuration_in_words() {
    let mut model = with_speaker_setup(Some(speaker_layout()));
    let setup = &mut model.state.speaker_setup;
    for (name, value) in [
        ("CEN", "NO"),
        ("SBK", "NO"),
        ("SWF", "2SP"),
        ("SWM", "DRC"),
        ("SWL", "2FR"),
    ] {
        setup
            .configuration
            .insert(name.to_owned(), value.to_owned());
    }
    setup.surround_back_count = Some("2SP".to_owned());
    let mut harness = harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    assert_eq!(harness.query_all_by_label("No").count(), 2);
    for word in [
        "2 speakers",
        "Directional",
        "Subwoofer layout",
        "Front/back",
        "Surround back",
        "Subwoofer",
    ] {
        assert!(harness.query_by_label(word).is_some(), "{word}");
    }
    assert!(harness.query_by_label("2SP").is_none());
    assert!(harness.query_by_label("CEN").is_none());
}

/// A Full Band group is shown as such; it was never seen set on the receiver, so
/// it offers no frequencies.
#[test]
fn full_band_crossover_is_shown_without_choices() {
    let mut model = with_speaker_setup(Some(speaker_layout()));
    model
        .state
        .speaker_setup
        .crossovers
        .insert(CrossoverGroup::Front, CrossoverSetting::FullBand);
    let mut harness = harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    assert!(harness.query_by_label(english(Text::FullBand)).is_some());
    assert!(!has_combo_in_row(&harness, "Front"));
}

/// With the subwoofer output on LFE a Large speaker plays Full Band, and the receiver's own menu
/// offers it no crossover.
#[test]
fn a_large_speaker_has_a_crossover_to_change_unless_the_subwoofer_output_is_lfe() {
    for (output, is_answered, plays_full_band) in [
        ("LFE", true, true),
        ("L+M", true, false),
        ("LFE", false, false),
    ] {
        let mut model = with_speaker_setup(Some(speaker_layout()));
        let setup = &mut model.state.speaker_setup;
        for (name, value) in [("FRO", "LAR"), ("SWF", "1SP")] {
            let configuration = &mut setup.configuration;
            configuration.insert(name.to_owned(), value.to_owned());
        }
        let stored = CrossoverSetting::Hertz(40);
        setup.crossovers = BTreeMap::from([(CrossoverGroup::Front, stored)]);
        tell_setup_value(&mut model, SetupValueKind::SubwooferOutput, output);
        if is_answered {
            answer_speaker_queries(&mut model, &[SetupQuery::SubwooferOutputX3600h]);
        }
        let mut harness = harness(vec![model], WIDE);
        open_speaker_setup(&mut harness);
        let full_band = harness.query_by_label(english(Text::FullBand)).is_some();
        assert_eq!(full_band, plays_full_band, "{output} {is_answered}");
        let offers_a_choice = harness
            .get_all_by_role(Role::ComboBox)
            .filter_map(|node| node.accesskit_node().value())
            .any(|value| value == "40 Hz");
        assert_eq!(offers_a_choice, !plays_full_band, "{output} {is_answered}");
    }
}

/// The X3600H's crossover menu has no 70 Hz (its page lists 40, 60 and 80 to 250 Hz); the dialog
/// offered every receiver the X3800H's 70 Hz.
#[test]
fn crossover_choices_follow_the_receivers_model() {
    for (model_name, offers_seventy) in [("AVR-X3600H", false), ("AVC-X3800H", true)] {
        let mut model = with_speaker_setup(Some(speaker_layout()));
        model
            .capabilities
            .as_mut()
            .expect("test capabilities")
            .model = model_name.to_owned();
        let mut harness = harness(vec![model], WIDE);
        open_speaker_setup(&mut harness);
        harness
            .get_all_by_role_and_label(Role::ComboBox, "Front")
            .next()
            .expect("the front crossover")
            .click();
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label("60 Hz").is_some(), "{model_name}");
        assert_eq!(
            harness.query_by_label("70 Hz").is_some(),
            offers_seventy,
            "{model_name}"
        );
    }
}

/// The X3800H took both states on 2026-12-24 and kept its Dirac filters.
#[test]
fn speaker_setup_dialog_switches_the_tactile_transducer() {
    let mut model = with_speaker_setup(Some(speaker_layout()));
    model.state.speaker_setup.tactile_transducer.on = Some(false);
    let mut harness = harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    let label = english(Text::TactileTransducer);
    let switch = harness
        .query_by_role_and_label(Role::Switch, label)
        .expect("a switch for the tactile transducer");
    switch.click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), Action::TactileTransducer(true))]
    );
}

/// The speaker setup can be changed under Dirac, with a warning.
#[test]
fn speaker_setup_dialog_warns_under_dirac() {
    let mut harness = harness(vec![with_speaker_setup(Some(speaker_layout()))], WIDE);
    open_speaker_setup(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::DiracCalibrationWarning))
            .is_some()
    );
    let label = row_label(KnownChannel::SurroundLeft, Text::SpeakerDistance);
    assert_eq!(buttons_in_row(&harness, &label), vec![false, false]);
}

#[test]
fn speaker_distance_step_sends_the_next_value() {
    let mut harness = harness(vec![with_speaker_setup(Some(speaker_layout()))], WIDE);
    open_speaker_setup(&mut harness);
    let label = row_label(KnownChannel::SurroundLeft, Text::SpeakerDistance);
    let row = harness.get_by_label(&label).rect();
    let plus = harness
        .get_all_by_role(Role::Button)
        .filter(|button| (button.rect().center().y - row.center().y).abs() < SAME_LINE)
        .max_by(|left, right| left.rect().center().x.total_cmp(&right.rect().center().x))
        .expect("plus button");
    plus.click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.contains(&(
        LIVING_ROOM.to_owned(),
        Action::SpeakerDistance {
            channel: KnownChannel::SurroundLeft,
            raw: 41,
        }
    )));
}

#[test]
fn speaker_setup_without_layout_shows_distances_read_only() {
    let mut harness = harness(vec![with_speaker_setup(None)], WIDE);
    open_speaker_setup(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::DistanceWithoutUnit))
            .is_some()
    );
    let label = row_label(KnownChannel::SurroundLeft, Text::SpeakerDistance);
    assert!(harness.query_by_label(&label).is_some());
    // The raw value without a unit, in a row without steppers.
    assert!(harness.query_by_label("40").is_some());
    assert!(harness.query_by_label("4.0 ms").is_none());
}

/// The X3600H's feet use a 30 cm foot that no feet recording confirmed: its distances are
/// shown in its own feet, without steppers and with a note why.
#[test]
fn feet_without_a_confirmed_conversion_are_shown_only() {
    let layout = SpeakerLayout {
        unit: DistanceUnit::Feet(FeetRatio::ThirtyCentimetres),
        ..speaker_layout()
    };
    let mut harness = harness(vec![with_speaker_setup(Some(layout))], WIDE);
    open_speaker_setup(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::DistanceFeetShownOnly))
            .is_some()
    );
    let label = row_label(KnownChannel::FrontLeft, Text::SpeakerDistance);
    assert!(buttons_in_row(&harness, &label).is_empty(), "no steppers");
    // 300 cm are 10.0 ft with a 30 cm foot, 9.8 ft with the true foot.
    assert!(harness.query_all_by_label("10.0 ft").next().is_some());
}

/// A receiver that answers no speaker setup query gets a plain hint
/// instead of an empty dialog.
#[test]
fn speaker_setup_without_answers_says_so() {
    let mut model = living_room();
    model.speaker_setup_details = Some(speaker_read(None));
    let mut harness = harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::SpeakerSetupEmpty))
            .is_some()
    );
}

/// A speaker setup read that left `unanswered` unanswered.
fn speaker_read_without(
    layout: Option<SpeakerLayout>,
    unanswered: &[SpeakerSetupKind],
) -> SpeakerSetupDetails {
    let answered = SpeakerSetupKind::ALL
        .into_iter()
        .filter(|kind| !unanswered.contains(kind))
        .map(QueryTarget::SpeakerSetup)
        .collect();
    SpeakerSetupDetails::Read(SpeakerSetupRead { layout, answered })
}

/// The read left the distances and crossovers unanswered, yet the dialog showed the values known
/// before as read and stepped from them.
#[test]
fn a_speaker_value_of_an_unanswered_list_is_not_read_and_cannot_be_changed() {
    let mut model = with_speaker_setup(Some(speaker_layout()));
    let unanswered = [SpeakerSetupKind::Distances, SpeakerSetupKind::Crossovers];
    model.speaker_setup_details = Some(speaker_read_without(Some(speaker_layout()), &unanswered));
    let mut harness = harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    let distance = row_label(KnownChannel::SurroundLeft, Text::SpeakerDistance);
    assert_eq!(
        buttons_in_row(&harness, &distance),
        vec![true, true],
        "an unread distance cannot be stepped"
    );
    assert!(
        harness.query_by_label("4.0 ms").is_none(),
        "not shown as read"
    );
    assert!(
        harness
            .query_all_by_label(english(Text::SetupNotRead))
            .next()
            .is_some()
    );
    assert!(!has_combo_in_row(&harness, "Front"), "no crossover choice");
    let level = row_label(KnownChannel::SurroundLeft, Text::SpeakerLevel);
    assert_eq!(
        buttons_in_row(&harness, &level),
        vec![false, false],
        "an answered list stays changeable"
    );
}

/// The `+` and `−` buttons on the line of `label`, by their text, with "disabled".
fn step_buttons(harness: &Harness<'_, Fixture>, label: &str) -> Vec<(String, bool)> {
    let row = harness.get_by_label(label).rect();
    harness
        .get_all_by_role(Role::Button)
        .filter(|button| (button.rect().center().y - row.center().y).abs() < SAME_LINE)
        .map(|button| {
            let node = button.accesskit_node();
            (
                node.label().unwrap_or_default().to_owned(),
                node.is_disabled(),
            )
        })
        .collect()
}

/// At +12 dB the level stepper offers only "down".
#[test]
fn zone2_level_stepper_stops_at_the_range_end() {
    let mut state = playing_state();
    state.zone2_settings.front_left = Some(12);
    let harness = harness_on(
        Text::TabZone2,
        vec![device(LIVING_ROOM, 2, true, state)],
        WIDE,
    );
    let mut buttons = step_buttons(&harness, english(Text::FrontLeft));
    buttons.sort();
    assert_eq!(
        buttons,
        [("+".to_owned(), true), ("\u{2212}".to_owned(), false)]
    );
}

fn playback_state(state: PlayState, kind: MediaKind) -> ReceiverState {
    let mut receiver = playing_state();
    receiver.media = Some(NowPlaying {
        song: Some("SONG_TITLE".to_owned()),
        kind: Some(kind),
        queue_id: Some(2),
        ..NowPlaying::default()
    });
    receiver.playback = Some(HeosPlayback {
        state,
        mode: Some(PlayMode {
            repeat: Repeat::Off,
            shuffle: false,
        }),
        progress: Some(Progress {
            position: Duration::from_secs(198),
            duration: Some(Duration::from_secs(245)),
        }),
        ..HeosPlayback::default()
    });
    receiver
}

fn button_disabled(harness: &Harness<'_, Fixture>, label: &str) -> bool {
    harness
        .get_all_by_role_and_label(Role::Button, label)
        .next()
        .expect("button")
        .accesskit_node()
        .is_disabled()
}

fn repeat_label(value: Text) -> String {
    format!("{}: {}", english(Text::Repeat), english(value))
}

#[test]
fn playback_row_sends_pause_while_playing() {
    let state = playback_state(PlayState::Play, MediaKind::Track);
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(harness.query_by_label(english(Text::Play)).is_none());
    harness.get_by_label(english(Text::Pause)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions.last(),
        Some(&(
            LIVING_ROOM.to_owned(),
            Action::Playback(PlaybackCommand::Pause)
        ))
    );
}

/// HEOS passes through `unknown` between pause and play.
#[test]
fn unknown_state_shows_play() {
    let state = playback_state(PlayState::Unknown("unknown".to_owned()), MediaKind::Track);
    let harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(harness.query_by_label(english(Text::Play)).is_some());
    assert!(harness.query_by_label(english(Text::Pause)).is_none());
    assert!(!button_disabled(&harness, english(Text::Play)));
}

#[test]
fn next_and_previous_are_disabled_for_a_station() {
    let state = playback_state(PlayState::Play, MediaKind::Station);
    let harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(button_disabled(&harness, english(Text::Next)));
    assert!(button_disabled(&harness, english(Text::Previous)));
    assert!(!button_disabled(&harness, english(Text::Stop)));
    assert!(
        harness
            .query_by_label(english(Text::NotForStation))
            .is_some()
    );
}

#[test]
fn repeat_cycles_off_all_one() {
    let steps = [
        (Repeat::Off, Text::RepeatOff, Repeat::All),
        (Repeat::All, Text::RepeatAll, Repeat::One),
        (Repeat::One, Text::RepeatOne, Repeat::Off),
    ];
    for (current, shown, next) in steps {
        let mut state = playback_state(PlayState::Play, MediaKind::Track);
        if let Some(playback) = state.playback.as_mut() {
            playback.mode = Some(PlayMode {
                repeat: current,
                shuffle: false,
            });
        }
        let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
        harness.get_by_label(&repeat_label(shown)).click();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(
            harness.state().actions.last(),
            Some(&(
                LIVING_ROOM.to_owned(),
                Action::Playback(PlaybackCommand::SetRepeat(next))
            )),
            "{current:?}"
        );
    }
}

#[test]
fn shuffle_button_toggles_the_mode() {
    for (current, shown, next) in [(false, "off", true), (true, "on", false)] {
        let mut state = playback_state(PlayState::Play, MediaKind::Track);
        if let Some(playback) = state.playback.as_mut() {
            playback.mode = Some(PlayMode {
                repeat: Repeat::Off,
                shuffle: current,
            });
        }
        let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
        harness
            .get_by_label(&format!("{}: {shown}", english(Text::Shuffle)))
            .click();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(
            harness.state().actions.last(),
            Some(&(
                LIVING_ROOM.to_owned(),
                Action::Playback(PlaybackCommand::SetShuffle(next))
            )),
            "{current}"
        );
    }
}

#[test]
fn row_is_locked_while_a_command_is_pending() {
    let state = playback_state(PlayState::Play, MediaKind::Track);
    let mut model = device(LIVING_ROOM, 2, true, state);
    model.submit(
        &Action::Playback(PlaybackCommand::Stop),
        Origin::Click,
        0.0,
        CLOCK,
        false,
    );
    let harness = harness(vec![model], WIDE);
    assert!(button_disabled(&harness, english(Text::Pause)));
    assert!(button_disabled(&harness, english(Text::Next)));
    assert!(button_disabled(&harness, &repeat_label(Text::RepeatOff)));
}

/// Entries `SONG_1`..; odd ones name an album. `SONG_2` plays (`playback_state`).
fn queue_state(loaded: usize, count: usize) -> ReceiverState {
    let mut state = playback_state(PlayState::Play, MediaKind::Track);
    if let Some(playback) = state.playback.as_mut() {
        playback.queue = (1..=loaded)
            .map(|index| QueueEntry {
                queue_id: index as i64,
                song: Some(format!("SONG_{index}")),
                artist: Some("ARTIST".to_owned()),
                album: (index % 2 == 1).then(|| "ALBUM".to_owned()),
            })
            .collect();
        playback.queue_count = count;
        playback.queue_complete = loaded == count;
    }
    state
}

fn queue_harness(loaded: usize, count: usize) -> Harness<'static, Fixture> {
    harness(
        vec![device(LIVING_ROOM, 2, true, queue_state(loaded, count))],
        WIDE,
    )
}

fn queue_command(harness: &Harness<'_, Fixture>) -> Option<QueueCommand> {
    harness
        .state()
        .actions
        .iter()
        .rev()
        .find_map(|(_, action)| match action {
            Action::Queue(command) => Some(command.clone()),
            _ => None,
        })
}

fn click_label(harness: &mut Harness<'_, Fixture>, label: &str) {
    let node = harness.get_by_label(label);
    node.scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(label).click();
    harness.run_steps(SETTLE_FRAMES);
}

fn open_entry_menu(harness: &mut Harness<'_, Fixture>, title: &str) {
    click_label(
        harness,
        &format!("{}: {title}", english(Text::QueueEntryActions)),
    );
}

/// Five entries show before the list scrolls, so the card stays short beside the player. egui's
/// row list builds one row beyond the visible ones, so the sixth exists and the seventh does not.
#[test]
fn the_queue_shows_five_entries_before_it_scrolls() {
    let harness = queue_harness(10, 10);
    assert!(harness.query_by_label("SONG_6").is_some());
    assert!(harness.query_by_label("SONG_7").is_none());
}

#[test]
fn queue_rows_show_position_title_and_details() {
    let harness = queue_harness(3, 3);
    assert!(harness.query_by_label("SONG_3").is_some());
    assert_eq!(harness.get_all_by_label("ARTIST · ALBUM").count(), 2);
    assert_eq!(harness.get_all_by_label("ARTIST").count(), 1);
    assert!(harness.query_by_label(&queue_titles_text(3)).is_some());
    let title = harness.get_by_label("SONG_3").rect();
    let position = harness
        .get_all_by_label("3")
        .map(|node| node.rect())
        .find(|rect| rect.y_range().intersects(title.y_range()))
        .expect("position on the title's row");
    assert!(position.right() <= title.left(), "{position:?} {title:?}");
}

fn queue_titles_text(count: usize) -> String {
    format!("{count} {}", english(Text::QueueTitles))
}

#[test]
fn the_playing_entry_is_marked() {
    let harness = queue_harness(3, 3);
    let marks: Vec<Rect> = harness
        .get_all_by_label(QUEUE_PLAYING_MARK)
        .map(|node| node.rect())
        .collect();
    assert_eq!(marks.len(), 1);
    let playing = harness.get_by_label("SONG_2").rect();
    assert!(marks[0].y_range().intersects(playing.y_range()));
}

const QUEUE_PLAYING_MARK: &str = "▶";

#[test]
fn double_click_plays_the_entry() {
    let mut harness = queue_harness(3, 3);
    harness.get_by_label("SONG_3").scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    // The harness advances a quarter second per frame and needs a few frames per click.
    harness
        .ctx
        .options_mut(|options| options.input_options.max_double_click_delay = 2.0);
    harness.get_by_label("SONG_3").click();
    harness.step();
    harness.get_by_label("SONG_3").click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Play { queue_id: 3 })
    );
}

#[test]
fn the_entry_menu_removes_its_entry() {
    let mut harness = queue_harness(3, 3);
    open_entry_menu(&mut harness, "SONG_3");
    click_label(&mut harness, english(Text::QueueRemove));
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Remove { queue_id: 3 })
    );
}

#[test]
fn the_entry_menu_offers_play_next_and_move_to_end() {
    let mut harness = queue_harness(5, 5);
    open_entry_menu(&mut harness, "SONG_5");
    click_label(&mut harness, english(Text::PlayNext));
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Move { queue_id: 5, to: 3 })
    );
    open_entry_menu(&mut harness, "SONG_1");
    click_label(&mut harness, english(Text::QueueMoveToEnd));
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Move { queue_id: 1, to: 5 })
    );
}

#[test]
fn dragging_an_entry_sends_a_move() {
    let mut harness = queue_harness(4, 4);
    harness.get_by_label("SONG_4").scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    let from = harness
        .get_by_label(&handle_label("SONG_4"))
        .rect()
        .center();
    let target = harness.get_by_label("SONG_1").rect();
    let to = eframe::egui::pos2(target.center().x, target.top() + 1.0);
    drag(&mut harness, from, to);
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Move { queue_id: 4, to: 1 })
    );
}

/// Releasing outside the list puts the entry back, as dragging a part does.
#[test]
fn dropping_an_entry_outside_the_list_moves_nothing() {
    let mut harness = queue_harness(4, 4);
    harness.get_by_label("SONG_4").scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    let from = harness
        .get_by_label(&handle_label("SONG_4"))
        .rect()
        .center();
    let outside = harness.get_by_label(&queue_titles_text(4)).rect();
    let to = eframe::egui::pos2(outside.center().x, outside.top() - 40.0);
    drag(&mut harness, from, to);
    assert_eq!(queue_command(&harness), None);
}

#[test]
fn clear_asks_first_and_cancel_sends_nothing() {
    let mut harness = queue_harness(3, 3);
    click_label(&mut harness, english(Text::QueueClear));
    assert!(
        harness
            .query_by_label(english(Text::QueueClearConfirm))
            .is_some()
    );
    click_label(&mut harness, english(Text::Cancel));
    assert_eq!(queue_command(&harness), None);
    click_label(&mut harness, english(Text::QueueClear));
    harness
        .get_all_by_label(english(Text::QueueClear))
        .last()
        .expect("confirm button")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(queue_command(&harness), Some(QueueCommand::Clear));
}

#[test]
fn save_needs_a_name() {
    let mut harness = queue_harness(3, 3);
    click_label(&mut harness, english(Text::QueueSave));
    assert!(button_disabled(&harness, english(Text::QueueSaveConfirm)));
    harness.get_by_role(Role::TextInput).click();
    harness.run_steps(2);
    harness.get_by_role(Role::TextInput).type_text("  Mix ");
    harness.run_steps(SETTLE_FRAMES);
    click_label(&mut harness, english(Text::QueueSaveConfirm));
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Save {
            name: "Mix".to_owned()
        })
    );
}

#[test]
fn an_empty_queue_says_so() {
    let harness = queue_harness(0, 0);
    assert!(harness.query_by_label(english(Text::QueueEmpty)).is_some());
    assert!(button_disabled(&harness, english(Text::QueueClear)));
    assert!(button_disabled(&harness, english(Text::QueueSave)));
}

fn stale_queue_harness(loaded: usize, count: usize) -> Harness<'static, Fixture> {
    let mut state = queue_state(loaded, count);
    if let Some(playback) = state.playback.as_mut() {
        playback.queue_complete = false;
        playback.queue_stale = true;
    }
    harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE)
}

fn asked_to_read_the_queue(harness: &Harness<'_, Fixture>) -> bool {
    harness
        .state()
        .actions
        .iter()
        .any(|(_, action)| *action == Action::ExtendQueue)
}

/// A refused first read leaves the queue unknown; calling it empty would be a guess.
#[test]
fn a_refused_first_queue_read_does_not_say_empty() {
    let mut harness = stale_queue_harness(0, 0);
    assert!(harness.query_by_label(english(Text::QueueEmpty)).is_none());
    assert!(harness.query_by_label(english(Text::QueueUnread)).is_some());
    assert!(!asked_to_read_the_queue(&harness));
    click_label(&mut harness, english(Text::QueueReadAgain));
    assert!(asked_to_read_the_queue(&harness));
}

/// Loading on its own stops after a refusal, so the titles after the loaded ones could not be
/// had any more.
#[test]
fn a_refused_next_page_keeps_the_rows_and_offers_to_read_it_again() {
    let mut model = device(LIVING_ROOM, 2, true, queue_state(4, 10));
    let request = model
        .submit(&Action::ExtendQueue, Origin::Click, 0.0, CLOCK, false)
        .request()
        .expect("a page load");
    let busy = Error::DeviceReported("Busy".to_owned());
    model.on_queue_result(request, Err(busy));
    let mut harness = harness(vec![model], WIDE);
    let missing = harness.query_by_label(english(Text::QueuePageUnread));
    assert!(missing.is_some());
    assert!(!asked_to_read_the_queue(&harness), "asked on its own");
    click_label(&mut harness, english(Text::QueueReadAgain));
    assert!(asked_to_read_the_queue(&harness));
    open_entry_menu(&mut harness, "SONG_3");
    click_label(&mut harness, english(Text::QueueRemove));
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Remove { queue_id: 3 })
    );
}

/// Right after the HEOS connection opens nothing is known of the queue, not even that it is empty.
#[test]
fn a_queue_not_read_yet_does_not_say_empty() {
    let mut state = queue_state(0, 0);
    if let Some(playback) = state.playback.as_mut() {
        playback.queue_complete = false;
    }
    let harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(harness.query_by_label(english(Text::QueueEmpty)).is_none());
    let reading = harness.query_by_label(english(Text::LibraryReading));
    assert!(reading.is_some());
    assert!(!asked_to_read_the_queue(&harness), "it comes by itself");
}

/// Every reported title came without its place, so none can be shown.
#[test]
fn a_queue_without_a_readable_title_does_not_say_empty() {
    let mut state = queue_state(0, 2);
    if let Some(playback) = state.playback.as_mut() {
        playback.queue_complete = true;
    }
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(harness.query_by_label(english(Text::QueueEmpty)).is_none());
    let unreadable = harness.query_by_label(english(Text::QueueUnreadable));
    assert!(unreadable.is_some());
    assert!(!asked_to_read_the_queue(&harness), "asked on its own");
    click_label(&mut harness, english(Text::QueueReadAgain));
    assert!(asked_to_read_the_queue(&harness));
}

/// The music just stopped and nothing said why.
#[test]
fn a_playback_heos_stopped_is_told_with_its_reason() {
    for (language, reason, expected) in [
        (
            Language::German,
            Some("Could Not Download"),
            "HEOS hat die Wiedergabe abgebrochen: Could Not Download",
        ),
        (
            Language::English,
            Some("Could Not Download"),
            "HEOS stopped the playback: Could Not Download",
        ),
        (
            Language::German,
            None,
            "HEOS hat die Wiedergabe abgebrochen",
        ),
    ] {
        let state = playback_state(PlayState::Stop, MediaKind::Track);
        let mut model = device(LIVING_ROOM, 2, true, state);
        let reason = reason.map(str::to_owned);
        model.apply(&Event::PlaybackFailed { reason }, || {
            unreachable!("the state is the same")
        });
        let folder = tempfile::tempdir().expect("temporary folder");
        let harness = harness_in(vec![model], language, WIDE, folder.path());
        assert!(harness.query_by_label(expected).is_some(), "{expected}");
    }
}

/// The list shown is current again after the refusal: there is nothing to read first.
#[test]
fn an_edit_refused_on_a_changed_queue_asks_to_choose_the_title_again() {
    for (stale, expected, other) in [
        (false, Text::QueueChanged, Text::QueueStale),
        (true, Text::QueueStale, Text::QueueChanged),
    ] {
        let mut model = device(LIVING_ROOM, 2, true, queue_state(4, 4));
        let remove = Action::Queue(QueueCommand::Remove { queue_id: 1 });
        let request = model
            .submit(&remove, Origin::Click, 0.0, CLOCK, false)
            .request()
            .expect("an edit");
        model.on_queue_result(request, Err(Error::QueueChanged("moved".to_owned())));
        model.state.playback.as_mut().expect("playback").queue_stale = stale;
        let harness = harness(vec![model], WIDE);
        let shown = |text: Text| harness.query_all_by_label_contains(english(text)).count();
        assert!(shown(expected) > 0, "stale: {stale}");
        assert_eq!(shown(other), 0, "stale: {stale}");
    }
}

/// The old rows stay for orientation, but every write by position, clearing and saving wait for
/// a fresh read.
#[test]
fn a_stale_queue_keeps_its_rows_and_offers_no_writes() {
    let mut harness = stale_queue_harness(4, 4);
    assert!(harness.query_by_label("SONG_1").is_some());
    assert!(harness.query_by_label(english(Text::QueueStale)).is_some());
    let menu = format!("{}: SONG_3", english(Text::QueueEntryActions));
    assert!(button_disabled(&harness, &menu));
    assert!(button_disabled(&harness, &handle_label("SONG_3")));
    assert!(button_disabled(&harness, english(Text::QueueClear)));
    assert!(button_disabled(&harness, english(Text::QueueSave)));
    harness
        .ctx
        .options_mut(|options| options.input_options.max_double_click_delay = 2.0);
    harness.get_by_label("SONG_3").click();
    harness.step();
    harness.get_by_label("SONG_3").click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(queue_command(&harness), None);
    click_label(&mut harness, english(Text::QueueReadAgain));
    assert!(asked_to_read_the_queue(&harness));
}

/// A next page appended during the drag moves no entry, so the drop still counts.
#[test]
fn a_drop_after_more_entries_were_loaded_still_moves() {
    let mut harness = queue_harness(4, 6);
    harness.get_by_label("SONG_4").scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    let from = harness
        .get_by_label(&handle_label("SONG_4"))
        .rect()
        .center();
    let target = harness.get_by_label("SONG_1").rect();
    let to = eframe::egui::pos2(target.center().x, target.top() + 1.0);
    harness.hover_at(from);
    harness.run_steps(2);
    harness.drag_at(from);
    harness.run_steps(2);
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_steps(2);
        if step == 2 {
            let more = queue_state(6, 6).playback.expect("playback").queue;
            let playback = harness.state_mut().devices[0]
                .state
                .playback
                .as_mut()
                .expect("playback");
            playback.queue = more;
            playback.queue_complete = true;
            playback.queue_revision += 1;
        }
    }
    harness.drop_at(to);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Move { queue_id: 4, to: 1 })
    );
}

/// qids are positions: a drop after the queue changed would move the entry now at the
/// dragged place.
#[test]
fn a_drop_after_the_queue_changed_moves_nothing() {
    let mut harness = queue_harness(4, 4);
    harness.get_by_label("SONG_4").scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    let from = harness
        .get_by_label(&handle_label("SONG_4"))
        .rect()
        .center();
    let target = harness.get_by_label("SONG_1").rect();
    let to = eframe::egui::pos2(target.center().x, target.top() + 1.0);
    harness.hover_at(from);
    harness.run_steps(2);
    harness.drag_at(from);
    harness.run_steps(2);
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_steps(2);
        if step == 2 {
            let playback = harness.state_mut().devices[0]
                .state
                .playback
                .as_mut()
                .expect("playback");
            playback.queue[2].song = Some("SONG_4".to_owned());
            playback.queue[3].song = Some("SONG_3".to_owned());
            playback.queue_revision += 1;
        }
    }
    harness.drop_at(to);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(queue_command(&harness), None);
}

/// Another controller replaces the queue by as many other titles.
fn replace_queue(harness: &mut Harness<'_, Fixture>) {
    let playback = harness.state_mut().devices[0]
        .state
        .playback
        .as_mut()
        .expect("playback");
    for entry in &mut playback.queue {
        entry.song = Some(format!("OTHER_{}", entry.queue_id));
    }
    playback.queue_revision += 1;
    playback.queue_content_revision = playback.queue_revision;
    harness.run_steps(SETTLE_FRAMES);
}

/// The menu was opened on a title that is no longer at that place; its choice would hit the
/// title there now.
#[test]
fn an_open_entry_menu_closes_when_the_queue_is_replaced() {
    for choice in [
        Text::QueuePlay,
        Text::PlayNext,
        Text::QueueMoveToEnd,
        Text::QueueRemove,
    ] {
        let mut harness = queue_harness(5, 5);
        open_entry_menu(&mut harness, "SONG_4");
        let offered = harness.get_all_by_role_and_label(Role::Button, english(choice));
        assert!(offered.count() > 0, "{choice:?}");
        replace_queue(&mut harness);
        assert!(harness.query_by_label("OTHER_4").is_some());
        let stays_open = harness.query_by_label(english(Text::QueueRemove)).is_some();
        if stays_open {
            click_label(&mut harness, english(choice));
        }
        assert_eq!(queue_command(&harness), None, "{choice:?}");
        assert!(!stays_open, "{choice:?}");
    }
}

/// Clearing cannot be undone, so the question answers for the queue it was asked about only;
/// saving likewise keeps the queue the user looked at.
#[test]
fn the_clear_and_save_menus_close_when_the_queue_is_replaced() {
    for (button, content) in [
        (Text::QueueClear, Text::QueueClearConfirm),
        (Text::QueueSave, Text::QueueSaveConfirm),
    ] {
        let mut harness = queue_harness(3, 3);
        click_label(&mut harness, english(button));
        assert!(harness.query_by_label(english(content)).is_some());
        replace_queue(&mut harness);
        assert!(
            harness.query_by_label(english(content)).is_none(),
            "{button:?}"
        );
        click_label(&mut harness, english(button));
        assert!(harness.query_by_label(english(content)).is_some());
    }
}

/// Another controller added a title to the queue while the question was open; the answer
/// would have cleared or saved a title the user never saw.
#[test]
fn the_clear_and_save_menus_close_when_an_entry_is_appended_to_a_complete_queue() {
    for (button, content) in [
        (Text::QueueClear, Text::QueueClearConfirm),
        (Text::QueueSave, Text::QueueSaveConfirm),
    ] {
        let mut harness = queue_harness(3, 3);
        click_label(&mut harness, english(button));
        assert!(harness.query_by_label(english(content)).is_some());
        let mut appended = queue_state(4, 4).playback.expect("playback");
        appended.queue_revision += 1;
        appended.queue_content_revision = appended.queue_revision;
        harness.state_mut().devices[0].state.playback = Some(appended);
        harness.run_steps(SETTLE_FRAMES);
        assert!(
            harness.query_by_label(english(content)).is_none(),
            "{button:?}"
        );
    }
}

/// Reading further pages brings titles that were in the queue already.
#[test]
fn the_clear_menu_stays_open_while_further_pages_are_read() {
    let mut harness = queue_harness(3, 5);
    click_label(&mut harness, english(Text::QueueClear));
    let mut paged = queue_state(5, 5).playback.expect("playback");
    paged.queue_revision += 1;
    harness.state_mut().devices[0].state.playback = Some(paged);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::QueueClearConfirm))
            .is_some()
    );
    harness
        .get_all_by_label(english(Text::QueueClear))
        .last()
        .expect("confirm button")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(queue_command(&harness), Some(QueueCommand::Clear));
}

/// A next page appended meanwhile moves no title.
#[test]
fn an_open_entry_menu_stays_when_more_titles_are_loaded() {
    let mut harness = queue_harness(5, 7);
    open_entry_menu(&mut harness, "SONG_4");
    let more = queue_state(7, 7).playback;
    harness.state_mut().devices[0].state.playback = more;
    harness.run_steps(SETTLE_FRAMES);
    click_label(&mut harness, english(Text::QueueRemove));
    assert_eq!(
        queue_command(&harness),
        Some(QueueCommand::Remove { queue_id: 4 })
    );
}

#[test]
fn scrolling_to_the_end_asks_for_more() {
    let mut harness = queue_harness(50, 120);
    assert!(
        !harness
            .state()
            .actions
            .iter()
            .any(|(_, action)| *action == Action::ExtendQueue)
    );
    for _ in 0..40 {
        if harness.query_by_label("SONG_50").is_some() {
            break;
        }
        let lowest = (1..=50)
            .rev()
            .find(|index| harness.query_by_label(&format!("SONG_{index}")).is_some())
            .expect("a row in view");
        harness
            .get_by_label(&format!("SONG_{lowest}"))
            .scroll_to_me();
        harness.run_steps(2);
        harness
            .get_by_label(&format!("SONG_{lowest}"))
            .scroll_down();
        harness.run_steps(2);
    }
    harness.get_by_label("SONG_50").scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .state()
            .actions
            .iter()
            .any(|(_, action)| *action == Action::ExtendQueue)
    );
}

#[test]
fn the_now_playing_card_has_no_queue() {
    let harness = queue_harness(3, 55);
    assert!(
        harness
            .query_by_label(&format!("{} (55)", english(Text::Queue)))
            .is_none()
    );
}

#[test]
fn the_queue_card_fits_the_card_width() {
    let mut state = queue_state(1, 1);
    if let Some(playback) = state.playback.as_mut() {
        playback.queue[0].song = Some("A VERY LONG TITLE ".repeat(20));
    }
    let harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    let long = harness
        .get_all_by_label_contains("A VERY LONG TITLE")
        .next()
        .expect("long title")
        .rect();
    assert!(long.width() < CARD_WIDTH, "{long:?}");
}

#[test]
fn queue_controls_wait_while_a_command_is_pending() {
    let mut model = device(LIVING_ROOM, 2, true, queue_state(3, 3));
    model.submit(
        &Action::Queue(QueueCommand::Clear),
        Origin::Click,
        0.0,
        CLOCK,
        false,
    );
    let harness = harness(vec![model], WIDE);
    assert!(button_disabled(&harness, english(Text::QueueClear)));
    assert!(button_disabled(
        &harness,
        &format!("{}: SONG_1", english(Text::QueueEntryActions))
    ));
}

#[test]
fn position_shows_minutes_and_seconds() {
    let state = playback_state(PlayState::Pause, MediaKind::Track);
    let track = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(track.query_by_label("3:18").is_some());
    assert!(track.query_by_label("-0:47").is_some());
    let mut station = playback_state(PlayState::Pause, MediaKind::Station);
    if let Some(playback) = station.playback.as_mut() {
        playback.progress = Some(Progress {
            position: Duration::from_secs(198),
            duration: None,
        });
    }
    let on_station = harness(vec![device(LIVING_ROOM, 2, true, station)], WIDE);
    assert!(on_station.query_by_label("3:18").is_some());
}

const TITLE: u64 = 7;

/// A title of 200 s at 50 s that takes a jump.
fn seekable_state(state: PlayState) -> ReceiverState {
    let mut receiver = playback_state(state, MediaKind::Track);
    let playback = receiver.playback.as_mut().expect("playback");
    playback.progress = Some(Progress {
        position: Duration::from_secs(50),
        duration: Some(Duration::from_secs(200)),
    });
    playback.can_seek = true;
    playback.title_revision = TITLE;
    receiver
}

fn position_bar<'a>(harness: &'a Harness<'_, Fixture>) -> Option<egui_kittest::Node<'a>> {
    harness
        .query_all_by_role_and_label(Role::Slider, english(Text::Position))
        .next()
}

/// The place of the bar at `share` of its width.
fn bar_at(harness: &Harness<'_, Fixture>, share: f32) -> eframe::egui::Pos2 {
    let rect = position_bar(harness).expect("position bar").rect();
    eframe::egui::pos2(rect.left() + rect.width() * share, rect.center().y)
}

fn jumps(harness: &Harness<'_, Fixture>) -> Vec<(u64, u64)> {
    let actions = harness.state().actions.iter();
    let jumps = actions.filter_map(|(_, action)| match action {
        Action::Seek { title, position } => Some((*title, position.as_secs())),
        _ => None,
    });
    jumps.collect()
}

fn playing_title(state: PlayState) -> Harness<'static, Fixture> {
    let model = device(LIVING_ROOM, 2, true, seekable_state(state));
    harness(vec![model], WIDE)
}

fn press(harness: &mut Harness<'_, Fixture>, at: eframe::egui::Pos2) {
    harness.hover_at(at);
    harness.run_steps(2);
    harness.drag_at(at);
    harness.run_steps(2);
}

fn move_to(harness: &mut Harness<'_, Fixture>, at: eframe::egui::Pos2) {
    harness.hover_at(at);
    harness.run_steps(2);
}

fn release(harness: &mut Harness<'_, Fixture>, at: eframe::egui::Pos2) {
    harness.drop_at(at);
    harness.run_steps(SETTLE_FRAMES);
}

#[test]
fn a_click_on_the_position_bar_jumps_there() {
    for state in [PlayState::Play, PlayState::Pause] {
        let mut harness = playing_title(state);
        let target = bar_at(&harness, 0.75);
        press(&mut harness, target);
        release(&mut harness, target);
        assert_eq!(jumps(&harness), [(TITLE, 150)]);
    }
}

/// The receiver would play bits of every place passed.
#[test]
fn dragging_the_position_shows_the_target_and_jumps_once_released() {
    let mut harness = playing_title(PlayState::Pause);
    let (from, to) = (bar_at(&harness, 0.25), bar_at(&harness, 0.5));
    press(&mut harness, from);
    move_to(&mut harness, to);
    assert!(jumps(&harness).is_empty());
    assert!(harness.query_by_label("1:40").is_some());
    assert!(harness.query_by_label("-1:40").is_some());
    release(&mut harness, to);
    assert_eq!(jumps(&harness), [(TITLE, 100)]);
}

#[test]
fn a_drag_past_either_end_stops_there() {
    for (beyond, expected) in [(1.5, 200), (-0.5, 0)] {
        let mut harness = playing_title(PlayState::Pause);
        let (from, to) = (bar_at(&harness, 0.5), bar_at(&harness, beyond));
        press(&mut harness, from);
        move_to(&mut harness, to);
        release(&mut harness, to);
        assert_eq!(jumps(&harness), [(TITLE, expected)]);
    }
}

/// The target was chosen in a title that is over; the next one may even offer a jump already.
#[test]
fn a_title_change_during_the_drag_makes_no_jump_in_the_next_title() {
    let mut harness = playing_title(PlayState::Play);
    let (from, to) = (bar_at(&harness, 0.25), bar_at(&harness, 0.5));
    press(&mut harness, from);
    move_to(&mut harness, to);
    let playback = harness.state_mut().devices[0].state.playback.as_mut();
    playback.expect("playback").title_revision = TITLE + 1;
    harness.run_steps(2);
    assert!(harness.query_by_label("0:50").is_some(), "its own position");
    move_to(&mut harness, from);
    release(&mut harness, to);
    assert!(jumps(&harness).is_empty());
    // A new press counts again.
    press(&mut harness, to);
    release(&mut harness, to);
    assert_eq!(jumps(&harness), [(TITLE + 1, 100)]);
}

/// The tab changed under the held pointer; coming back, its place at that moment is no choice.
#[test]
fn a_drag_left_behind_on_another_tab_makes_no_jump() {
    let mut harness = playing_title(PlayState::Pause);
    let (from, to) = (bar_at(&harness, 0.25), bar_at(&harness, 0.5));
    press(&mut harness, from);
    let playback = harness.state_mut().devices[0].state.playback.take();
    release(&mut harness, to);
    harness.state_mut().devices[0].state.playback = playback;
    harness.run_steps(SETTLE_FRAMES);
    assert!(jumps(&harness).is_empty());
}

#[test]
fn a_right_click_on_the_position_bar_does_not_jump() {
    let mut harness = playing_title(PlayState::Pause);
    let target = bar_at(&harness, 0.75);
    for pressed in [true, false] {
        harness.hover_at(target);
        harness.event(eframe::egui::Event::PointerButton {
            pos: target,
            button: eframe::egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.run_steps(2);
    }
    assert!(jumps(&harness).is_empty());
}

#[test]
fn arrow_keys_move_the_position_by_ten_seconds() {
    for (key, expected) in [(Key::ArrowRight, 60), (Key::ArrowLeft, 40)] {
        let mut harness = playing_title(PlayState::Pause);
        position_bar(&harness).expect("position bar").focus();
        harness.run_steps(2);
        harness.key_press(key);
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(jumps(&harness), [(TITLE, expected)]);
        let focused = position_bar(&harness).expect("position bar");
        assert!(focused.accesskit_node().is_focused(), "{key:?}");
    }
}

/// While one jump is on its way, the presses after it add up to one more.
#[test]
fn arrow_keys_pressed_during_a_jump_are_sent_as_one_afterwards() {
    let mut harness = playing_title(PlayState::Pause);
    let request = seek_to(&mut harness, 60);
    position_bar(&harness).expect("position bar").focus();
    harness.run_steps(2);
    for _ in 0..3 {
        harness.key_press(Key::ArrowRight);
        harness.run_steps(2);
    }
    assert!(jumps(&harness).is_empty());
    assert!(harness.query_by_label("1:30").is_some());
    harness.state_mut().devices[0].on_result(request, Ok(()));
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(jumps(&harness), [(TITLE, 90)]);
}

fn seek_to(harness: &mut Harness<'_, Fixture>, seconds: u64) -> RequestId {
    let seek = Action::Seek {
        title: TITLE,
        position: Duration::from_secs(seconds),
    };
    let model = &mut harness.state_mut().devices[0];
    let outcome = model.submit(&seek, Origin::Click, 0.0, CLOCK, false);
    outcome.request().expect("a jump")
}

#[test]
fn a_screen_reader_hears_the_position_and_can_move_it() {
    let harness = playing_title(PlayState::Pause);
    let bar = position_bar(&harness).expect("position bar");
    let node = bar.accesskit_node();
    assert_eq!(node.numeric_value(), Some(50.0));
    assert_eq!(node.max_numeric_value(), Some(200.0));
    assert_eq!(node.value().as_deref(), Some("0:50 / 3:20"));
    for action in [
        eframe::egui::accesskit::Action::Increment,
        eframe::egui::accesskit::Action::Decrement,
        eframe::egui::accesskit::Action::SetValue,
    ] {
        let offers = node.data().supports_action(action);
        assert!(offers, "{action:?}");
    }
}

/// As before there was a jump: a bar to look at, which takes neither pointer nor focus.
#[test]
fn a_title_without_the_offer_has_a_bar_to_look_at_only() {
    let mut state = seekable_state(PlayState::Pause);
    state.playback.as_mut().expect("playback").can_seek = false;
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(position_bar(&harness).is_none());
    let under = harness.get_by_label("0:50").rect();
    let on_bar = eframe::egui::pos2(under.right() + 40.0, under.top() - 4.0);
    press(&mut harness, on_bar);
    release(&mut harness, on_bar);
    assert!(jumps(&harness).is_empty());
}

#[test]
fn without_a_connection_the_position_cannot_be_moved() {
    let mut model = device(LIVING_ROOM, 2, true, seekable_state(PlayState::Pause));
    model.connection = ConnectionState::Disconnected;
    let harness = harness(vec![model], WIDE);
    assert!(position_bar(&harness).is_none());
}

/// HEOS may report no title (after stop) while playback is known.
#[test]
fn playback_row_shows_without_now_playing_fields() {
    let mut state = playback_state(PlayState::Stop, MediaKind::Track);
    state.media = None;
    let harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    assert!(harness.query_by_label(english(Text::Play)).is_some());
}

const COVER_URL: &str = "http://covers.test/song-a.jpg";

/// "Song A" by "Artist B", 13 s into 245 s, with a cover URL but no cover loaded yet.
fn player_state() -> ReceiverState {
    let mut state = playback_state(PlayState::Play, MediaKind::Track);
    state.media = Some(NowPlaying {
        song: Some("Song A".to_owned()),
        artist: Some("Artist B".to_owned()),
        kind: Some(MediaKind::Track),
        queue_id: Some(2),
        image_url: Some(COVER_URL.to_owned()),
        ..NowPlaying::default()
    });
    if let Some(playback) = state.playback.as_mut() {
        playback.progress = Some(Progress {
            position: Duration::from_secs(13),
            duration: Some(Duration::from_secs(245)),
        });
    }
    state
}

/// The painted buttons carry a tooltip with their name, so the button is picked by role.
fn click_button(harness: &mut Harness<'_, Fixture>, label: &str) {
    harness
        .get_all_by_role_and_label(Role::Button, label)
        .next()
        .expect(label)
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

#[test]
fn the_title_is_large_and_without_its_label() {
    let harness = harness_for(player_state());
    assert!(harness.query_by_label(english(Text::Song)).is_none());
    let song = rect_of(&harness, "Song A");
    let artist = rect_of(&harness, "Artist B");
    assert!(song.height() > artist.height(), "{song:?} {artist:?}");
}

#[test]
fn the_player_shows_a_bar_and_both_times() {
    let harness = harness_for(player_state());
    assert!(harness.query_by_label("0:13").is_some());
    assert!(harness.query_by_label("-3:52").is_some());
}

#[test]
fn a_station_shows_only_the_elapsed_time() {
    let mut state = player_state();
    if let Some(media) = state.media.as_mut() {
        media.kind = Some(MediaKind::Station);
    }
    if let Some(playback) = state.playback.as_mut() {
        playback.progress = Some(Progress {
            position: Duration::from_secs(13),
            duration: None,
        });
    }
    let harness = harness_for(state);
    assert!(harness.query_by_label("0:13").is_some());
    assert!(harness.query_by_label_contains("-0:").is_none());
    assert!(harness.query_by_label_contains("-3:").is_none());
}

#[test]
fn every_player_button_sends_its_command() {
    let shuffle = format!("{}: off", english(Text::Shuffle));
    let presses = [
        (
            english(Text::Previous).to_owned(),
            PlaybackCommand::Previous,
        ),
        (english(Text::Pause).to_owned(), PlaybackCommand::Pause),
        (english(Text::Stop).to_owned(), PlaybackCommand::Stop),
        (english(Text::Next).to_owned(), PlaybackCommand::Next),
        (shuffle, PlaybackCommand::SetShuffle(true)),
        (
            repeat_label(Text::RepeatOff),
            PlaybackCommand::SetRepeat(Repeat::All),
        ),
    ];
    let mut harness = harness_for(player_state());
    for (label, command) in presses {
        click_button(&mut harness, &label);
        assert_eq!(
            harness.state().actions.last(),
            Some(&(LIVING_ROOM.to_owned(), Action::Playback(command))),
            "{label}"
        );
    }
}

#[test]
fn shuffle_and_repeat_announce_their_state() {
    let mut state = player_state();
    if let Some(playback) = state.playback.as_mut() {
        playback.mode = Some(PlayMode {
            repeat: Repeat::One,
            shuffle: true,
        });
    }
    let harness = harness_for(state);
    let shuffle = format!("{}: on", english(Text::Shuffle));
    for label in [shuffle, repeat_label(Text::RepeatOne)] {
        assert!(
            harness
                .query_all_by_role_and_label(Role::Button, &label)
                .next()
                .is_some(),
            "{label}"
        );
    }
}

#[test]
fn the_placeholder_shows_without_a_cover() {
    let mut harness = harness_for(player_state());
    assert!(harness.query_by_label(english(Text::NoCover)).is_some());
    assert!(harness.query_by_label(english(Text::Cover)).is_none());
    let picture = CoverImage {
        size: [2, 2],
        rgba: vec![u8::MAX; 16],
        accent: None,
    };
    harness.state_mut().devices[0]
        .covers
        .receive(COVER_URL, Ok(picture));
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::Cover)).is_some());
    assert!(harness.query_by_label(english(Text::NoCover)).is_none());
}

#[test]
fn in_customise_every_now_playing_row_has_its_check_box() {
    let mut harness = harness_for(player_state());
    start_customising(&mut harness);
    for part in [
        Text::Cover,
        Text::Song,
        Text::Artist,
        Text::PlaybackButtons,
        Text::Position,
    ] {
        assert!(
            harness
                .query_by_role_and_label(Role::CheckBox, &show_label(english(part)))
                .is_some(),
            "{part:?}"
        );
    }
}

/// A long title wraps instead of widening the card past `CARD_WIDTH`.
#[test]
fn a_long_title_wraps_inside_the_card() {
    let mut state = player_state();
    let title: String = "Long title ".repeat(30).chars().take(300).collect();
    if let Some(media) = state.media.as_mut() {
        media.song = Some(title.clone());
        media.album = Some(format!("{title} (album)"));
    }
    let harness = harness_for(state);
    let card_left = rect_of(&harness, english(Text::NowPlaying)).left();
    let card_right_limit = card_left + CARD_WIDTH;
    let song = rect_of(&harness, &title);
    assert!(song.right() <= card_right_limit, "{song:?}");
    let repeat = harness
        .get_all_by_role_and_label(Role::Button, &repeat_label(Text::RepeatOff))
        .next()
        .expect("repeat button")
        .rect();
    assert!(repeat.right() <= card_right_limit, "{repeat:?}");
}

fn favourite_item(name: &str, place: usize) -> LibraryItem {
    LibraryItem {
        name: name.to_owned(),
        kind: LibraryItemKind::Station,
        ids: LibraryIds {
            source_id: 1028,
            container_id: None,
            media_id: Some(format!("s{place}")),
            preset: Some(place),
        },
        image_url: None,
    }
}

fn favourites_page(names: &[&str], total: usize) -> LibraryPage {
    let items = names
        .iter()
        .enumerate()
        .map(|(index, name)| favourite_item(name, index + 1))
        .collect();
    LibraryPage { items, total }
}

fn on_net(mut state: ReceiverState) -> ReceiverState {
    state.main.source = Some(Source::Known(KnownSource::Network));
    state
}

/// The name of a button at the end of the row of `entry`.
fn for_entry(button: Text, entry: &str) -> String {
    format!("{}: {entry}", english(button))
}

/// The dashboard with the library window open on `view`.
fn library_harness(state: ReceiverState, view: LibraryView) -> Harness<'static, Fixture> {
    let mut model = device(LIVING_ROOM, 2, true, state);
    model.library = Some(view);
    let mut harness = harness(vec![model], WIDE);
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness
}

fn read_favourites(names: &[&str]) -> LibraryView {
    LibraryView::Read(
        LibrarySection::Favourites,
        favourites_page(names, names.len()),
    )
}

#[test]
fn library_button_shows_without_net() {
    let mut harness = harness(vec![living_room()], WIDE);
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state_mut().dashboard.take_library_request(),
        Some((LIVING_ROOM.to_owned(), LibrarySection::Favourites))
    );
    assert!(
        harness
            .query_by_label(english(Text::LibraryReading))
            .is_some()
    );
}

#[test]
fn star_shows_only_while_heos_plays() {
    let station = on_net(playback_state(PlayState::Play, MediaKind::Station));
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, station)], WIDE);
    // The last row of a playing station's card lies below the window, where a click hits
    // nothing.
    harness
        .get_by_label(english(Text::SaveFavourite))
        .scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::SaveFavourite)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions.last(),
        Some(&(LIVING_ROOM.to_owned(), Action::AddFavourite))
    );

    let off_net = playback_state(PlayState::Play, MediaKind::Station);
    let harness = self::harness(vec![device(LIVING_ROOM, 2, true, off_net)], WIDE);
    assert!(
        harness
            .query_by_label(english(Text::SaveFavourite))
            .is_none()
    );
    let track = on_net(playback_state(PlayState::Play, MediaKind::Track));
    let harness = self::harness(vec![device(LIVING_ROOM, 2, true, track)], WIDE);
    assert!(
        harness
            .query_by_label(english(Text::SaveFavourite))
            .is_none()
    );
}

#[test]
fn library_tabs_read_their_section() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    harness.state_mut().dashboard.take_library_request();
    for (tab, section) in [
        (Text::LibraryPlaylists, LibrarySection::Playlists),
        (
            Text::LibraryHistory,
            LibrarySection::History(HistoryKind::Stations),
        ),
        (Text::LibraryFavourites, LibrarySection::Favourites),
    ] {
        // "History" also names the header's history button; the dialog is drawn after it.
        harness
            .get_all_by_label(english(tab))
            .last()
            .expect("the dialog's tab")
            .click();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(
            harness.state_mut().dashboard.take_library_request(),
            Some((LIVING_ROOM.to_owned(), section)),
            "{tab:?}"
        );
    }
    harness.state_mut().devices[0].library = Some(LibraryView::Read(
        LibrarySection::History(HistoryKind::Stations),
        LibraryPage::default(),
    ));
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::LibraryTracks)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state_mut().dashboard.take_library_request(),
        Some((
            LIVING_ROOM.to_owned(),
            LibrarySection::History(HistoryKind::Tracks)
        ))
    );
    harness.get_by_label(english(Text::LibraryRefresh)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state_mut().dashboard.take_library_request(),
        Some((
            LIVING_ROOM.to_owned(),
            LibrarySection::History(HistoryKind::Stations)
        ))
    );
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state_mut().dashboard.take_library_closes(),
        [LIVING_ROOM]
    );
}

#[test]
fn clicking_an_entry_off_net_asks_first() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    harness.get_by_label("Morning").click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.is_empty());
    assert!(
        harness
            .query_by_label(english(Text::SwitchToNetAndPlay))
            .is_some()
    );
    harness.get_by_label(english(Text::SwitchAndPlay)).click();
    harness.run_steps(SETTLE_FRAMES);
    let expected = Action::PlayLibraryItem {
        item: favourite_item("Morning", 1),
        switch_to_net: true,
    };
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), expected)]
    );
}

#[test]
fn clicking_an_entry_on_net_plays_it() {
    let mut harness = library_harness(on_net(playing_state()), read_favourites(&["Morning"]));
    harness.get_by_label("Morning").click();
    harness.run_steps(SETTLE_FRAMES);
    let expected = Action::PlayLibraryItem {
        item: favourite_item("Morning", 1),
        switch_to_net: false,
    };
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), expected)]
    );
}

#[test]
fn remove_asks_before_sending() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning", "Evening"]));
    let remove = for_entry(Text::RemoveFavourite, "Evening");
    harness.get_by_label(&remove).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.is_empty());
    assert!(
        harness
            .query_by_label_contains(english(Text::RemoveFavouriteQuestion))
            .is_some()
    );
    harness
        .get_by_label(english(Text::RemoveFavouriteConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::RemoveFavourite(favourite_item("Evening", 2))
        )]
    );
}

#[test]
fn an_entry_waiting_for_its_reply_is_locked() {
    let mut harness = library_harness(on_net(playing_state()), read_favourites(&["Morning"]));
    harness.get_by_label("Morning").focus();
    harness.run_steps(SETTLE_FRAMES);
    harness.state_mut().devices[0].submit(&Action::AddFavourite, Origin::Click, 0.0, CLOCK, false);
    harness.run_steps(SETTLE_FRAMES);
    // A disabled row lost the focus, and Tab went on from the app's first button.
    assert!(harness.get_by_label("Morning").is_focused());
    harness.get_by_label("Morning").click();
    let remove = for_entry(Text::RemoveFavourite, "Morning");
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(&remove).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.is_empty());
    let question = harness.query_by_label_contains(english(Text::RemoveFavouriteQuestion));
    assert!(question.is_none());
}

#[test]
fn an_empty_list_shows_one_sentence() {
    let view = LibraryView::Read(LibrarySection::Playlists, LibraryPage::default());
    let harness = library_harness(playing_state(), view);
    assert!(
        harness
            .query_by_label(english(Text::LibraryEmpty))
            .is_some()
    );
}

#[test]
fn a_signed_out_read_shows_the_sign_in_notice() {
    let view = LibraryView::Failed(LibrarySection::Favourites, LibraryFailure::SignedOut);
    let harness = library_harness(playing_state(), view);
    assert!(harness.query_by_label(english(Text::SignInHeos)).is_some());
    let view = LibraryView::Failed(LibrarySection::Favourites, LibraryFailure::Other);
    let harness = library_harness(playing_state(), view);
    assert!(
        harness
            .query_by_label(english(Text::LibraryFailed))
            .is_some()
    );
}

#[test]
fn a_long_list_ends_with_more_entries() {
    let view = LibraryView::Read(
        LibrarySection::Favourites,
        favourites_page(&["Morning", "Evening"], 150),
    );
    let harness = library_harness(playing_state(), view);
    let more = format!("+ 148 {}", english(Text::QueueMore));
    assert!(harness.query_by_label(&more).is_some());
}

#[test]
fn library_texts_exist_in_german() {
    for text in [
        Text::Library,
        Text::SaveFavourite,
        Text::LibraryEmpty,
        Text::SignInHeos,
        Text::SwitchToNetAndPlay,
    ] {
        assert_ne!(tr(Language::German, text), english(text), "{text:?}");
    }
}

fn library_is_open(harness: &Harness<'_, Fixture>) -> bool {
    harness
        .query_by_label(english(Text::LibraryPlaylists))
        .is_some()
}

/// The window lies beside the work: stations are tried one after the other at a volume set
/// meanwhile.
#[test]
fn the_dashboard_stays_usable_beside_the_library() {
    let mut model = player();
    model.library = Some(read_favourites(&["Morning"]));
    let mut harness = header_harness(vec![model], FIRST_WINDOW);
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label("Morning").click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(library_is_open(&harness), "after a click on a station");
    harness.state_mut().actions.clear();
    harness.get_by_label(&strip_name(Text::Mute)).click();
    harness.run_steps(SETTLE_FRAMES);
    let actions = &harness.state().actions;
    assert!(
        matches!(actions[..], [(_, Action::Mute { .. })]),
        "{actions:?}"
    );
    assert!(library_is_open(&harness), "after a click beside it");
}

#[test]
fn the_library_button_closes_the_window_again() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!library_is_open(&harness));
    let closes = harness.state_mut().dashboard.take_library_closes();
    assert_eq!(closes, [LIVING_ROOM]);
}

/// Escape goes to the innermost: the question, the open menu, the text field, then the window.
#[test]
fn escape_closes_the_library_last() {
    let song = browse_entry("Song 1", BrowseEntryKind::Track);
    let view = || read_level(tunein(), vec![song.clone()], 1);
    let escape = |harness: &mut Harness<'_, Fixture>| {
        harness.key_press(Key::Escape);
        harness.run_steps(SETTLE_FRAMES);
        library_is_open(harness)
    };
    let opened = |open: &dyn Fn(&mut Harness<'_, Fixture>)| {
        let mut harness = sources_harness(playing_state(), view());
        open(&mut harness);
        harness.run_steps(SETTLE_FRAMES);
        harness
    };
    let mut question = opened(&|harness| harness.get_by_label("Song 1").click());
    let mut menu = opened(&|harness| {
        let menu = for_entry(Text::QueueEntryActions, "Song 1");
        harness.get_by_label(&menu).click();
    });
    let mut typing = opened(&|harness| harness.get_by_role(Role::TextInput).click());
    for (name, harness) in [
        ("question", &mut question),
        ("menu", &mut menu),
        ("typing", &mut typing),
    ] {
        assert!(escape(harness), "{name}: the first Escape");
        assert!(!escape(harness), "{name}: the second");
    }
}

/// Its list would go on showing another receiver's favourites.
#[test]
fn the_library_follows_the_shown_receiver() {
    let mut first = device(LIVING_ROOM, 2, true, playing_state());
    first.library = Some(read_favourites(&["Morning"]));
    let second = device(STUDIO, 2, true, playing_state());
    let mut harness = harness(vec![first, second], WIDE);
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.state_mut().dashboard.take_library_request();
    assert!(harness.query_by_label("Morning").is_some());

    harness.get_by_label(STUDIO).click();
    harness.run_steps(SETTLE_FRAMES);
    let dashboard = &mut harness.state_mut().dashboard;
    assert_eq!(dashboard.take_library_closes(), [LIVING_ROOM]);
    let read = dashboard.take_library_request();
    assert_eq!(read, Some((STUDIO.to_owned(), LibrarySection::Favourites)));
    assert!(harness.query_by_label("Morning").is_none());
    assert!(library_is_open(&harness));
}

/// "Reading the list…" stood there for good once the models were built anew.
#[test]
fn a_library_without_a_list_is_read() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    harness.state_mut().dashboard.take_library_request();
    harness.state_mut().devices[0].library = None;
    harness.run_steps(SETTLE_FRAMES);
    let read = harness.state_mut().dashboard.take_library_request();
    assert_eq!(
        read,
        Some((LIVING_ROOM.to_owned(), LibrarySection::Favourites))
    );
}

#[test]
fn a_failed_library_is_read_again_once_the_receiver_is_back() {
    let view = LibraryView::Failed(LibrarySection::Playlists, LibraryFailure::Other);
    let mut harness = library_harness(playing_state(), view);
    let mut request_after = |state: ConnectionState| {
        harness.state_mut().dashboard.take_library_request();
        harness.state_mut().devices[0].connection = state;
        harness.run_steps(SETTLE_FRAMES);
        harness.state_mut().dashboard.take_library_request()
    };
    assert_eq!(request_after(ConnectionState::Online), None, "nothing new");
    assert_eq!(request_after(ConnectionState::Disconnected), None);
    let read = request_after(ConnectionState::Online);
    assert_eq!(
        read,
        Some((LIVING_ROOM.to_owned(), LibrarySection::Playlists))
    );
}

/// The failure of a read begun without the receiver stayed when it came after the return.
#[test]
fn a_library_that_fails_after_the_receiver_is_back_is_read_once_more() {
    let reading = LibraryView::Reading(LibrarySection::Playlists);
    let failed = LibraryView::Failed(LibrarySection::Playlists, LibraryFailure::Other);
    let mut harness = library_harness(playing_state(), reading.clone());
    let mut request_after = |state: ConnectionState, view: &LibraryView| {
        harness.state_mut().dashboard.take_library_request();
        harness.state_mut().devices[0].connection = state;
        harness.state_mut().devices[0].library = Some(view.clone());
        harness.run_steps(SETTLE_FRAMES);
        harness.state_mut().dashboard.take_library_request()
    };
    assert_eq!(request_after(ConnectionState::Disconnected, &reading), None);
    assert_eq!(request_after(ConnectionState::Online, &reading), None);
    let again = Some((LIVING_ROOM.to_owned(), LibrarySection::Playlists));
    assert_eq!(request_after(ConnectionState::Online, &failed), again);
    assert_eq!(request_after(ConnectionState::Online, &reading), None);
    assert_eq!(
        request_after(ConnectionState::Online, &failed),
        None,
        "once"
    );
}

/// The volume and what plays are what the window is meant to leave free.
#[test]
fn the_library_opens_below_the_tabs_and_beside_the_remote() {
    let names: Vec<String> = (0..40).map(|place| format!("Station {place}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for remote in [false, true] {
        let mut model = player();
        model.library = Some(read_favourites(&names));
        let mut harness = header_harness(vec![model], FIRST_WINDOW);
        if remote {
            harness.get_by_label(english(Text::RemoteTitle)).click();
            harness.run_steps(SETTLE_FRAMES);
        }
        harness.get_by_label(english(Text::Library)).click();
        harness.run_steps(SETTLE_FRAMES);
        let tabs = harness.get_by_label(english(Text::TabListen)).rect();
        let row = harness.get_by_label("Station 0").rect();
        assert!(row.top() > tabs.bottom(), "{row} below {tabs}");
        assert!(
            harness.query_by_label("Station 39").is_none(),
            "only rows on screen"
        );
        if remote {
            let key = harness.get_by_label(english(Text::RemoteBack)).rect();
            assert!(row.right() < key.left(), "{row} beside {key}");
        }
    }
}

/// Greyed like the lists, the reason was hardest to read when it mattered.
#[test]
fn the_librarys_notice_is_not_dimmed() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    harness.state_mut().devices[0].connection = ConnectionState::Disconnected;
    harness.run_steps(SETTLE_FRAMES);
    let reason = english(Text::Reconnecting);
    let colours: Vec<_> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            eframe::egui::Shape::Text(text) if text.galley.text() == reason => {
                let rows = text.galley.rows.iter();
                let vertices = rows.flat_map(|row| &row.row.visuals.mesh.vertices);
                Some(vertices.map(|vertex| vertex.color).collect::<Vec<_>>())
            }
            _ => None,
        })
        .collect();
    assert_eq!(colours.len(), 2, "on the dashboard and in the window");
    assert_eq!(colours[0], colours[1]);
}

/// HEOS writes the genre into the station's name; a track's brackets belong to its title.
#[test]
fn only_a_stations_brackets_are_set_apart() {
    let entries = vec![
        browse_entry("Night (Jazz)", BrowseEntryKind::Station),
        browse_entry("Song (Remastered)", BrowseEntryKind::Track),
    ];
    let harness = sources_harness(playing_state(), read_level(tunein(), entries, 2));
    let texts = painted_texts(&harness);
    assert!(texts.contains("NightJazz"), "one above the other: {texts}");
    assert!(texts.contains("Song (Remastered)"), "{texts}");
    let whole = harness.query_by_label("Night (Jazz)");
    assert!(whole.is_some(), "what a screen reader says");
}

fn many_favourites() -> LibraryView {
    let names: Vec<String> = (0..40).map(|place| format!("Station {place}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    read_favourites(&names)
}

fn library_area(harness: &Harness<'_, Fixture>) -> eframe::egui::Rect {
    let area = harness.state().dashboard.library_area();
    area.expect("the window is open")
}

#[test]
fn a_name_too_long_for_its_row_is_whole_in_the_tooltip() {
    let long = "A very long symphony title that goes on and on, movement 4: Allegro con brio";
    let mut harness = library_harness(playing_state(), read_favourites(&[long, "Morning"]));
    for (name, shown) in [(long, 1), ("Morning", 0)] {
        harness.get_by_label(name).hover();
        harness.run_steps(SCROLL_FRAMES);
        let tooltips = harness.query_all_by_role_and_label(Role::Label, name);
        assert_eq!(tooltips.count(), shown, "{name}");
    }
}

/// Whichever opens second leaves the other one's buttons free.
#[test]
fn the_remote_opens_beside_the_library() {
    let mut model = player();
    model.library = Some(read_favourites(&["Morning"]));
    let mut harness = header_harness(vec![model], FIRST_WINDOW);
    for button in [Text::Library, Text::RemoteTitle] {
        harness.get_by_label(english(button)).click();
        harness.run_steps(SETTLE_FRAMES);
    }
    let key = harness.get_by_label(english(Text::RemoteOptions)).rect();
    let library = library_area(&harness);
    assert!(key.right() < library.left(), "{key} beside {library}");
}

/// The place beside a remote that is no longer there.
#[test]
fn a_closed_remote_does_not_push_the_library_aside() {
    let mut model = player();
    model.library = Some(read_favourites(&["Morning"]));
    let mut harness = header_harness(vec![model], FIRST_WINDOW);
    for button in [Text::RemoteTitle, Text::RemoteTitle, Text::Library] {
        let button = harness.get_all_by_label(english(button)).next();
        button.expect("a header button").click();
        harness.run_steps(SETTLE_FRAMES);
    }
    let right = library_area(&harness).right();
    assert!(right > FIRST_WINDOW.x - 20.0, "{right}");
}

/// A click on the library where it lies over the remote gave the remote the arrow keys.
#[test]
fn a_click_on_the_library_over_the_remote_leaves_it_the_keyboard() {
    let mut model = player();
    model.library = Some(many_favourites());
    let mut harness = header_harness(vec![model], FIRST_WINDOW);
    for button in [Text::RemoteTitle, Text::Library] {
        harness.get_by_label(english(button)).click();
        harness.run_steps(SETTLE_FRAMES);
    }
    let options = harness.get_by_label(english(Text::RemoteOptions)).rect();
    let title = english(Text::LibraryPart);
    let title = harness.get_by_role_and_label(Role::Label, title).rect();
    let over_the_remote = options.center() - eframe::egui::vec2(300.0, 60.0);
    drag(&mut harness, title.center(), over_the_remote);
    let row = harness.get_by_label("Station 1").rect();
    let on_both = Pos2::new(options.center().x, row.center().y);
    assert!(
        library_area(&harness).contains(on_both),
        "the row lies there"
    );
    harness.state_mut().actions.clear();
    harness.hover_at(on_both);
    harness.run_steps(2);
    harness.drag_at(on_both);
    harness.run_steps(2);
    harness.drop_at(on_both);
    harness.run_steps(SETTLE_FRAMES);
    harness.state_mut().actions.clear();
    harness.key_press(Key::ArrowDown);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.state().actions.is_empty(),
        "{:?}",
        harness.state().actions
    );
}

#[test]
fn the_library_gets_higher_by_its_lower_edge() {
    let mut harness = library_harness(playing_state(), many_favourites());
    let before = library_area(&harness);
    let edge = Pos2::new(before.center().x, before.bottom());
    drag(&mut harness, edge, edge + eframe::egui::vec2(0.0, 120.0));
    let after = library_area(&harness);
    assert_eq!(after.width(), before.width());
    let grown = after.height() - before.height();
    assert!((grown - 120.0).abs() < 10.0, "{grown}");
}

/// Only the rows on screen exist: Tab has to bring up the next ones.
#[test]
fn tab_walks_on_through_a_scrolled_library() {
    let mut harness = library_harness(playing_state(), many_favourites());
    harness.get_by_label("Station 0").focus();
    harness.run_steps(2);
    for place in 1..25 {
        // The row's bin, then the next row.
        for _ in 0..2 {
            harness.key_press(Key::Tab);
            harness.run_steps(SCROLL_FRAMES);
        }
        let name = format!("Station {place}");
        let row = harness.get_by_label(&name);
        assert!(row.is_focused(), "Station {place}");
        assert!(library_area(&harness).contains_rect(row.rect()));
    }
}

/// A drag on the title's word selected its text instead.
#[test]
fn the_library_moves_by_its_title() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    let area = |harness: &Harness<'_, Fixture>| {
        let area = harness.state().dashboard.library_area();
        area.expect("the window is open")
    };
    let before = area(&harness);
    let title = english(Text::LibraryPart);
    let title = harness.get_by_role_and_label(Role::Label, title).rect();
    let way = eframe::egui::vec2(-300.0, 60.0);
    drag(&mut harness, title.center(), title.center() + way);
    let moved = area(&harness).min - before.min;
    assert!((moved - way).length() < 10.0, "{moved}");
}

/// One sentence instead of a list drew the window together, and its tabs moved with the next one.
#[test]
fn the_library_keeps_its_height_whatever_it_shows() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    let floor = |harness: &mut Harness<'_, Fixture>| {
        harness.run_steps(SETTLE_FRAMES);
        let area = harness.state().dashboard.library_area();
        area.expect("the window is open")
    };
    let with_a_row = floor(&mut harness);
    let names: Vec<String> = (0..40).map(|place| format!("Station {place}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for view in [
        LibraryView::Reading(LibrarySection::Playlists),
        LibraryView::Failed(LibrarySection::Playlists, LibraryFailure::SignedOut),
        read_favourites(&names),
    ] {
        harness.state_mut().devices[0].library = Some(view.clone());
        assert_eq!(floor(&mut harness), with_a_row, "{view:?}");
    }
}

/// The rows on screen name their pictures; one that arrives moves nothing.
#[test]
fn library_rows_show_their_pictures_without_moving() {
    let url = "http://pictures.test/morning.png";
    let mut page = favourites_page(&["Morning", "Evening"], 2);
    page.items[0].image_url = Some(url.to_owned());
    let view = LibraryView::Read(LibrarySection::Favourites, page);
    let mut harness = library_harness(playing_state(), view);
    let asked = harness.state_mut().dashboard.take_library_pictures();
    assert_eq!(asked, Some((LIVING_ROOM.to_owned(), vec![url.to_owned()])));
    let places = |harness: &Harness<'_, Fixture>| {
        ["Morning", "Evening"].map(|name| harness.get_by_label(name).rect())
    };
    let before = places(&harness);
    let pictures = &mut harness.state_mut().devices[0].library_pictures;
    pictures.show(vec![url.to_owned()]);
    assert_eq!(pictures.next_download().as_deref(), Some(url));
    let picture = CoverImage {
        size: [2, 2],
        rgba: vec![u8::MAX; 16],
        accent: None,
    };
    pictures.receive(url, Ok(picture));
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(places(&harness), before);
    let is_drawn = harness.output().shapes.iter().any(|clipped| {
        let mesh = clipped.shape.texture_id();
        mesh != eframe::egui::TextureId::default()
    });
    assert!(is_drawn, "the picture replaced the letters");
}

/// A failed play, save or remove showed its notice only on the dashboard, away from the window
/// clicked in.
#[test]
fn a_failed_library_command_is_shown_in_the_window() {
    let mut harness = library_harness(on_net(playing_state()), read_favourites(&["Morning"]));
    let model = &mut harness.state_mut().devices[0];
    let outcome = model.submit(&Action::AddFavourite, Origin::Click, 0.0, CLOCK, false);
    let Outcome::Library { request, .. } = outcome else {
        panic!("a library request");
    };
    model.on_result(
        request,
        Err(denon_core::Error::Unconfirmed {
            command: "SINET".to_owned(),
        }),
    );
    harness.run_steps(SETTLE_FRAMES);
    let shown = harness
        .get_all_by_label(english(Text::ReceiverDidNotConfirm))
        .count();
    assert_eq!(shown, 2, "on the dashboard and in the window");
}

/// A refused or unconfirmed speaker setup change showed its notice only behind the dimmed
/// dialog, like the library dialog did.
#[test]
fn a_failed_speaker_setup_change_is_shown_in_the_dialog() {
    let mut harness = harness(vec![with_speaker_setup(Some(speaker_layout()))], WIDE);
    open_speaker_setup(&mut harness);
    let model = &mut harness.state_mut().devices[0];
    let action = Action::SpeakerLevel {
        channel: KnownChannel::FrontLeft,
        decibels: 0.5,
    };
    let Outcome::Send(_, request) = model.submit(&action, Origin::Click, 0.0, CLOCK, false) else {
        panic!("a sent command");
    };
    model.on_result(
        request,
        Err(denon_core::Error::Unconfirmed {
            command: "SSLEVFL 505".to_owned(),
        }),
    );
    harness.run_steps(SETTLE_FRAMES);
    let shown = harness
        .get_all_by_label(english(Text::ReceiverDidNotConfirm))
        .count();
    assert_eq!(shown, 2, "behind the dialog and in it");
}

/// A favourite HEOS sent without a media id cannot be named in a removal.
#[test]
fn a_favourite_without_media_id_offers_no_removal() {
    let mut page = favourites_page(&["Morning"], 1);
    page.items[0].ids.media_id = None;
    let view = LibraryView::Read(LibrarySection::Favourites, page);
    let harness = library_harness(playing_state(), view);
    assert!(harness.query_by_label("Morning").is_some());
    assert!(
        harness
            .query_by_label(&for_entry(Text::RemoveFavourite, "Morning"))
            .is_none()
    );
}

fn with_names(main_zone: &str, quick_select: Option<(&str, &str)>) -> DeviceModel {
    let mut model = living_room();
    let names = &mut model.state.device.names;
    names.main_zone = Some(main_zone.to_owned());
    if let Some((name, source)) = quick_select {
        names.quick_selects.insert(
            1,
            QuickSelectName {
                name: name.to_owned(),
                source: Some(source.to_owned()),
            },
        );
    }
    model
}

fn custom_title() -> String {
    format!("Living room ({})", english(Text::MainZone))
}

#[test]
fn a_renamed_zone_titles_its_card() {
    let harness = harness(vec![with_names("Living room", None)], WIDE);
    assert!(harness.query_by_label(&custom_title()).is_some());
}

/// The receiver's English factory names would replace the app's own labels in either language.
#[test]
fn factory_names_keep_the_apps_labels() {
    let harness = harness(
        vec![with_names("MAIN ZONE", Some(("Quick Select 1", "CBL/SAT")))],
        WIDE,
    );
    assert!(harness.query_by_label(english(Text::MainZone)).is_some());
    assert!(harness.query_by_label("MAIN ZONE").is_none());
    assert!(harness.query_by_label("Quick Select 1").is_none());
}

#[test]
fn a_renamed_quick_select_labels_its_button() {
    let harness = harness(
        vec![with_names("MAIN ZONE", Some(("Film", "Blu-ray")))],
        WIDE,
    );
    assert!(harness.query_by_label("Film").is_some());
}

#[test]
fn receiver_names_can_be_switched_off_in_the_settings() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let mut harness = harness_in(
        vec![with_names("Living room", None)],
        Language::English,
        WIDE,
        folder.path(),
    );
    assert!(harness.query_by_label(&custom_title()).is_some());
    harness.get_by_label(english(Text::Settings)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_role_and_label(Role::Switch, english(Text::ShowReceiverNames))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(&custom_title()).is_none());
    assert!(harness.query_by_label(english(Text::MainZone)).is_some());
    assert_eq!(load_state(folder.path()).receiver_names, Some(false));
}

#[test]
fn changing_the_language_keeps_the_customisations() {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        "[customisations.Test]
hidden = [\"item.lfe\"]
",
    )
    .expect("write");
    let mut dashboard = Dashboard::new(Language::English, folder.path().to_path_buf());
    dashboard.change_language(Language::German);
    let stored = load_state(folder.path());
    assert!(stored.customisations["Test"].hidden.contains("item.lfe"));
}

/// A start tab a newer version wrote made the whole file load as defaults, and the next save
/// wrote those over the user's choices.
#[test]
fn an_unknown_start_tab_survives_a_save_with_the_other_choices() {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        "receiver_names = false\nstart_tab = \"future\"\n\n[customisations.Test]\nhidden = [\"item.lfe\"]\n",
    )
    .expect("write");
    let mut dashboard = Dashboard::new(Language::English, folder.path().to_path_buf());
    dashboard.change_language(Language::German);
    let stored = load_state(folder.path());
    assert_eq!(stored.language, Some(Language::German));
    assert_eq!(stored.receiver_names, Some(false));
    assert!(stored.customisations["Test"].hidden.contains("item.lfe"));
}

/// A file that is no TOML at all cannot be merged; the first save keeps it beside the new one.
#[test]
fn an_unreadable_state_file_is_kept_before_the_first_save() {
    const UNREADABLE: &str = "language = [";
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(folder.path().join("denon-desktop.state.toml"), UNREADABLE).expect("write");
    let mut dashboard = Dashboard::new(Language::English, folder.path().to_path_buf());
    dashboard.change_language(Language::German);
    let kept = std::fs::read_dir(folder.path())
        .expect("folder")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.file_name() != Some("denon-desktop.state.toml".as_ref()))
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .any(|content| content == UNREADABLE);
    assert!(kept);
    assert_eq!(load_state(folder.path()).language, Some(Language::German));
}

/// Two open windows share one state file: a save writes only what that window changed.
#[test]
fn two_windows_keep_each_others_preferences() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let mut first = Dashboard::new(Language::English, folder.path().to_path_buf());
    let mut second = Dashboard::new(Language::German, folder.path().to_path_buf());
    first.view.receiver_names = false;
    first.change_language(Language::German);
    second.change_language(Language::English);
    let stored = load_state(folder.path());
    assert_eq!(stored.receiver_names, Some(false));
    assert_eq!(stored.language, Some(Language::English));
}

/// A container key renamed since the file was written loads under its new name; taking its order
/// back left the old name in the file, and the next start brought the order back.
#[test]
fn a_reset_order_under_a_renamed_key_does_not_come_back() {
    const RENAMED: &str = "section.track_details";
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        "[customisations.Test.order]\n\"item.now_playing_info\" = [\"a\", \"b\"]\n\"section.main_zone\" = [\"c\", \"d\"]\n",
    )
    .expect("write");
    let mut dashboard = Dashboard::new(Language::English, folder.path().to_path_buf());
    let order = &mut dashboard
        .customisations
        .get_mut("Test")
        .expect("loaded")
        .order;
    assert!(order.remove(RENAMED).is_some());
    dashboard.change_language(Language::German);
    let stored = load_state(folder.path());
    assert!(!stored.customisations["Test"].order.contains_key(RENAMED));
}

/// Each window adds the customisation of its own receiver model; both stay.
#[test]
fn two_windows_keep_each_others_customisations() {
    use denon_desktop::model::customisation::Customisation;
    const FIRST_MODEL: &str = "First";
    const SECOND_MODEL: &str = "Second";
    let hidden = |key: &str| Customisation {
        hidden: BTreeSet::from([key.to_owned()]),
        ..Customisation::default()
    };
    let folder = tempfile::tempdir().expect("temporary folder");
    let mut first = Dashboard::new(Language::English, folder.path().to_path_buf());
    let mut second = Dashboard::new(Language::English, folder.path().to_path_buf());
    first
        .customisations
        .insert(FIRST_MODEL.to_owned(), hidden("item.lfe"));
    first.change_language(Language::English);
    second
        .customisations
        .insert(SECOND_MODEL.to_owned(), hidden("item.queue"));
    second.change_language(Language::English);
    let stored = load_state(folder.path()).customisations;
    assert!(stored[FIRST_MODEL].hidden.contains("item.lfe"));
    assert!(stored[SECOND_MODEL].hidden.contains("item.queue"));
}

/// Within the appearance, too, each window writes only the values it changed.
#[test]
fn two_windows_keep_each_others_appearance() {
    use denon_desktop::appearance::VolumeScale;
    let folder = tempfile::tempdir().expect("temporary folder");
    let mut first = Dashboard::new(Language::English, folder.path().to_path_buf());
    let mut second = Dashboard::new(Language::English, folder.path().to_path_buf());
    first.view.appearance.zoom_percent = 120;
    first.change_language(Language::English);
    second.view.appearance.volume_scale = VolumeScale::Absolute;
    second.change_language(Language::English);
    let stored = load_state(folder.path()).appearance;
    assert_eq!(stored.zoom_percent, 120);
    assert_eq!(stored.volume_scale, VolumeScale::Absolute);
}

#[test]
fn receiver_names_are_shown_by_default() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let dashboard = Dashboard::new(Language::English, folder.path().to_path_buf());
    assert!(dashboard.view.receiver_names);
}

const TUNEIN_SOURCE: i64 = 3;

fn tunein() -> BrowseLocation {
    BrowseLocation::source(TUNEIN_SOURCE, "TuneIn")
}

fn trending() -> BrowseLocation {
    tunein().opened(BrowseContainer {
        id: "trending".to_owned(),
        name: "Trending".to_owned(),
    })
}

fn browse_entry(name: &str, kind: BrowseEntryKind) -> BrowseEntry {
    BrowseEntry {
        name: name.to_owned(),
        kind,
        ids: LibraryIds {
            source_id: TUNEIN_SOURCE,
            container_id: Some("trending".to_owned()),
            media_id: Some(format!("m-{name}")),
            preset: None,
        },
        playable: true,
        container: false,
        image_url: None,
    }
}

fn music_source(id: i64, name: &str, kind: MusicSourceKind) -> MusicSource {
    MusicSource {
        id,
        name: name.to_owned(),
        available: true,
        kind,
        image_url: None,
    }
}

fn station_criterion() -> SearchCriterion {
    SearchCriterion {
        id: 4,
        name: "Station".to_owned(),
        wildcard: false,
    }
}

fn read_level(location: BrowseLocation, entries: Vec<BrowseEntry>, total: usize) -> SourcesView {
    SourcesView::Level {
        location,
        next: entries.len(),
        remaining: total - entries.len(),
        entries,
        criteria: vec![station_criterion()],
        state: ReadState::Read,
    }
}

/// The dashboard with the library window open on its Sources tab showing `view`.
fn sources_harness(state: ReceiverState, view: SourcesView) -> Harness<'static, Fixture> {
    let mut model = device(LIVING_ROOM, 2, true, state);
    model.sources = Some(view);
    let mut harness = harness(vec![model], WIDE);
    harness.get_by_label(english(Text::Library)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.state_mut().dashboard.take_library_request();
    harness
}

fn take_sources_read(harness: &mut Harness<'_, Fixture>) -> Option<SourcesRead> {
    let (device, read) = harness.state_mut().dashboard.take_sources_request()?;
    assert_eq!(device, LIVING_ROOM);
    Some(read)
}

#[test]
fn the_sources_tab_lists_the_sources() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    harness.get_by_label(english(Text::LibrarySources)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(take_sources_read(&mut harness), Some(SourcesRead::List));
    let view = SourcesView::Sources {
        sources: vec![
            music_source(TUNEIN_SOURCE, "TuneIn", MusicSourceKind::Service),
            music_source(1024, "Local Music", MusicSourceKind::Server),
        ],
        state: ReadState::Read,
    };
    let harness = sources_harness(playing_state(), view);
    assert!(harness.query_by_label("TuneIn").is_some());
    assert!(harness.query_by_label("Local Music").is_some());
}

#[test]
fn a_source_opens_its_top_level_with_a_path_line() {
    let view = SourcesView::Sources {
        sources: vec![music_source(
            TUNEIN_SOURCE,
            "TuneIn",
            MusicSourceKind::Service,
        )],
        state: ReadState::Read,
    };
    let mut harness = sources_harness(playing_state(), view);
    harness.get_by_label("TuneIn").click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_sources_read(&mut harness),
        Some(SourcesRead::Level {
            location: tunein(),
            start: 0
        })
    );
    let harness = sources_harness(playing_state(), read_level(trending(), Vec::new(), 0));
    assert!(harness.query_by_label("TuneIn › Trending").is_some());
    assert!(
        harness
            .query_by_label(english(Text::SourcesNoEntries))
            .is_some()
    );
}

#[test]
fn back_returns_to_the_level_above() {
    let mut harness = sources_harness(playing_state(), read_level(trending(), Vec::new(), 0));
    harness.get_by_label(english(Text::SourcesBack)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_sources_read(&mut harness),
        Some(SourcesRead::Level {
            location: tunein(),
            start: 0
        })
    );
    let mut harness = sources_harness(playing_state(), read_level(tunein(), Vec::new(), 0));
    harness.get_by_label(english(Text::SourcesBack)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(take_sources_read(&mut harness), Some(SourcesRead::List));
}

#[test]
fn load_more_is_offered_beyond_the_page() {
    let entries = vec![
        browse_entry("CNBC", BrowseEntryKind::Station),
        browse_entry("Jazz FM", BrowseEntryKind::Station),
    ];
    let mut harness = sources_harness(playing_state(), read_level(trending(), entries, 150));
    let more = format!("+ 148 {}", english(Text::QueueMore));
    assert!(harness.query_by_label(&more).is_some());
    harness.get_by_label(english(Text::SourcesLoadMore)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_sources_read(&mut harness),
        Some(SourcesRead::Level {
            location: trending(),
            start: 2
        })
    );
}

#[test]
fn a_search_shows_its_hits() {
    let mut harness = sources_harness(playing_state(), read_level(tunein(), Vec::new(), 0));
    harness.get_by_role(Role::TextInput).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_role(Role::TextInput).type_text("Jazz");
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_role_and_label(Role::Button, english(Text::SourcesSearch))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let search = SourcesRead::Search {
        location: tunein(),
        criterion: station_criterion(),
        text: "Jazz".to_owned(),
        start: 0,
    };
    assert_eq!(take_sources_read(&mut harness), Some(search));
    let hits = |entries: Vec<BrowseEntry>| SourcesView::Search {
        location: tunein(),
        criterion: station_criterion(),
        text: "Jazz".to_owned(),
        next: entries.len(),
        remaining: 0,
        entries,
        criteria: vec![station_criterion()],
        state: ReadState::Read,
    };
    let harness = sources_harness(
        playing_state(),
        hits(vec![browse_entry("Jazz FM", BrowseEntryKind::Station)]),
    );
    assert!(harness.query_by_label("Jazz FM").is_some());
    let harness = sources_harness(playing_state(), hits(Vec::new()));
    assert!(
        harness
            .query_by_label(english(Text::SourcesNoHits))
            .is_some()
    );
}

#[test]
fn the_more_menu_offers_the_queue_modes() {
    let song = browse_entry("Song 1", BrowseEntryKind::Track);
    let view = read_level(trending(), vec![song.clone()], 1);
    let mut harness = sources_harness(on_net(playing_state()), view);
    let menu = for_entry(Text::QueueEntryActions, "Song 1");
    harness.get_by_label(&menu).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::PlayNext)).is_some());
    assert!(
        harness
            .query_by_label(english(Text::ReplaceQueue))
            .is_some()
    );
    harness.get_by_label(english(Text::AddToQueue)).click();
    harness.run_steps(SETTLE_FRAMES);
    let expected = Action::PlayBrowseEntry {
        entry: song,
        mode: QueueMode::AddToEnd,
        switch_to_net: false,
    };
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), expected)]
    );
}

#[test]
fn a_station_has_no_more_menu() {
    let view = read_level(
        trending(),
        vec![browse_entry("CNBC", BrowseEntryKind::Station)],
        1,
    );
    let harness = sources_harness(on_net(playing_state()), view);
    assert!(harness.query_by_label("CNBC").is_some());
    let menu = for_entry(Text::QueueEntryActions, "CNBC");
    assert!(harness.query_by_label(&menu).is_none());
}

#[test]
fn an_entry_off_net_asks_first() {
    let station = browse_entry("CNBC", BrowseEntryKind::Station);
    let view = read_level(trending(), vec![station.clone()], 1);
    let mut harness = sources_harness(playing_state(), view);
    harness.get_by_label("CNBC").click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().actions.is_empty());
    harness.get_by_label(english(Text::SwitchAndPlay)).click();
    harness.run_steps(SETTLE_FRAMES);
    let expected = Action::PlayBrowseEntry {
        entry: station,
        mode: QueueMode::PlayNow,
        switch_to_net: true,
    };
    assert_eq!(
        harness.state().actions,
        vec![(LIVING_ROOM.to_owned(), expected)]
    );
}

#[test]
fn a_refusing_service_shows_one_sentence() {
    let view = SourcesView::Level {
        location: BrowseLocation::source(13, "Amazon"),
        entries: Vec::new(),
        next: 0,
        remaining: 0,
        criteria: Vec::new(),
        state: ReadState::Failed(SourcesFailure::ServiceRefused),
    };
    let harness = sources_harness(playing_state(), view);
    assert!(
        harness
            .query_by_label(english(Text::ServiceNotSignedIn))
            .is_some()
    );
}

#[test]
fn a_long_path_is_shortened_at_the_front() {
    let deep = (1..=8).fold(tunein(), |location, level| {
        location.opened(BrowseContainer {
            id: format!("level-{level}"),
            name: format!("A rather long level name {level}"),
        })
    });
    let harness = sources_harness(playing_state(), read_level(deep, Vec::new(), 0));
    // Two names are wider than the window, which would cut off the innermost one.
    let shortened = "… › A rather long level name 8";
    assert!(harness.query_by_label(shortened).is_some());
}

#[test]
fn sources_texts_exist_in_german() {
    for text in [
        Text::LibrarySources,
        Text::SourcesBack,
        Text::SourcesLoadMore,
        Text::SourcesSearch,
        Text::SourcesNoEntries,
        Text::SourcesNoHits,
        Text::ServiceNotSignedIn,
        Text::PlayNext,
        Text::AddToQueue,
        Text::ReplaceQueue,
    ] {
        assert_ne!(tr(Language::German, text), english(text), "{text:?}");
    }
}

/// A row puts its value at the card's right edge, far from its label; a chip kept it right next
/// to the label.
const LABEL_NEIGHBOUR: f32 = 40.0;

/// Whether a node labelled `value` sits on the line of `label`, away at the right edge.
fn reads_as_row(harness: &Harness<'_, Fixture>, label: &str, value: &str) -> bool {
    let label_rect = harness.get_by_label(label).rect();
    harness.query_all_by_label(value).any(|node| {
        let rect = node.rect();
        let same_line = (rect.center().y - label_rect.center().y).abs() < SAME_LINE;
        let gap = rect.left() - label_rect.right();
        same_line && gap > LABEL_NEIGHBOUR
    })
}

/// Read-only values are rows like the others, not boxes beside each other.
#[test]
fn read_only_signal_values_are_rows() {
    let harness = harness_for_on(Text::TabSignal, playing_state());
    assert!(reads_as_row(
        &harness,
        english(Text::InputFormat),
        "Dolby Atmos"
    ));
}

#[test]
fn read_only_device_values_are_rows() {
    let mut state = playing_state();
    state.device.services.airplay = Some(false);
    let harness = harness_for_on(Text::TabDevice, state);
    assert!(reads_as_row(
        &harness,
        english(Text::AirPlay),
        english(Text::Off)
    ));
}

#[test]
fn the_dirac_filter_is_a_row() {
    let mut state = playing_state();
    state.audio.dirac_slots.insert(
        1,
        DiracSlotState {
            name: Some("Movie".to_owned()),
            filter_loaded: Some(true),
            filter_type: Some("Bass Control".to_owned()),
        },
    );
    let harness = harness_for_on(Text::TabSound, state);
    let value = format!("Bass Control, {}", english(Text::FilterLoaded));
    assert!(reads_as_row(&harness, english(Text::DiracFilter), &value));
}

/// Chips once stretched their column to the rest of the line and pushed the sound column out of
/// the window, where clicks hit nothing.
#[test]
fn status_chips_keep_the_columns_inside_the_window() {
    let mut state = playing_state();
    state.device.services.airplay = Some(false);
    state.signal.sample_rate = Some("48 kHz".to_owned());
    let harness = harness_for(state);
    let combo = harness
        .get_all_by_role(Role::ComboBox)
        .map(|node| node.rect().right())
        .fold(0.0, f32::max);
    assert!(combo <= WIDE.x, "a drop-down ends at {combo}");
}

/// egui reports the chosen tab as toggled.
fn tab_is_chosen(harness: &Harness<'_, Fixture>, tab: Text) -> bool {
    harness
        .get_by_role_and_label(Role::Tab, english(tab))
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

/// The everyday controls come first; the rest is on tabs.
#[test]
fn the_dashboard_opens_on_listen() {
    let harness = harness_for(playing_state());
    assert!(tab_is_chosen(&harness, Text::TabListen));
    assert!(harness.query_by_role(Role::Slider).is_some(), "volume");
    assert!(harness.query_by_label(english(Text::SoundMode)).is_some());
    assert!(harness.query_by_label(english(Text::NowPlaying)).is_some());
    for elsewhere in [Text::ToneControl, Text::InputSignal, Text::Dimmer] {
        assert!(
            harness.query_by_label(english(elsewhere)).is_none(),
            "{elsewhere:?}"
        );
    }
}

#[test]
fn each_tab_shows_its_card() {
    let mut harness = harness_for(playing_state());
    for (tab, shown) in [
        (Text::TabSound, Text::ToneControl),
        (Text::TabSignal, Text::InputFormat),
        (Text::TabZone2, Text::Zone2),
        (Text::TabDevice, Text::Dimmer),
        (Text::TabListen, Text::NowPlaying),
    ] {
        open_tab(&mut harness, tab);
        let found = harness.query_all_by_label(english(shown)).next().is_some();
        assert!(found, "{tab:?}");
    }
}

#[test]
fn the_last_tab_is_remembered() {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        RECEIVER_TABS_STATE,
    )
    .expect("write");
    let devices = || vec![device(LIVING_ROOM, 2, true, playing_state())];
    let mut harness = harness_in(devices(), Language::English, WIDE, folder.path());
    open_tab(&mut harness, Text::TabSound);
    assert_eq!(
        load_state(folder.path()).dashboard_tab,
        Some(DashboardTab::Sound)
    );
    let reopened = harness_in(devices(), Language::English, WIDE, folder.path());
    assert!(tab_is_chosen(&reopened, Text::TabSound));
}

#[test]
fn the_zone2_tab_needs_a_second_zone() {
    let single = harness(vec![device(LIVING_ROOM, 1, true, playing_state())], WIDE);
    assert!(
        single
            .query_by_role_and_label(Role::Tab, english(Text::TabZone2))
            .is_none()
    );
    let two = harness_for(playing_state());
    assert!(
        two.query_by_role_and_label(Role::Tab, english(Text::TabZone2))
            .is_some()
    );
}

#[test]
fn listen_shows_the_signal_line() {
    let mut state = playing_state();
    state.signal.sample_rate = Some("48 kHz".to_owned());
    let harness = harness_for(state);
    assert!(harness.query_by_label("Dolby Atmos").is_some());
    assert!(harness.query_by_label("48 kHz").is_some());
}

/// The signal line can go below the cards, still across the whole width.
#[test]
fn the_signal_line_moves_below_the_cards() {
    let mut state = playing_state();
    state.signal.sample_rate = Some("48 kHz".to_owned());
    let mut harness = harness_for(state);
    let line_label = "Dolby Atmos";
    pick_from_context_menu(&mut harness, line_label, Text::MoveDown);
    let line = rect_of(&harness, line_label);
    let mute = mute_button(&harness).rect();
    assert!(line.top() > mute.bottom(), "{line:?} {mute:?}");
}

#[test]
fn the_zone2_line_switches_zone2() {
    let mut harness = harness_for(playing_state());
    harness
        .get_by_role_and_label(Role::Switch, english(Text::Zone2))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::ZonePower {
                zone: Zone::Zone2,
                on: false
            }
        )]
    );
}

#[test]
fn tab_texts_exist_in_german() {
    for text in [
        Text::TabListen,
        Text::TabSound,
        Text::TabSignal,
        Text::TabDevice,
    ] {
        assert_ne!(tr(Language::German, text), english(text), "{text:?}");
    }
}

/// "Library…" sat in the middle of the column's remaining height (seen on the receiver),
/// stretching the Now playing card down the whole window.
const NEAR_BELOW: f32 = 80.0;

#[test]
fn the_library_button_sits_right_under_now_playing() {
    let harness = harness_for(playing_state());
    let heading = rect_of(&harness, english(Text::NowPlaying));
    let library = rect_of(&harness, english(Text::Library));
    let gap = library.top() - heading.bottom();
    assert!(gap < NEAR_BELOW, "{gap} px below the heading");
}

/// The model `capabilities` reports in these tests.
const TEST_MODEL: &str = "Test";

fn hidden_keys(harness: &Harness<'_, Fixture>) -> BTreeSet<String> {
    harness
        .state()
        .dashboard
        .customisations
        .get(TEST_MODEL)
        .map(|customisation| customisation.hidden.clone())
        .unwrap_or_default()
}

fn hide(harness: &mut Harness<'_, Fixture>, key: &CustomKey) {
    harness
        .state_mut()
        .dashboard
        .customisations
        .entry(TEST_MODEL.to_owned())
        .or_default()
        .hide(key);
    harness.run_steps(SETTLE_FRAMES);
}

fn start_customising(harness: &mut Harness<'_, Fixture>) {
    harness.get_by_label(english(Text::Customise)).click();
    harness.run_steps(SETTLE_FRAMES);
}

/// Opens the context menu on `label` and picks `entry`.
fn pick_from_context_menu(harness: &mut Harness<'_, Fixture>, label: &str, entry: Text) {
    harness
        .get_all_by_label(label)
        .next()
        .expect(label)
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(entry)).click();
    harness.run_steps(SETTLE_FRAMES);
}

/// The accessible name of the edit mode's checkbox for the part named `part`.
fn show_label(part: &str) -> String {
    format!("{}: {part}", english(Text::ShowInDashboard))
}

fn show_checkbox_toggled(harness: &Harness<'_, Fixture>, part: &str) -> Option<Toggled> {
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(part))
        .accesskit_node()
        .toggled()
}

fn lfe_key() -> CustomKey {
    CustomKey::Item(ItemId::Lfe)
}

/// A hidden row is not drawn.
#[test]
fn a_hidden_row_is_absent() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    assert!(harness.query_by_label(english(Text::Lfe)).is_some());
    hide(&mut harness, &lfe_key());
    assert!(harness.query_by_label(english(Text::Lfe)).is_none());
}

#[test]
fn edit_mode_shows_a_hidden_row_with_its_checkbox_off() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    hide(&mut harness, &lfe_key());
    start_customising(&mut harness);
    assert_eq!(
        show_checkbox_toggled(&harness, english(Text::Lfe)),
        Some(Toggled::False)
    );
    assert_eq!(
        show_checkbox_toggled(&harness, english(Text::ToneControl)),
        Some(Toggled::True)
    );
}

#[test]
fn the_checkbox_shows_a_hidden_row_again() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    hide(&mut harness, &lfe_key());
    start_customising(&mut harness);
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(english(Text::Lfe)))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!hidden_keys(&harness).contains("item.lfe"));
}

#[test]
fn the_context_menu_hides_a_row() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::Hide);
    assert!(hidden_keys(&harness).contains("item.lfe"));
    assert!(harness.query_by_label(english(Text::Lfe)).is_none());
}

#[test]
fn the_context_menu_hides_a_chip() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    pick_from_context_menu(&mut harness, english(Text::InputFormat), Text::Hide);
    let key = CustomKey::Item(ItemId::SignalChip(SignalValue::InputFormat)).key();
    assert!(hidden_keys(&harness).contains(&key));
    assert!(harness.query_by_label(english(Text::InputFormat)).is_none());
}

#[test]
fn the_context_menu_hides_a_section() {
    let mut state = playing_state();
    state.audio.channel_volumes = BTreeMap::from([(
        denon_core::Channel::Known(denon_core::KnownChannel::FrontLeft),
        denon_core::ChannelLevel::from_telnet("50").expect("level"),
    )]);
    let mut harness = harness_for_on(Text::TabSound, state);
    pick_from_context_menu(&mut harness, english(Text::ChannelLevels), Text::Hide);
    let key = CustomKey::Section(SectionId::ChannelLevels).key();
    assert!(hidden_keys(&harness).contains(&key));
    assert!(
        harness
            .query_by_label(english(Text::ChannelLevels))
            .is_none()
    );
}

#[test]
fn the_context_menu_hides_a_tab() {
    let mut harness = harness_for(playing_state());
    let tab = english(Text::TabZone2);
    harness
        .get_by_role_and_label(Role::Tab, tab)
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Hide)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_role_and_label(Role::Tab, tab).is_none());
    assert!(hidden_keys(&harness).contains("tab.zone2"));
}

#[test]
fn hiding_the_shown_tab_opens_the_first_visible_one() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    harness
        .get_by_role_and_label(Role::Tab, english(Text::TabSound))
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Hide)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(tab_is_chosen(&harness, Text::TabListen));
}

#[test]
fn the_last_tab_offers_no_hide() {
    let mut harness = harness_for(playing_state());
    for tab in [
        DashboardTab::Sound,
        DashboardTab::Signal,
        DashboardTab::Zone2,
        DashboardTab::Device,
    ] {
        hide(&mut harness, &CustomKey::Tab(tab));
    }
    harness
        .get_by_role_and_label(Role::Tab, english(Text::TabListen))
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    let hide_entry = harness.get_by_label(english(Text::Hide));
    assert!(hide_entry.accesskit_node().is_disabled());
}

#[test]
fn default_restores_after_confirmation() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    hide(&mut harness, &lfe_key());
    start_customising(&mut harness);
    harness
        .get_by_label(english(Text::CustomiseDefault))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(hidden_keys(&harness).contains("item.lfe"), "asks first");
    harness
        .get_by_label(english(Text::CustomiseResetConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(hidden_keys(&harness).is_empty());
    assert!(harness.query_by_label(english(Text::Lfe)).is_some());
}

#[test]
fn customise_is_disabled_without_a_model() {
    let unknown = DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection: ConnectionState::Online,
            state: playing_state(),
            capabilities: None,
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    );
    let harness = harness(vec![unknown], WIDE);
    assert!(
        harness
            .get_by_label(english(Text::Customise))
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn the_stacked_listen_tab_hides_the_same_items() {
    for size in [WIDE, NARROW] {
        let mut harness = harness(vec![living_room()], size);
        let shown_before = harness.query_all_by_label(english(Text::Mute)).count();
        assert!(shown_before > 0, "{size:?}");
        hide(
            &mut harness,
            &CustomKey::Item(ItemId::Mute(denon_core::Zone::Main)),
        );
        assert!(
            harness.query_by_label(english(Text::Mute)).is_none(),
            "{size:?}"
        );
    }
}

#[test]
fn hiding_writes_the_state_file() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::Hide);
    let folder = harness
        .state()
        ._state_folder
        .as_ref()
        .expect("state folder")
        .path()
        .to_path_buf();
    let stored = load_state(&folder);
    assert!(
        stored.customisations[TEST_MODEL]
            .hidden
            .contains("item.lfe")
    );
}

#[test]
fn a_customisation_belongs_to_its_model() {
    let mut other_capabilities = capabilities(2, true);
    other_capabilities.model = "Other".to_owned();
    let other = DeviceModel::from_snapshot(
        "Bedroom",
        Snapshot {
            connection: ConnectionState::Online,
            state: playing_state(),
            capabilities: Some(other_capabilities),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    );
    let mut harness = harness_on(Text::TabSound, vec![living_room(), other], WIDE);
    hide(&mut harness, &lfe_key());
    assert!(harness.query_by_label(english(Text::Lfe)).is_none());
    harness.state_mut().dashboard.selected = 1;
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::Lfe)).is_some());
}

/// Hiding is a local choice; it works while the receiver reconnects.
#[test]
fn customising_works_while_the_receiver_synchronises() {
    let synchronising = DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection: ConnectionState::Synchronising,
            state: playing_state(),
            capabilities: Some(capabilities(2, true)),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    );
    let mut harness = harness_on(Text::TabSound, vec![synchronising], WIDE);
    start_customising(&mut harness);
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(english(Text::Lfe)))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(hidden_keys(&harness).contains("item.lfe"));
}

/// A part made of buttons only is hidden from its own menu, not its card's.
#[test]
fn right_clicking_a_button_opens_its_menu() {
    let mut harness = harness(vec![living_room()], WIDE);
    pick_from_context_menu(&mut harness, english(Text::Library), Text::Hide);
    assert!(hidden_keys(&harness).contains("item.library"));
}

/// The zone 2 line's chips are part of that line: a right click on them opens its menu.
#[test]
fn right_clicking_the_zone2_line_chips_opens_its_menu() {
    let mut harness = harness(vec![living_room()], WIDE);
    harness
        .get_all_by_label(english(Text::Volume))
        .last()
        .expect("zone 2 volume chip")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Hide)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(hidden_keys(&harness).contains("item.zone2_line"));
}

/// Keyboard users reach only controls with a name; the parts around them are no tab stops.
#[test]
fn every_tab_stop_has_a_name() {
    const TAB_PRESSES: usize = 20;
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    for press in 0..TAB_PRESSES {
        harness.key_press(Key::Tab);
        harness.run_steps(SETTLE_FRAMES);
        let focused = harness.query_by(|node| node.is_focused());
        let Some(focused) = focused else {
            continue;
        };
        let label = focused.accesskit_node().label().unwrap_or_default();
        assert!(
            !label.is_empty(),
            "tab stop {press} has no name: {focused:?}"
        );
    }
}

/// The signal line keeps the gap it had before the dashboard was drawn from its layout.
#[test]
fn the_signal_line_keeps_its_gap_above_the_cards() {
    let mut state = playing_state();
    state.signal.sample_rate = Some("48K".to_owned());
    let harness = harness_for(state);
    let line = harness.get_by_label_contains("Dolby Atmos").rect();
    let heading = harness
        .get_all_by_label(english(Text::MainZone))
        .next()
        .expect("card")
        .rect();
    assert_eq!(heading.top() - line.bottom(), SIGNAL_LINE_TO_HEADING);
}

/// Below a value: its chip's margin (3) and frame (1), then item spacing (4.5) and card gap (9)
/// between the line and the card, then the card's frame (1) and margin (9).
const SIGNAL_LINE_TO_HEADING: f32 = 27.5;

#[test]
fn a_section_with_one_part_has_one_checkbox() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    let audyssey = harness
        .query_all_by_role(Role::CheckBox)
        .filter(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|label| label.contains(english(Text::Audyssey)))
        })
        .count();
    assert_eq!(audyssey, 1);
}

#[test]
fn chips_in_edit_mode_are_named_checkboxes() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    start_customising(&mut harness);
    assert_eq!(
        show_checkbox_toggled(&harness, english(Text::InputFormat)),
        Some(Toggled::True)
    );
}

fn bedroom_of_another_model() -> DeviceModel {
    let mut other_capabilities = capabilities(2, true);
    other_capabilities.model = "Other".to_owned();
    DeviceModel::from_snapshot(
        "Bedroom",
        Snapshot {
            connection: ConnectionState::Online,
            state: playing_state(),
            capabilities: Some(other_capabilities),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    )
}

fn state_folder(harness: &Harness<'_, Fixture>) -> std::path::PathBuf {
    harness
        .state()
        ._state_folder
        .as_ref()
        .expect("state folder")
        .path()
        .to_path_buf()
}

/// Hiding the shown tab also moves the remembered tab.
#[test]
fn hiding_the_shown_tab_remembers_the_visible_one() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    harness
        .get_by_role_and_label(Role::Tab, english(Text::TabSound))
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Hide)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Listen)
    );
    start_customising(&mut harness);
    assert!(tab_is_chosen(&harness, Text::TabListen));
}

#[test]
fn selecting_another_receiver_ends_the_edit_mode() {
    let mut harness = harness(vec![living_room(), bedroom_of_another_model()], WIDE);
    start_customising(&mut harness);
    harness.get_by_label("Bedroom").click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::CustomiseDone))
            .is_none()
    );
    assert!(harness.query_by_label(english(Text::Customise)).is_some());
}

/// The frame that switches receivers already draws the new receiver's own customisation.
#[test]
fn switching_receivers_never_draws_the_old_customisation() {
    let mut harness = harness_on(
        Text::TabSound,
        vec![bedroom_of_another_model(), living_room()],
        WIDE,
    );
    harness
        .state_mut()
        .dashboard
        .customisations
        .entry("Other".to_owned())
        .or_default()
        .hide(&lfe_key());
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::Lfe)).is_none());
    harness.get_by_label(LIVING_ROOM).click();
    harness.run_steps(1);
    assert!(harness.query_by_label(english(Text::Lfe)).is_some());
}

#[test]
fn choosing_customise_from_the_menu_writes_no_state_file() {
    let mut harness = harness(vec![living_room()], WIDE);
    pick_from_context_menu(&mut harness, english(Text::Library), Text::CustomiseMenu);
    assert!(
        harness
            .query_by_label(english(Text::CustomiseDone))
            .is_some()
    );
    let stored = std::fs::read_to_string(state_folder(&harness).join("denon-desktop.state.toml"))
        .expect("the test's own state file");
    assert_eq!(stored, RECEIVER_TABS_STATE, "nothing written");
}

fn gap_above_now_playing(harness: &Harness<'_, Fixture>) -> f32 {
    let dirac = harness
        .get_all_by_role_and_label(Role::ComboBox, english(Text::DiracSlot))
        .next()
        .expect("Dirac slot")
        .rect();
    let playing = harness.get_by_label(english(Text::NowPlaying)).rect();
    playing.top() - dirac.bottom()
}

/// Stacked, the cards keep their gap when one of them is hidden.
#[test]
fn the_stacked_listen_tab_keeps_its_gap_when_a_card_is_hidden() {
    let mut harness = harness(vec![living_room()], NARROW);
    let before = gap_above_now_playing(&harness);
    hide(&mut harness, &CustomKey::Section(SectionId::MainZone));
    assert_eq!(gap_above_now_playing(&harness), before);
}

/// The right edge of the main zone card, taken from its mute button, measured from its title.
fn main_zone_card_width(harness: &Harness<'_, Fixture>) -> f32 {
    let title = rect_of(harness, english(Text::MainZone));
    mute_button(harness).rect().right() - title.left()
}

#[test]
fn a_card_stops_at_the_card_width_beside_another() {
    let harness = harness(vec![living_room()], WIDE);
    assert!(main_zone_card_width(&harness) < CARD_WIDTH);
}

#[test]
fn a_single_card_stops_at_the_card_width() {
    let mut harness = harness(vec![living_room()], WIDE);
    hide(&mut harness, &CustomKey::Section(SectionId::NowPlaying));
    assert!(main_zone_card_width(&harness) < CARD_WIDTH);
}

#[test]
fn stacked_cards_stop_at_the_card_width() {
    let harness = harness(vec![living_room()], NARROW);
    assert!(main_zone_card_width(&harness) < CARD_WIDTH);
}

#[test]
fn a_click_on_a_chip_in_edit_mode_hides_it() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    start_customising(&mut harness);
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(english(Text::InputFormat)))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let key = CustomKey::Item(ItemId::SignalChip(SignalValue::InputFormat)).key();
    assert!(hidden_keys(&harness).contains(&key));
}

#[test]
fn the_context_menu_shows_a_hidden_row_again() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    hide(&mut harness, &lfe_key());
    start_customising(&mut harness);
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::ShowAgain);
    assert!(!hidden_keys(&harness).contains("item.lfe"));
}

#[test]
fn done_ends_the_edit_mode() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    harness.get_by_label(english(Text::CustomiseDone)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::Customise)).is_some());
    assert!(harness.query_all_by_role(Role::CheckBox).all(|node| {
        !node
            .accesskit_node()
            .label()
            .unwrap_or_default()
            .starts_with(english(Text::ShowInDashboard))
    }));
}

#[test]
fn the_last_tab_checkbox_cannot_be_unticked() {
    let mut harness = harness_for(playing_state());
    for tab in [
        DashboardTab::Sound,
        DashboardTab::Signal,
        DashboardTab::Zone2,
        DashboardTab::Device,
    ] {
        hide(&mut harness, &CustomKey::Tab(tab));
    }
    start_customising(&mut harness);
    let label = format!("{}: {}", english(Text::ShowTab), english(Text::TabListen));
    let listen = harness.get_by_role_and_label(Role::CheckBox, &label);
    assert!(listen.accesskit_node().is_disabled());
}

/// Controls stay usable in edit mode.
#[test]
fn controls_still_work_in_edit_mode() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    harness
        .get_all_by_role_and_label(Role::Switch, english(Text::ToneControl))
        .next()
        .expect("tone control switch")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .state()
            .actions
            .iter()
            .any(|(_, action)| *action == Action::ToneControl(true))
    );
}

#[test]
fn no_context_menu_without_a_model() {
    let unknown = DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection: ConnectionState::Online,
            state: playing_state(),
            capabilities: None,
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    );
    let mut harness = harness_on(Text::TabSound, vec![unknown], WIDE);
    harness
        .get_all_by_label(english(Text::Lfe))
        .next()
        .expect("LFE")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::Hide)).is_none());
}

/// Through the window: a model reported with spaces finds its customisation.
#[test]
fn a_model_with_surrounding_spaces_finds_its_customisation() {
    let mut spaced = capabilities(2, true);
    spaced.model = format!(" {TEST_MODEL} ");
    let device = DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection: ConnectionState::Online,
            state: playing_state(),
            capabilities: Some(spaced),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    );
    let mut harness = harness_on(Text::TabSound, vec![device], WIDE);
    hide(&mut harness, &lfe_key());
    assert!(harness.query_by_label(english(Text::Lfe)).is_none());
}

/// Through the window: a hidden section stays hidden when its rows change.
#[test]
fn a_hidden_section_stays_hidden_when_the_receiver_changes_it() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    hide(&mut harness, &CustomKey::Section(SectionId::ChannelLevels));
    harness.state_mut().devices[0].state.audio.channel_volumes = BTreeMap::from([(
        denon_core::Channel::Known(denon_core::KnownChannel::FrontLeft),
        denon_core::ChannelLevel::from_telnet("50").expect("level"),
    )]);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::ChannelLevels))
            .is_none()
    );
}

/// A right click opens a part's menu; it never changes a receiver setting (a right click on
/// the volume slider used to set the volume to the pointer).
#[test]
fn a_right_click_on_a_control_sends_nothing_to_the_receiver() {
    let mut harness = harness(vec![living_room()], WIDE);
    let slider = harness
        .get_all_by_role(Role::Slider)
        .next()
        .expect("volume slider")
        .rect();
    harness
        .get_all_by_role(Role::Slider)
        .next()
        .expect("volume slider")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.query_by_label(english(Text::Hide)).is_some(),
        "menu at {slider:?}"
    );
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    mute_button(&harness).click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_all_by_role(Role::ComboBox)
        .next()
        .expect("a drop-down")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.state().actions.is_empty(),
        "{:?}",
        harness.state().actions
    );
}

/// A row hidden from its own menu can be brought back in edit mode, also when it is the only
/// row of its section.
#[test]
fn a_hidden_only_row_gets_its_checkbox_back() {
    let mut harness = harness(vec![living_room()], WIDE);
    pick_from_context_menu(&mut harness, "Dolby Atmos", Text::Hide);
    assert!(hidden_keys(&harness).contains("item.signal_line"));
    start_customising(&mut harness);
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(english(Text::SignalLine)))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!hidden_keys(&harness).contains("item.signal_line"));
}

/// In edit mode a chip is a checkbox a screen reader can operate.
#[test]
fn a_screen_reader_can_tick_a_chip() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    start_customising(&mut harness);
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(english(Text::InputFormat)))
        .click_accesskit();
    harness.run_steps(SETTLE_FRAMES);
    let key = CustomKey::Item(ItemId::SignalChip(SignalValue::InputFormat)).key();
    assert!(hidden_keys(&harness).contains(&key));
}

/// Every checkbox on a tab has its own name, so a screen reader can tell them apart.
#[test]
fn checkbox_names_are_unique_on_every_tab() {
    for language in [Language::English, Language::German] {
        let folder = tempfile::tempdir().expect("temporary folder");
        let mut state = playing_state();
        state.media = Some(NowPlaying {
            song: Some("Song".to_owned()),
            ..NowPlaying::default()
        });
        let mut harness = harness_in(
            vec![device(LIVING_ROOM, 2, true, state)],
            language,
            WIDE,
            folder.path(),
        );
        harness.get_by_label(tr(language, Text::Customise)).click();
        harness.run_steps(SETTLE_FRAMES);
        for tab in [
            Text::TabListen,
            Text::TabSound,
            Text::TabSignal,
            Text::TabZone2,
            Text::TabDevice,
        ] {
            harness
                .get_by_role_and_label(Role::Tab, tr(language, tab))
                .click();
            harness.run_steps(SETTLE_FRAMES);
            let names: Vec<String> = harness
                .query_all_by_role(Role::CheckBox)
                .filter_map(|node| node.accesskit_node().label())
                .collect();
            let unique: BTreeSet<&String> = names.iter().collect();
            assert_eq!(unique.len(), names.len(), "{language:?} {tab:?}: {names:?}");
        }
    }
}

/// The track rows are a visible group, and each row is a part of its own.
#[test]
fn every_track_row_has_its_own_checkbox_under_its_group() {
    let mut state = playing_state();
    state.media = Some(NowPlaying {
        song: Some("Song".to_owned()),
        artist: Some("Artist".to_owned()),
        album: Some("Album".to_owned()),
        ..NowPlaying::default()
    });
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    start_customising(&mut harness);
    let group = format!(
        "{}: {}",
        english(Text::ShowSection),
        english(Text::TrackDetails)
    );
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &group)
            .is_some()
    );
    for part in [Text::Song, Text::Artist, Text::Album] {
        assert!(
            harness
                .query_by_role_and_label(Role::CheckBox, &show_label(english(part)))
                .is_some(),
            "{part:?}"
        );
    }
}

#[test]
fn the_library_part_is_named_without_dots() {
    let mut state = playing_state();
    state.media = Some(NowPlaying {
        song: Some("Song".to_owned()),
        ..NowPlaying::default()
    });
    // With the buttons beside it the library is one of several playback parts, with its own box.
    state.playback = Some(HeosPlayback::default());
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
    start_customising(&mut harness);
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &show_label(english(Text::LibraryPart)))
            .is_some()
    );
}

/// A tab that disappears because all of it was hidden takes the remembered tab along.
#[test]
fn hiding_all_of_the_shown_tab_moves_the_remembered_tab() {
    let mut harness = harness_for_on(Text::TabDevice, playing_state());
    harness
        .get_all_by_label(english(Text::Device))
        .last()
        .expect("Device card heading")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Hide)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(hidden_keys(&harness).contains("section.device"));
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Listen)
    );
}

/// A faint tab picked in edit mode is not remembered once the edit mode ends.
#[test]
fn done_leaves_no_hidden_tab_remembered() {
    let mut harness = harness_for(playing_state());
    hide(&mut harness, &CustomKey::Tab(DashboardTab::Sound));
    start_customising(&mut harness);
    open_tab(&mut harness, Text::TabSound);
    harness.get_by_label(english(Text::CustomiseDone)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(tab_is_chosen(&harness, Text::TabListen));
    assert_eq!(harness.state().dashboard.view.tab, DashboardTab::Listen);
}

#[test]
fn a_click_on_the_shown_tab_writes_no_state_file() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_tab(&mut harness, Text::TabListen);
    let stored = std::fs::read_to_string(state_folder(&harness).join("denon-desktop.state.toml"))
        .expect("the test's own state file");
    assert_eq!(stored, RECEIVER_TABS_STATE, "nothing written");
}

/// The last visible part stays, also when its chip is clicked in edit mode.
#[test]
fn the_last_visible_chip_cannot_be_clicked_away() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    for tab in [
        DashboardTab::Listen,
        DashboardTab::Sound,
        DashboardTab::Zone2,
        DashboardTab::Device,
    ] {
        hide(&mut harness, &CustomKey::Tab(tab));
    }
    hide(&mut harness, &CustomKey::Section(SectionId::Hdmi));
    for value in [
        SignalValue::SampleRate,
        SignalValue::ChannelLayout,
        SignalValue::InputResolution,
        SignalValue::OutputResolution,
    ] {
        hide(&mut harness, &CustomKey::Item(ItemId::SignalChip(value)));
    }
    start_customising(&mut harness);
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(english(Text::InputFormat)))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let key = CustomKey::Item(ItemId::SignalChip(SignalValue::InputFormat)).key();
    assert!(!hidden_keys(&harness).contains(&key));
}

/// Only the left button, the keyboard and a screen reader move the volume slider; the middle
/// and the extra buttons used to set the volume to the pointer as well.
#[test]
fn other_mouse_buttons_leave_the_volume_alone() {
    let mut harness = harness(vec![living_room()], WIDE);
    for button in [
        PointerButton::Middle,
        PointerButton::Extra1,
        PointerButton::Extra2,
    ] {
        harness
            .get_all_by_role(Role::Slider)
            .next()
            .expect("volume slider")
            .click_button(button);
        harness.run_steps(SETTLE_FRAMES);
    }
    assert!(
        harness.state().actions.is_empty(),
        "{:?}",
        harness.state().actions
    );
}

/// While customising, the tab being edited stays on screen; it gives way at Done.
#[test]
fn edit_mode_stays_on_the_tab_being_edited() {
    let mut harness = harness_for_on(Text::TabDevice, playing_state());
    start_customising(&mut harness);
    let label = format!("{}: {}", english(Text::ShowSection), english(Text::Device));
    harness
        .get_by_role_and_label(Role::CheckBox, &label)
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(hidden_keys(&harness).contains("section.device"));
    assert!(tab_is_chosen(&harness, Text::TabDevice));
    harness.get_by_label(english(Text::CustomiseDone)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(tab_is_chosen(&harness, Text::TabListen));
}

/// A hidden tab looked at while customising is never stored as the remembered tab.
#[test]
fn a_hidden_tab_looked_at_while_customising_is_not_remembered() {
    let mut harness = harness_for(playing_state());
    hide(&mut harness, &CustomKey::Tab(DashboardTab::Sound));
    start_customising(&mut harness);
    open_tab(&mut harness, Text::TabSound);
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::Hide);
    assert_ne!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Sound)
    );
}

/// Switching receivers ends the edit mode and settles the tab like Done does.
#[test]
fn switching_receivers_while_customising_settles_the_tab() {
    let bedroom = device("Bedroom", 2, true, playing_state());
    let mut harness = harness(vec![living_room(), bedroom], WIDE);
    hide(&mut harness, &CustomKey::Tab(DashboardTab::Sound));
    start_customising(&mut harness);
    open_tab(&mut harness, Text::TabSound);
    harness.get_by_label("Bedroom").click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(harness.state().dashboard.view.tab, DashboardTab::Listen);
}

/// A tab the receiver's data emptied stays remembered; only the user's hiding moves it.
#[test]
fn a_tab_emptied_by_the_receiver_stays_remembered() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    {
        let signal = &mut harness.state_mut().devices[0].state.signal;
        signal.input_format = Some("---".to_owned());
        signal.sample_rate = Some("NON".to_owned());
        signal.channel_layout = Some("---".to_owned());
        signal.input_resolution = Some("---".to_owned());
        signal.output_resolution = Some("---".to_owned());
    }
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_role_and_label(Role::Tab, english(Text::TabZone2))
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Hide)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(hidden_keys(&harness).contains("tab.zone2"));
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Signal)
    );
}

/// A keyboard user sees which chip has the focus before pressing Space.
#[test]
fn a_focused_chip_shows_the_focus_ring() {
    const FOCUS_RING_WIDTH: f32 = 2.0;
    fn ring_colours(harness: &Harness<'_, Fixture>) -> Vec<eframe::egui::Color32> {
        fn walk(shape: &eframe::egui::Shape, out: &mut Vec<eframe::egui::Color32>) {
            match shape {
                eframe::egui::Shape::Rect(rect) if rect.stroke.width == FOCUS_RING_WIDTH => {
                    out.push(rect.stroke.color)
                }
                eframe::egui::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|inner| walk(inner, out))
                }
                _ => {}
            }
        }
        let mut colours = Vec::new();
        for clipped in &harness.output().shapes {
            walk(&clipped.shape, &mut colours);
        }
        colours
    }
    let accent = Tokens::dark().accent;
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    start_customising(&mut harness);
    assert!(!ring_colours(&harness).contains(&accent));
    harness
        .get_by_role_and_label(Role::CheckBox, &show_label(english(Text::InputFormat)))
        .focus();
    harness.run_steps(SETTLE_FRAMES);
    assert!(ring_colours(&harness).contains(&accent));
}

/// Inside a hidden section a row's menu brings the section back instead of hiding the row too.
#[test]
fn a_row_in_a_hidden_section_offers_to_show_it_again() {
    let mut harness = harness(vec![living_room()], WIDE);
    hide(&mut harness, &CustomKey::Section(SectionId::SignalLine));
    start_customising(&mut harness);
    pick_from_context_menu(&mut harness, "Dolby Atmos", Text::ShowAgain);
    assert!(!hidden_keys(&harness).contains("section.signal_line"));
    assert!(!hidden_keys(&harness).contains("item.signal_line"));
}

/// Switching receivers while customising settles the tab against the receiver being edited,
/// not the one switched to.
#[test]
fn a_switch_while_customising_settles_against_the_edited_receiver() {
    let mut harness = harness_on(
        Text::TabSound,
        vec![living_room(), bedroom_of_another_model()],
        WIDE,
    );
    harness
        .state_mut()
        .dashboard
        .customisations
        .entry("Other".to_owned())
        .or_default()
        .hide(&CustomKey::Tab(DashboardTab::Sound));
    start_customising(&mut harness);
    harness.get_by_label("Bedroom").click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(LIVING_ROOM).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(tab_is_chosen(&harness, Text::TabSound));
    assert_eq!(harness.state().dashboard.view.tab, DashboardTab::Sound);
}

/// A remembered tab the stored customisation hides gives way at start, so the next Customise
/// does not jump to it.
#[test]
fn a_hidden_remembered_tab_gives_way_at_start() {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        "dashboard_tab = \"device\"
start_tab = \"last_used\"

[customisations.Test]
hidden = [\"section.device\"]
collected = []
",
    )
    .expect("write");
    let mut harness = harness_in(vec![living_room()], Language::English, WIDE, folder.path());
    start_customising(&mut harness);
    assert!(tab_is_chosen(&harness, Text::TabListen));
}

/// A hidden tab looked at while customising never replaces the remembered tab.
#[test]
fn looking_at_a_hidden_tab_keeps_the_remembered_one() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    hide(&mut harness, &CustomKey::Tab(DashboardTab::Sound));
    start_customising(&mut harness);
    open_tab(&mut harness, Text::TabSound);
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Signal)
    );
}

/// A visible tab picked while customising is remembered at Done.
#[test]
fn a_tab_picked_while_customising_is_remembered_at_done() {
    let mut harness = harness_for(playing_state());
    start_customising(&mut harness);
    open_tab(&mut harness, Text::TabSignal);
    harness.get_by_label(english(Text::CustomiseDone)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Signal)
    );
}

/// The left button still moves the volume slider.
#[test]
fn the_left_button_moves_the_volume() {
    let mut harness = harness(vec![living_room()], WIDE);
    harness
        .get_all_by_role(Role::Slider)
        .next()
        .expect("volume slider")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let volume_sets = harness
        .state()
        .actions
        .iter()
        .filter(|(_, action)| matches!(action, Action::SetVolume { .. }))
        .count();
    assert!(volume_sets > 0, "{:?}", harness.state().actions);
}

/// The Audyssey box once sat on the separator line above its text.
#[test]
fn the_audyssey_checkbox_sits_beside_its_first_row() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    without_spread(&mut harness);
    start_customising(&mut harness);
    let label = format!(
        "{}: {}",
        english(Text::ShowSection),
        english(Text::Audyssey)
    );
    let checkbox = harness.get_by_role_and_label(Role::CheckBox, &label).rect();
    let first_row = harness
        .get_all_by_label(english(Text::DynamicEq))
        .next()
        .expect("first Audyssey row")
        .rect();
    assert!(
        (checkbox.center().y - first_row.center().y).abs() < CHECKBOX_ROW_TOLERANCE,
        "box {checkbox:?}, row {first_row:?}"
    );
}

/// A checkbox counts as beside its row when their centres are this close.
const CHECKBOX_ROW_TOLERANCE: f32 = 6.0;

fn collected_keys(harness: &Harness<'_, Fixture>) -> BTreeSet<String> {
    harness
        .state()
        .dashboard
        .customisations
        .get(TEST_MODEL)
        .cloned()
        .unwrap_or_default()
        .home_keys()
}

fn collect(harness: &mut Harness<'_, Fixture>, key: &CustomKey) {
    harness
        .state_mut()
        .dashboard
        .customisations
        .entry(TEST_MODEL.to_owned())
        .or_default()
        .collect(key);
    harness.run_steps(SETTLE_FRAMES);
}

fn has_home_tab(harness: &Harness<'_, Fixture>) -> bool {
    harness
        .query_by_role_and_label(Role::Tab, english(Text::TabHome))
        .is_some()
}

fn right_click(harness: &mut Harness<'_, Fixture>, label: &str) {
    harness
        .get_all_by_label(label)
        .next()
        .expect(label)
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
}

/// A collected part stays where it was and shows on Home too.
#[test]
fn add_to_home_makes_home_the_first_tab() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::AddToHome);
    assert_eq!(
        collected_keys(&harness),
        BTreeSet::from(["item.lfe".to_owned()])
    );
    let home = harness
        .get_by_role_and_label(Role::Tab, english(Text::TabHome))
        .rect();
    let listen = harness
        .get_by_role_and_label(Role::Tab, english(Text::TabListen))
        .rect();
    assert!(home.left() < listen.left());
    open_tab(&mut harness, Text::TabHome);
    assert!(harness.query_by_label(english(Text::Lfe)).is_some());
    assert!(harness.query_by_label(english(Text::ToneControl)).is_none());
}

#[test]
fn home_offers_remove_and_no_hide() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &lfe_key());
    open_tab(&mut harness, Text::TabHome);
    right_click(&mut harness, english(Text::Lfe));
    assert!(
        harness
            .query_by_label(english(Text::RemoveFromHome))
            .is_some()
    );
    assert!(harness.query_by_label(english(Text::Hide)).is_none());
}

#[test]
fn removing_the_last_part_leaves_home() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &lfe_key());
    open_tab(&mut harness, Text::TabHome);
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::RemoveFromHome);
    assert!(!has_home_tab(&harness));
    assert!(tab_is_chosen(&harness, Text::TabListen));
    assert!(collected_keys(&harness).is_empty());
    let stored = load_state(&state_folder(&harness));
    assert_eq!(
        stored.customisations[TEST_MODEL].collected,
        Some(BTreeSet::new())
    );
}

#[test]
fn a_row_in_a_collected_card_offers_removing_the_card() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &CustomKey::Section(SectionId::Sound));
    right_click(&mut harness, english(Text::Lfe));
    assert!(harness.query_by_label(english(Text::AddToHome)).is_none());
    harness.get_by_label(english(Text::RemoveFromHome)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(collected_keys(&harness).is_empty());
}

#[test]
fn home_in_edit_mode_has_no_checkboxes() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &lfe_key());
    open_tab(&mut harness, Text::TabHome);
    start_customising(&mut harness);
    assert!(tab_is_chosen(&harness, Text::TabHome));
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &show_label(english(Text::Lfe)))
            .is_none()
    );
    let home_checkbox = format!("{}: {}", english(Text::ShowTab), english(Text::TabHome));
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &home_checkbox)
            .is_none()
    );
}

/// The sound details change with the sound mode: Home emptied that way is not the user's doing.
#[test]
fn home_emptied_by_the_receiver_keeps_it_remembered() {
    let detail = SoundDetail::DialogueEnhancer(Intensity::Off);
    let mut harness = harness(vec![with_sound_detail(detail)], WIDE);
    collect(
        &mut harness,
        &CustomKey::Item(ItemId::SoundDetail(SoundDetailKind::DialogueEnhancer)),
    );
    open_tab(&mut harness, Text::TabHome);
    harness.state_mut().devices = vec![living_room()];
    harness.run_steps(SETTLE_FRAMES);
    assert!(!has_home_tab(&harness));
    assert!(tab_is_chosen(&harness, Text::TabListen));
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Home)
    );
}

#[test]
fn another_model_without_home_shows_its_first_tab() {
    let state = format!(
        "{RECEIVER_TABS_STATE}
[customisations.Other]
collected = []
"
    );
    let mut harness =
        harness_with_state_for(vec![living_room(), bedroom_of_another_model()], &state);
    collect(&mut harness, &lfe_key());
    open_tab(&mut harness, Text::TabHome);
    harness.get_by_label("Bedroom").click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!has_home_tab(&harness));
    assert!(tab_is_chosen(&harness, Text::TabListen));
}

#[test]
fn default_restores_the_default_home() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &lfe_key());
    start_customising(&mut harness);
    harness
        .get_by_label(english(Text::CustomiseDefault))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(english(Text::CustomiseResetConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let default: BTreeSet<String> = DEFAULT_HOME.iter().map(CustomKey::key).collect();
    assert_eq!(collected_keys(&harness), default);
    assert!(has_home_tab(&harness));
}

/// A harness that starts from the state file `content`.
fn harness_with_state(content: &str) -> Harness<'static, Fixture> {
    harness_with_state_for(vec![living_room()], content)
}

/// A first run: no state file, so the pre-filled Home opens.
fn fresh_harness(devices: Vec<DeviceModel>) -> Harness<'static, Fixture> {
    harness_with_state_for(devices, "")
}

fn harness_with_state_for(devices: Vec<DeviceModel>, content: &str) -> Harness<'static, Fixture> {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(folder.path().join("denon-desktop.state.toml"), content).expect("write");
    let mut harness = harness_in(devices, Language::English, WIDE, folder.path());
    harness.state_mut()._state_folder = Some(folder);
    harness
}

#[test]
fn open_at_start_home_opens_home() {
    let harness = harness_with_state(
        "dashboard_tab = \"sound\"
start_tab = \"home\"

[customisations.Test]
collected = [\"item.lfe\"]
",
    );
    assert!(tab_is_chosen(&harness, Text::TabHome));
}

#[test]
fn open_at_start_home_without_parts_opens_the_first_tab() {
    let harness = harness_with_state(
        "dashboard_tab = \"sound\"
start_tab = \"home\"

[customisations.Test]
collected = []
",
    );
    assert!(tab_is_chosen(&harness, Text::TabListen));
}

#[test]
fn open_at_start_keeps_the_last_used_tab_stored() {
    let harness = harness_with_state(
        "dashboard_tab = \"listen\"
start_tab = \"sound\"
",
    );
    assert!(tab_is_chosen(&harness, Text::TabSound));
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Listen)
    );
}

#[test]
fn the_settings_menu_sets_open_at_start() {
    let mut harness = harness_for(playing_state());
    let entries = [
        Text::LastUsedTab,
        Text::TabHome,
        Text::TabListen,
        Text::TabSound,
        Text::TabSignal,
        Text::TabZone2,
        Text::TabDevice,
    ];
    let count = |harness: &Harness<'_, Fixture>, text: Text| {
        harness.query_all_by_label(english(text)).count()
    };
    let before: Vec<usize> = entries.iter().map(|text| count(&harness, *text)).collect();
    harness.get_by_label(english(Text::Settings)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_role_and_label(Role::ComboBox, english(Text::OpenAtStart))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    // Each choice adds one node; the receiver tabs carry the same names.
    for (text, before) in entries.iter().zip(before) {
        assert_eq!(count(&harness, *text), before + 1, "{text:?}");
    }
    harness
        .get_all_by_label(english(Text::TabDevice))
        .find(|node| node.accesskit_node().role() != Role::Tab)
        .expect("the Device entry")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        load_state(&state_folder(&harness)).start_tab,
        StartTab::Tab(DashboardTab::Device)
    );
}

fn input_format_key() -> CustomKey {
    CustomKey::Item(ItemId::SignalChip(SignalValue::InputFormat))
}

/// A status box is drawn without `Edit::part`; its menu must still know it is on Home.
#[test]
fn a_chip_on_home_can_be_removed() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    pick_from_context_menu(&mut harness, english(Text::InputFormat), Text::AddToHome);
    open_tab(&mut harness, Text::TabHome);
    pick_from_context_menu(
        &mut harness,
        english(Text::InputFormat),
        Text::RemoveFromHome,
    );
    assert!(collected_keys(&harness).is_empty());
}

#[test]
fn a_chip_on_home_is_no_checkbox_in_edit_mode() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    collect(&mut harness, &input_format_key());
    open_tab(&mut harness, Text::TabHome);
    start_customising(&mut harness);
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &show_label(english(Text::InputFormat)))
            .is_none()
    );
}

#[test]
fn a_part_hidden_at_its_origin_can_be_removed_from_home() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    hide(&mut harness, &lfe_key());
    collect(&mut harness, &lfe_key());
    open_tab(&mut harness, Text::TabHome);
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::RemoveFromHome);
    assert!(collected_keys(&harness).is_empty());
}

/// Home belongs to one model; starting on another model is not the user emptying it.
#[test]
fn open_at_start_home_on_another_model_keeps_the_last_used_tab() {
    let harness = harness_with_state_for(
        vec![bedroom_of_another_model(), living_room()],
        "dashboard_tab = \"sound\"
start_tab = \"home\"

[customisations.Test]
collected = [\"item.lfe\"]

[customisations.Other]
collected = []
",
    );
    assert!(tab_is_chosen(&harness, Text::TabListen));
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Sound)
    );
}

/// The sound mode rows of Listen and Sound are the same controls; on Home they sit side by side.
#[test]
fn both_sound_cards_on_home_do_not_clash() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &CustomKey::Section(SectionId::ListenSound));
    collect(&mut harness, &CustomKey::Section(SectionId::Sound));
    open_tab(&mut harness, Text::TabHome);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.query_all_by_label(english(Text::SoundMode)).count(),
        2
    );
}

/// The "Open at start" fallback must not replace the tab shown last.
#[test]
fn a_hidden_open_at_start_tab_keeps_the_last_used_tab() {
    let harness = harness_with_state(
        "dashboard_tab = \"signal\"
start_tab = \"sound\"

[customisations.Test]
hidden = [\"tab.sound\"]
collected = []
",
    );
    assert!(tab_is_chosen(&harness, Text::TabListen));
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Signal)
    );
}

#[test]
fn done_without_a_pick_keeps_the_last_used_tab() {
    let mut harness = harness_with_state(
        "dashboard_tab = \"listen\"
start_tab = \"sound\"
",
    );
    start_customising(&mut harness);
    harness.get_by_label(english(Text::CustomiseDone)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        load_state(&state_folder(&harness)).dashboard_tab,
        Some(DashboardTab::Listen)
    );
}

#[test]
/// Default refills Home with the main zone, so Home stays on screen.
fn default_on_home_shows_the_default_home() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &lfe_key());
    open_tab(&mut harness, Text::TabHome);
    start_customising(&mut harness);
    harness
        .get_by_label(english(Text::CustomiseDefault))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(english(Text::CustomiseResetConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(tab_is_chosen(&harness, Text::TabHome));
    assert!(harness.query_by_label(english(Text::MainZone)).is_some());
}

#[test]
fn the_listen_sound_card_on_home_names_its_tab() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &CustomKey::Section(SectionId::ListenSound));
    collect(&mut harness, &CustomKey::Section(SectionId::Sound));
    open_tab(&mut harness, Text::TabHome);
    assert!(
        harness
            .query_by_label(english(Text::ListenSoundOnHome))
            .is_some()
    );
}

#[test]
fn the_settings_menu_marks_the_open_at_start_choice() {
    let mut harness = harness_with_state("start_tab = \"device\"\n");
    harness.get_by_label(english(Text::Settings)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_role_and_label(Role::ComboBox, english(Text::OpenAtStart))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let selected = |text: Text| {
        harness
            .get_all_by_label(english(text))
            .filter(|node| node.accesskit_node().role() != Role::Tab)
            .find_map(|node| node.accesskit_node().toggled())
    };
    assert_eq!(selected(Text::TabDevice), Some(Toggled::True));
    assert_eq!(selected(Text::LastUsedTab), Some(Toggled::False));
}

/// The top of the first node named `label` (a row's label comes before its control).
fn top_of(harness: &Harness<'_, Fixture>, label: &str) -> f32 {
    harness
        .get_all_by_label(label)
        .next()
        .expect(label)
        .rect()
        .top()
}

fn stored_order(harness: &Harness<'_, Fixture>, container: &str) -> Vec<String> {
    load_state(&state_folder(harness))
        .customisations
        .get(TEST_MODEL)
        .and_then(|customisation| customisation.order.get(container).cloned())
        .unwrap_or_default()
}

/// Rows, cards, chips and tabs can be reordered within their container.
#[test]
fn move_up_reorders_a_row() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    assert!(top_of(&harness, english(Text::Lfe)) > top_of(&harness, english(Text::SubwooferMode)));
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::MoveUp);
    assert!(top_of(&harness, english(Text::Lfe)) < top_of(&harness, english(Text::SubwooferMode)));
    let order = stored_order(&harness, "section.sound");
    let position = |key: &str| order.iter().position(|stored| stored == key);
    assert!(
        position("item.lfe") < position("item.subwoofer_mode"),
        "{order:?}"
    );
}

#[test]
fn move_up_is_disabled_on_the_first_row() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    right_click(&mut harness, english(Text::SoundMode));
    assert!(
        harness
            .get_by_label(english(Text::MoveUp))
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        !harness
            .get_by_label(english(Text::MoveDown))
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn move_right_reorders_the_tabs() {
    let mut harness = harness_for(playing_state());
    harness
        .get_by_role_and_label(Role::Tab, english(Text::TabListen))
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::MoveUp)).is_none());
    harness.get_by_label(english(Text::MoveRight)).click();
    harness.run_steps(SETTLE_FRAMES);
    let left = |text: Text| {
        harness
            .get_by_role_and_label(Role::Tab, english(text))
            .rect()
            .left()
    };
    assert!(left(Text::TabSound) < left(Text::TabListen));
    assert_eq!(
        stored_order(&harness, "tabs").first().map(String::as_str),
        Some("tab.sound")
    );
}

#[test]
fn the_fallback_opens_the_users_first_tab() {
    let harness = harness_with_state(
        "dashboard_tab = \"signal\"

[customisations.Test]
hidden = [\"tab.signal\"]
collected = []

[customisations.Test.order]
tabs = [\"tab.sound\", \"tab.listen\", \"tab.signal\", \"tab.zone2\", \"tab.device\"]
",
    );
    assert!(tab_is_chosen(&harness, Text::TabSound));
}

#[test]
fn a_card_moves_on_home() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    without_spread(&mut harness);
    collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
    collect(&mut harness, &CustomKey::Section(SectionId::Sound));
    open_tab(&mut harness, Text::TabHome);
    pick_from_context_menu(&mut harness, english(Text::MainZone), Text::MoveDown);
    let columns = load_state(&state_folder(&harness)).customisations[TEST_MODEL]
        .columns
        .get("tab.home")
        .cloned();
    assert_eq!(
        columns,
        Some(vec![
            vec!["section.sound".to_owned(), "section.main_zone".to_owned()],
            Vec::new()
        ])
    );
}

#[test]
fn default_clears_the_order() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::MoveUp);
    start_customising(&mut harness);
    harness
        .get_by_label(english(Text::CustomiseDefault))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(english(Text::CustomiseResetConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(stored_order(&harness, "section.sound").is_empty());
    assert!(top_of(&harness, english(Text::Lfe)) > top_of(&harness, english(Text::SubwooferMode)));
}

#[test]
fn read_only_values_move_up_and_down() {
    let mut harness = harness_for_on(Text::TabSignal, playing_state());
    right_click(&mut harness, english(Text::InputFormat));
    assert!(harness.query_by_label(english(Text::MoveDown)).is_some());
    assert!(harness.query_by_label(english(Text::MoveRight)).is_none());
}

fn handle_label(part: &str) -> String {
    format!("{}: {part}", english(Text::DragHandle))
}

/// Presses on `from`, moves in steps to `to` and releases there.
fn drag(harness: &mut Harness<'_, Fixture>, from: eframe::egui::Pos2, to: eframe::egui::Pos2) {
    harness.hover_at(from);
    harness.run_steps(2);
    harness.drag_at(from);
    harness.run_steps(2);
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_steps(2);
    }
    harness.drop_at(to);
    harness.run_steps(SETTLE_FRAMES);
}

fn centre_of_handle(harness: &Harness<'_, Fixture>, part: &str) -> eframe::egui::Pos2 {
    harness.get_by_label(&handle_label(part)).rect().center()
}

fn lower_half(harness: &Harness<'_, Fixture>, label: &str) -> eframe::egui::Pos2 {
    let rect = harness.get_all_by_label(label).next().expect(label).rect();
    eframe::egui::pos2(rect.center().x, rect.bottom() - 1.0)
}

#[test]
fn dragging_a_row_below_the_next_reorders_it() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    let from = centre_of_handle(&harness, english(Text::SubwooferMode));
    let to = lower_half(&harness, english(Text::Lfe));
    drag(&mut harness, from, to);
    assert!(top_of(&harness, english(Text::SubwooferMode)) > top_of(&harness, english(Text::Lfe)));
}

/// Released over the list of parts, a dragged part moved in the card hidden behind it.
#[test]
fn a_part_released_over_the_chooser_stays_where_it_is() {
    let mut harness = harness_on(Text::TabSound, vec![living_room()], SMALLEST_WINDOW);
    start_customising(&mut harness);
    open_chooser(&mut harness);
    let from = centre_of_handle(&harness, english(Text::SubwooferMode));
    let covered = centre_of_handle(&harness, english(Text::Lfe)).y + 8.0;
    let chooser = rect_of(&harness, english(Text::Search));
    drag(&mut harness, from, Pos2::new(chooser.center().x, covered));
    assert_eq!(
        stored_order(&harness, "section.sound"),
        Vec::<String>::new()
    );
}

/// A wheel movement glides to its end over several frames.
const SCROLL_FRAMES: usize = 60;

/// Released over the header, a part moved behind a row that was scrolled out of sight there.
#[test]
fn a_part_released_over_the_header_stays_where_it_is() {
    // Enough rows that the first one can be scrolled up to the tab row.
    let model = with_every_row(false);
    let mut harness = harness_on(Text::TabSound, vec![model], SMALLEST_WINDOW);
    start_customising(&mut harness);
    let tabs = harness
        .get_by_role_and_label(Role::Tab, english(Text::TabSound))
        .rect();
    // As far as brings the first row level with the tab row.
    let mode = centre_of_handle(&harness, english(Text::SoundMode));
    harness.hover_at(mode);
    harness.event(eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, tabs.center().y - mode.y),
        phase: eframe::egui::TouchPhase::Move,
        modifiers: eframe::egui::Modifiers::NONE,
        source: eframe::egui::MouseWheelSource::Unknown,
    });
    harness.run_steps(SCROLL_FRAMES);
    let hidden = centre_of_handle(&harness, english(Text::SoundMode));
    assert!((hidden.y - tabs.center().y).abs() < 8.0, "{hidden} {tabs}");
    let from = centre_of_handle(&harness, english(Text::SubwooferMode));
    drag(&mut harness, from, Pos2::new(from.x + 100.0, hidden.y));
    assert_eq!(
        stored_order(&harness, "section.sound"),
        Vec::<String>::new()
    );
}

#[test]
fn dragging_a_row_onto_another_card_does_nothing() {
    let mut harness = harness_for(playing_state());
    start_customising(&mut harness);
    let from = centre_of_handle(&harness, english(Text::Volume));
    let to = lower_half(&harness, english(Text::SoundMode));
    drag(&mut harness, from, to);
    let stored = load_state(&state_folder(&harness)).customisations[TEST_MODEL].clone();
    assert!(stored.order.is_empty() && stored.columns.is_empty());
}

#[test]
fn dragging_a_listen_card_into_the_other_column() {
    let mut harness = harness_for(playing_state());
    start_customising(&mut harness);
    let from = centre_of_handle(&harness, english(Text::MainZone));
    let to = lower_half(&harness, english(Text::NowPlaying));
    drag(&mut harness, from, to);
    let columns = load_state(&state_folder(&harness)).customisations[TEST_MODEL]
        .columns
        .get("tab.listen")
        .cloned()
        .unwrap_or_default();
    assert!(
        columns
            .get(1)
            .is_some_and(|column| column.contains(&"section.main_zone".to_owned())),
        "{columns:?}"
    );
}

#[test]
fn dragging_a_tab_reorders_the_tab_bar() {
    let mut harness = harness_for(playing_state());
    start_customising(&mut harness);
    let listen = harness
        .get_by_role_and_label(Role::Tab, english(Text::TabListen))
        .rect();
    let sound = harness
        .get_by_role_and_label(Role::Tab, english(Text::TabSound))
        .rect();
    drag(
        &mut harness,
        listen.center(),
        eframe::egui::pos2(sound.right() - 2.0, sound.center().y),
    );
    let left = |text: Text| {
        harness
            .get_by_role_and_label(Role::Tab, english(text))
            .rect()
            .left()
    };
    assert!(left(Text::TabSound) < left(Text::TabListen));
}

/// Outside the edit mode nothing can be dragged, so the volume slider keeps working as before.
#[test]
fn outside_edit_mode_there_are_no_drag_handles() {
    let harness = harness_for(playing_state());
    assert!(
        harness
            .query_by_label(&handle_label(english(Text::Volume)))
            .is_none()
    );
}

fn stored_appearance(harness: &Harness<'_, Fixture>) -> Appearance {
    load_state(&state_folder(harness)).appearance
}

fn open_appearance_menu(harness: &mut Harness<'_, Fixture>) {
    open_settings_tab(harness, Text::Appearance);
}

fn open_colours_menu(harness: &mut Harness<'_, Fixture>) {
    open_settings_tab(harness, Text::Colours);
}

/// The colours tab with the accent's picker open.
fn open_accent_picker(harness: &mut Harness<'_, Fixture>) {
    open_colours_menu(harness);
    harness
        .get_by_role_and_label(Role::ColorWell, english(Text::AccentColour))
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

fn open_settings_tab(harness: &mut Harness<'_, Fixture>, tab: Text) {
    harness.get_by_label(english(Text::Settings)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(tab)).click();
    harness.run_steps(SETTLE_FRAMES);
}

/// The language can be chosen in the settings.
#[test]
fn the_language_is_chosen_in_the_settings() {
    let mut harness = harness_for(playing_state());
    harness.get_by_label(english(Text::Settings)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_role_and_label(Role::RadioGroup, english(Text::LanguageSetting))
            .is_some()
    );
    harness
        .get_by_label(english(Text::LanguageNameGerman))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(harness.state().dashboard.view.language, Language::German);
    assert_eq!(
        load_state(&state_folder(&harness)).language,
        Some(Language::German)
    );
}

/// The settings are split into tabs.
#[test]
fn settings_are_split_into_tabs() {
    let mut harness = harness_for(playing_state());
    harness.get_by_label(english(Text::Settings)).click();
    harness.run_steps(SETTLE_FRAMES);
    let shows = |harness: &Harness<'_, Fixture>, text: Text| {
        harness
            .query_by_role_and_label(Role::Label, english(text))
            .is_some()
    };
    assert!(shows(&harness, Text::ShowReceiverNames));
    assert!(!shows(&harness, Text::Zoom));
    harness.get_by_label(english(Text::Appearance)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(shows(&harness, Text::Zoom));
    assert!(!shows(&harness, Text::ShowReceiverNames));
    assert!(!shows(&harness, Text::AccentAndStatus));
    harness.get_by_label(english(Text::Colours)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(shows(&harness, Text::AccentAndStatus));
    assert!(!shows(&harness, Text::Zoom));
}

/// Light/dark, zoom and accent colour apply to the whole app.
#[test]
fn the_appearance_menu_stores_a_choice() {
    let mut harness = harness_for(playing_state());
    open_appearance_menu(&mut harness);
    for group in [Text::Zoom, Text::ThemeSystem] {
        assert!(
            harness.query_by_label(english(group)).is_some(),
            "{group:?}"
        );
    }
    harness.get_by_label(english(Text::ThemeDark)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(stored_appearance(&harness).theme, ThemeChoice::Dark);
}

#[test]
fn light_stays_light_when_windows_turns_dark() {
    let mut harness = harness_with_state("[appearance]\ntheme = \"light\"\n");
    harness.input_mut().system_theme = Some(Theme::Dark);
    harness.run_steps(SETTLE_FRAMES);
    assert!(!harness.state().dashboard.view.dark);
    assert_eq!(Tokens::get(&harness.ctx), Tokens::light());
}

#[test]
fn ctrl_plus_stores_the_zoom() {
    let mut harness = harness_for(playing_state());
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::Plus);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(stored_appearance(&harness).zoom_percent, 110);
}

#[test]
fn zoom_stops_at_the_maximum() {
    let mut harness = harness_with_state("[appearance]\nzoom_percent = 150\n");
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::Plus);
    harness.run_steps(SETTLE_FRAMES);
    assert!((harness.ctx.zoom_factor() - 1.5).abs() < 0.001);
    assert_eq!(harness.state().dashboard.view.appearance.zoom_percent, 150);
}

fn row_gap(harness: &Harness<'_, Fixture>) -> f32 {
    top_of(harness, english(Text::Mute)) - top_of(harness, english(Text::Power))
}

/// There is no density choice; everyone gets the compact spacing.
#[test]
fn rows_are_compact_by_default() {
    let default = harness_for(playing_state());
    let compact = harness_with_state(
        "[appearance]
density = \"compact\"
",
    );
    assert_eq!(row_gap(&default), row_gap(&compact));
}

#[test]
fn an_old_density_choice_is_ignored() {
    let default = harness_for(playing_state());
    let spacious = harness_with_state(
        "[appearance]
density = \"spacious\"
",
    );
    assert_eq!(row_gap(&default), row_gap(&spacious));
}

#[test]
fn appearance_default_restores() {
    let mut harness = harness_with_state(
        "[appearance]\ntheme = \"dark\"\ndensity = \"spacious\"\naccent = \"#ffd400\"\n",
    );
    open_appearance_menu(&mut harness);
    harness.get_by_label(english(Text::ResetAppearance)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(stored_appearance(&harness), Appearance::default());
}

/// The volume scale and the greyed-out settings are chosen on General, so the reset of the looks
/// leaves them.
#[test]
fn appearance_default_keeps_the_general_settings() {
    use denon_desktop::appearance::VolumeScale;
    let mut harness = harness_with_state(
        "[appearance]\nvolume_scale = \"absolute\"\nshow_unavailable = true\nzoom_percent = 120\n",
    );
    open_appearance_menu(&mut harness);
    harness.get_by_label(english(Text::ResetAppearance)).click();
    harness.run_steps(SETTLE_FRAMES);
    let stored = stored_appearance(&harness);
    assert_eq!(stored.zoom_percent, Appearance::default().zoom_percent);
    assert_eq!(stored.volume_scale, VolumeScale::Absolute);
    assert!(stored.show_unavailable);
}

/// egui keeps one popup open per window: a colour button inside the menu closed the menu and
/// never showed its picker.
#[test]
fn the_accent_picker_shows_in_the_menu_and_sets_a_colour() {
    let mut harness = harness_for(playing_state());
    open_accent_picker(&mut harness);
    let wheel = harness.get_by_label(english(Text::AccentWheel)).rect();
    click_at(&mut harness, wheel.center());
    assert!(stored_appearance(&harness).accent.is_some());
}

fn click_at(harness: &mut Harness<'_, Fixture>, position: eframe::egui::Pos2) {
    harness.hover_at(position);
    harness.run_steps(2);
    harness.drag_at(position);
    harness.run_steps(2);
    harness.drop_at(position);
    harness.run_steps(SETTLE_FRAMES);
}

fn hex_field_text(harness: &Harness<'_, Fixture>) -> String {
    harness
        .get_by_label(english(Text::HexCode))
        .accesskit_node()
        .value()
        .unwrap_or_default()
}

/// Clicks into the field, selects what is there and types `code` over it.
fn replace_hex_code(harness: &mut Harness<'_, Fixture>, code: &str) {
    harness.get_by_label(english(Text::HexCode)).scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::HexCode)).click();
    harness.run_steps(2);
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
    harness.get_by_label(english(Text::HexCode)).type_text(code);
}

const BASE_COLOUR_TEXTS: [Text; 10] = [
    Text::ColourCanvas,
    Text::ColourCard,
    Text::ColourCardBorder,
    Text::ColourField,
    Text::ColourFieldBorder,
    Text::ColourHover,
    Text::ColourPressed,
    Text::ColourText,
    Text::ColourTextDim,
    Text::ColourTextFaint,
];

/// The accessible name of a base colour's swatch in the light or dark column.
fn swatch_label(colour: Text, theme: Text) -> String {
    format!("{} ({})", english(colour), english(theme))
}

fn click_swatch(harness: &mut Harness<'_, Fixture>, label: &str) {
    harness
        .get_by_role_and_label(Role::ColorWell, label)
        .scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_role_and_label(Role::ColorWell, label)
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

/// Besides the accent, the other colours can be changed too.
#[test]
fn the_colours_tab_lists_every_colour() {
    let mut harness = harness_for(playing_state());
    open_colours_menu(&mut harness);
    for status in [Text::ColourSuccess, Text::ColourWarning, Text::ColourDanger] {
        assert!(
            harness
                .query_by_role_and_label(Role::ColorWell, english(status))
                .is_some(),
            "{status:?}"
        );
    }
    for colour in BASE_COLOUR_TEXTS {
        for theme in [Text::ThemeLight, Text::ThemeDark] {
            let label = swatch_label(colour, theme);
            assert!(
                harness
                    .query_by_role_and_label(Role::ColorWell, &label)
                    .is_some(),
                "{label}"
            );
        }
    }
}

#[test]
fn a_base_colour_is_chosen_from_its_swatch() {
    let mut harness = harness_for(playing_state());
    open_colours_menu(&mut harness);
    click_swatch(
        &mut harness,
        &swatch_label(Text::ColourCard, Text::ThemeDark),
    );
    replace_hex_code(&mut harness, "#010203");
    harness.run_steps(SETTLE_FRAMES);
    let colours = stored_appearance(&harness).colours;
    assert_eq!(colours.dark.get(BaseColour::Card), Some(Rgb([1, 2, 3])));
    assert_eq!(colours.light.get(BaseColour::Card), None);
}

#[test]
fn a_status_colour_is_chosen_from_its_swatch() {
    let mut harness = harness_for(playing_state());
    open_colours_menu(&mut harness);
    click_swatch(&mut harness, english(Text::ColourDanger));
    replace_hex_code(&mut harness, "#090807");
    harness.run_steps(SETTLE_FRAMES);
    let colours = stored_appearance(&harness).colours;
    assert_eq!(
        colours.status.get(StatusColour::Danger),
        Some(Rgb([9, 8, 7]))
    );
}

#[test]
fn the_reset_brings_the_built_in_colours_back() {
    let mut harness = harness_with_state(
        "[appearance.colours.status]
danger = \"#090807\"
[appearance.colours.dark]
card = \"#010203\"
",
    );
    open_colours_menu(&mut harness);
    harness.get_by_label(english(Text::ResetAppearance)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(stored_appearance(&harness).colours.is_empty());
}

/// A colour wheel and a hex code instead of three sliders.
#[test]
fn clicking_the_wheel_chooses_a_colour() {
    let mut harness = harness_with_state("[appearance]\naccent = \"#ffffff\"\n");
    open_accent_picker(&mut harness);
    let wheel = harness.get_by_label(english(Text::AccentWheel)).rect();
    click_at(
        &mut harness,
        eframe::egui::pos2(wheel.right() - 1.0, wheel.center().y),
    );
    let Some(Rgb([red, green, blue])) = stored_appearance(&harness).accent else {
        panic!("no accent stored");
    };
    assert!(
        red == 255 && green < 20 && blue < 20,
        "{red} {green} {blue}"
    );
}

#[test]
fn a_typed_hex_code_is_stored() {
    let mut harness = harness_for(playing_state());
    open_accent_picker(&mut harness);
    replace_hex_code(&mut harness, "#a3a0d8");
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        stored_appearance(&harness).accent,
        Some(Rgb([0xa3, 0xa0, 0xd8]))
    );
}

#[test]
fn a_partial_hex_code_stores_nothing_and_stays() {
    let mut harness = harness_with_state("[appearance]\naccent = \"#ffd400\"\n");
    open_accent_picker(&mut harness);
    replace_hex_code(&mut harness, "#a3a");
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        stored_appearance(&harness).accent,
        Some(Rgb([0xff, 0xd4, 0x00]))
    );
    assert_eq!(hex_field_text(&harness), "#a3a");
    let elsewhere = harness
        .get_by_label(english(Text::AccentAndStatus))
        .rect()
        .center();
    click_at(&mut harness, elsewhere);
    assert_eq!(hex_field_text(&harness), "#ffd400");
}

#[test]
fn the_wheel_shows_the_default_blue_without_an_accent() {
    let mut harness = harness_for(playing_state());
    open_accent_picker(&mut harness);
    let accent = Tokens::get(&harness.ctx).accent;
    let expected = denon_desktop::colour::hex_of(Rgb([accent.r(), accent.g(), accent.b()]));
    assert_eq!(hex_field_text(&harness), expected);
}

#[test]
fn the_hue_and_saturation_sliders_are_gone() {
    let mut harness = harness_for(playing_state());
    open_colours_menu(&mut harness);
    assert!(harness.query_by_label("Hue").is_none());
    assert!(harness.query_by_label("Saturation").is_none());
    assert!(
        harness
            .query_by_label(english(Text::AccentBrightness))
            .is_some()
    );
}

/// The handle is for the mouse; the menu's moves serve the keyboard, so no extra Tab stop.
#[test]
fn the_drag_handle_is_not_a_tab_stop() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    let label = handle_label(english(Text::Lfe));
    let handle = harness.get_by_label(&label);
    let focusable = handle
        .accesskit_node()
        .data()
        .supports_action(eframe::egui::accesskit::Action::Focus);
    assert!(!focusable);
}

#[test]
fn cards_on_home_can_be_dragged_in_edit_mode() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
    collect(&mut harness, &CustomKey::Section(SectionId::Sound));
    open_tab(&mut harness, Text::TabHome);
    start_customising(&mut harness);
    assert!(
        harness
            .query_by_label(&handle_label(english(Text::MainZone)))
            .is_some()
    );
}

/// The tallest open drop-down (egui keeps it in a foreground area).
fn popup_height(harness: &Harness<'_, Fixture>) -> f32 {
    harness.ctx.memory(|memory| {
        memory
            .layer_ids()
            .filter(|layer| layer.order == eframe::egui::Order::Foreground)
            .filter_map(|layer| memory.area_rect(layer.id))
            .map(|rect| rect.height())
            .fold(0.0, f32::max)
    })
}

/// Switching the category made the drop-down jump small (Pure has two entries).
#[test]
fn the_sound_mode_menu_keeps_its_height_across_categories() {
    let mut harness = harness(vec![with_sound_mode_menu()], WIDE);
    open_sound_mode_picker(&mut harness);
    let before = popup_height(&harness);
    assert!(before > 0.0);
    harness
        .get_by_label(english(Text::SoundCategoryPure))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let after = popup_height(&harness);
    assert!((after - before).abs() < 1.0, "{before} -> {after}");
}

/// A drag straight down the handle column was not recognised; the drop only
/// worked once the pointer swung right over the row's text.
#[test]
fn dragging_straight_down_the_handles_reorders_a_row() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    let from = centre_of_handle(&harness, english(Text::SubwooferMode));
    let target = harness
        .get_by_label(&handle_label(english(Text::Lfe)))
        .rect();
    let to = eframe::egui::pos2(from.x, target.bottom() - 1.0);
    drag(&mut harness, from, to);
    assert!(top_of(&harness, english(Text::SubwooferMode)) > top_of(&harness, english(Text::Lfe)));
}

/// Column moves by hand, as with "Two columns when there is room" switched off; with it on, a
/// tab whose right column is empty is spread anyway.
fn without_spread(harness: &mut Harness<'_, Fixture>) {
    harness.state_mut().dashboard.view.appearance.auto_columns = false;
    harness.run_steps(SETTLE_FRAMES);
}

/// Whether the cards titled `first` and `second` stand on one line, `first` on the left.
fn titles_side_by_side(harness: &Harness<'_, Fixture>, first: Text, second: Text) -> bool {
    let first = card_title(harness, first);
    let second = card_title(harness, second);
    (first.top() - second.top()).abs() < SAME_LINE && first.left() < second.left()
}

/// A card's title, not the tab of the same name (Sound).
fn card_title(harness: &Harness<'_, Fixture>, title: Text) -> Rect {
    harness
        .get_all_by_label(english(title))
        .find(|node| node.accesskit_node().role() != Role::Tab)
        .expect("card title")
        .rect()
}

/// A tab with all its cards in one column spreads them over two when there is room, unless
/// switched off in Settings.
#[test]
fn home_cards_stand_side_by_side_when_there_is_room() {
    let harness = home_with_two_cards();
    assert!(titles_side_by_side(&harness, Text::MainZone, Text::Sound));
}

#[test]
fn home_cards_stay_in_one_column_with_two_columns_switched_off() {
    let mut harness = home_with_two_cards();
    harness.state_mut().dashboard.view.appearance.auto_columns = false;
    harness.run_steps(SETTLE_FRAMES);
    let main_zone = card_title(&harness, Text::MainZone);
    let sound = card_title(&harness, Text::Sound);
    assert!(sound.top() > main_zone.bottom(), "{main_zone:?} {sound:?}");
}

#[test]
fn customise_shows_the_cards_spread_as_outside_it() {
    let mut harness = home_with_two_cards();
    start_customising(&mut harness);
    assert!(titles_side_by_side(&harness, Text::MainZone, Text::Sound));
}

/// The Sound tab with its own rows, sound details and channel levels of about the same height.
fn sound_in_three_parts() -> DeviceModel {
    let mut state = playing_state();
    state.audio.sound_details = [
        SoundDetail::DialogueEnhancer(Intensity::Off),
        SoundDetail::AudioDelay(40),
        SoundDetail::BassSync(0),
        SoundDetail::GraphicEq(false),
    ]
    .into_iter()
    .map(|detail| (detail.kind(), detail))
    .collect();
    for channel in [
        KnownChannel::FrontLeft,
        KnownChannel::FrontRight,
        KnownChannel::Center,
        KnownChannel::SurroundLeft,
        KnownChannel::SurroundRight,
    ] {
        let level = ChannelLevel::from_decibels(0.0).expect("valid level");
        state
            .audio
            .channel_volumes
            .insert(Channel::Known(channel), level);
    }
    device(LIVING_ROOM, 2, true, state)
}

fn with_third_column(harness: &mut Harness<'_, Fixture>) {
    harness.state_mut().dashboard.view.appearance.third_column = true;
    harness.run_steps(SETTLE_FRAMES);
}

fn sound_stands_in_three_columns(harness: &Harness<'_, Fixture>) -> bool {
    titles_side_by_side(harness, Text::Sound, Text::SoundDetails)
        && titles_side_by_side(harness, Text::SoundDetails, Text::ChannelLevels)
}

#[test]
fn a_wide_window_shows_a_tab_in_three_columns() {
    let mut harness = harness_on(
        Text::TabSound,
        vec![sound_in_three_parts()],
        THREE_CARDS_WIDE,
    );
    with_third_column(&mut harness);
    assert!(sound_stands_in_three_columns(&harness));
    // A card's title stands at most this far inside its edge.
    const CARD_PADDING: f32 = 12.0;
    let first_tab = harness
        .get_by_role_and_label(Role::Tab, english(Text::TabListen))
        .rect();
    let inset = card_title(&harness, Text::Sound).left() - first_tab.left();
    assert!(
        (0.0..CARD_PADDING).contains(&inset),
        "the tab row starts with the cards: {inset}"
    );
    assert!(stored_columns(&harness, "tab.sound").is_empty());

    start_customising(&mut harness);
    assert!(
        !sound_stands_in_three_columns(&harness),
        "customising arranges two columns"
    );
}

#[test]
fn a_window_for_two_cards_keeps_two_columns() {
    let mut harness = harness_on(Text::TabSound, vec![sound_in_three_parts()], WIDE);
    with_third_column(&mut harness);
    assert!(!sound_stands_in_three_columns(&harness));
}

#[test]
fn with_two_columns_switched_off_a_wide_window_adds_none() {
    let mut harness = harness_on(
        Text::TabSound,
        vec![sound_in_three_parts()],
        THREE_CARDS_WIDE,
    );
    with_third_column(&mut harness);
    without_spread(&mut harness);
    assert!(!sound_stands_in_three_columns(&harness));
}

/// A part moved by its menu goes to the other one of the two stored columns.
#[test]
fn a_move_in_three_columns_is_stored_in_two() {
    let mut harness = harness_on(
        Text::TabSound,
        vec![sound_in_three_parts()],
        THREE_CARDS_WIDE,
    );
    with_third_column(&mut harness);
    assert!(sound_stands_in_three_columns(&harness));
    pick_from_context_menu(
        &mut harness,
        english(Text::ChannelLevels),
        Text::ToOtherColumn,
    );
    assert_eq!(
        stored_columns(&harness, "tab.sound"),
        [
            vec![
                "section.sound".to_owned(),
                "section.channel_levels".to_owned()
            ],
            vec!["section.sound_details".to_owned()]
        ]
    );
    assert!(titles_side_by_side(
        &harness,
        Text::ChannelLevels,
        Text::SoundDetails
    ));
}

/// Right-clicks the card titled `title`, not the tab of the same name.
fn open_card_menu(harness: &mut Harness<'_, Fixture>, title: Text) {
    harness
        .get_all_by_label(english(title))
        .find(|node| node.accesskit_node().role() != Role::Tab)
        .expect("card title")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
}

fn menu_offers(harness: &Harness<'_, Fixture>, entry: Text) -> bool {
    harness
        .query_by_label(english(entry))
        .is_some_and(|entry| !entry.accesskit_node().is_disabled())
}

/// The first card of the right stored column would go to the end of the left one, which reads
/// the same over three columns.
#[test]
fn three_columns_offer_no_column_change_that_shows_nothing() {
    for (size, offered) in [(THREE_CARDS_WIDE, false), (WIDE, true)] {
        let mut harness = harness_on(Text::TabSound, vec![sound_in_three_parts()], size);
        with_third_column(&mut harness);
        open_card_menu(&mut harness, Text::SoundDetails);
        assert!(menu_offers(&harness, Text::CustomiseMenu));
        assert_eq!(
            menu_offers(&harness, Text::ToOtherColumn),
            offered,
            "{size:?}"
        );
    }
}

/// Channel levels taken out of the card by hand stand where three columns put them anyway.
#[test]
fn three_columns_offer_no_way_back_that_shows_nothing() {
    for (size, offered) in [(THREE_CARDS_WIDE, false), (WIDE, true)] {
        let mut harness = harness_on(Text::TabSound, vec![sound_in_three_parts()], size);
        with_third_column(&mut harness);
        channel_levels_on_the_right(&mut harness);
        open_card_menu(&mut harness, Text::ChannelLevels);
        assert!(menu_offers(&harness, Text::CustomiseMenu));
        assert_eq!(
            menu_offers(&harness, Text::BackIntoCard),
            offered,
            "{size:?}"
        );
    }
}

fn listen_while(state: ReceiverState, size: Vec2) -> Harness<'static, Fixture> {
    let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], size);
    with_third_column(&mut harness);
    harness
}

fn playing_song() -> ReceiverState {
    let mut state = playback_state(PlayState::Play, MediaKind::Track);
    if let Some(media) = &mut state.media {
        media.artist = Some("ARTIST_NAME".to_owned());
        media.album = Some("ALBUM_TITLE".to_owned());
        media.source_id = Some(1024);
    }
    state
}

/// The last card of the left stored column would become the first of the right one, which reads
/// the same over three columns; it goes past the card that stands there.
#[test]
fn a_move_down_at_a_column_edge_shows_in_three_columns() {
    let after_move = |size: Vec2| {
        let mut harness = listen_while(playing_song(), size);
        open_card_menu(&mut harness, Text::Sound);
        harness.get_by_label(english(Text::MoveDown)).click();
        harness.run_steps(SETTLE_FRAMES);
        stored_columns(&harness, "tab.listen")
    };
    let [main, sound, playing, queue] = [
        "section.main_zone",
        "section.listen_sound",
        "section.now_playing",
        "section.queue",
    ]
    .map(str::to_owned);
    assert_eq!(
        after_move(THREE_CARDS_WIDE),
        [
            vec![main.clone()],
            vec![playing.clone(), sound.clone(), queue.clone()]
        ]
    );
    assert_eq!(after_move(WIDE), [vec![main], vec![sound, playing, queue]]);
}

#[test]
fn a_move_up_at_a_column_edge_shows_in_three_columns() {
    let mut harness = listen_while(playing_song(), THREE_CARDS_WIDE);
    open_card_menu(&mut harness, Text::NowPlaying);
    harness.get_by_label(english(Text::MoveUp)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        stored_columns(&harness, "tab.listen"),
        [
            vec![
                "section.main_zone".to_owned(),
                "section.now_playing".to_owned(),
                "section.listen_sound".to_owned()
            ],
            vec!["section.queue".to_owned()]
        ]
    );
}

/// A control must not change its column because the next title is a station.
#[test]
fn the_columns_do_not_follow_what_is_playing() {
    let mut station = playback_state(PlayState::Play, MediaKind::Station);
    if let Some(media) = &mut station.media {
        media.station = Some("STATION_NAME".to_owned());
    }
    let mut nothing = playback_state(PlayState::Stop, MediaKind::Track);
    nothing.media = None;
    if let Some(playback) = &mut nothing.playback {
        playback.progress = None;
    }
    let columns = |state: ReceiverState| {
        let harness = listen_while(state, THREE_CARDS_WIDE);
        [Text::Sound, Text::NowPlaying, Text::Queue].map(|title| card_title(&harness, title).left())
    };
    let song = columns(playing_song());
    assert_eq!(columns(station), song, "a station");
    assert_eq!(columns(nothing), song, "nothing playing");
    // Without a HEOS player there is no queue card; the controls stay where they are.
    let harness = listen_while(playing_state(), THREE_CARDS_WIDE);
    assert_eq!(
        card_title(&harness, Text::Sound).left(),
        song[0],
        "no player"
    );
}

/// The third column takes the speaker grids out of the copied Signal card.
#[test]
fn a_part_split_off_a_copied_card_is_removed_with_the_copy() {
    let mut model = with_speaker_map(0);
    model.state.signal.sample_rate = Some("48 kHz".to_owned());
    model.state.signal.channel_layout = Some("2/0/.0".to_owned());
    model.state.signal.output_resolution = Some("1080p50".to_owned());
    let mut harness = harness_on(Text::TabZone2, vec![model], THREE_CARDS_WIDE);
    with_third_column(&mut harness);
    add_to_tab(
        &mut harness,
        DashboardTab::Zone2,
        &CustomKey::Section(SectionId::Signal),
    );
    let speakers = card_title(&harness, Text::ActiveSpeakers);
    let signal = card_title(&harness, Text::Signal);
    assert!(speakers.left() > signal.left(), "{speakers:?} {signal:?}");
    open_card_menu(&mut harness, Text::ActiveSpeakers);
    assert!(!menu_offers(&harness, Text::Hide));
    harness.get_by_label(english(Text::RemoveFromTab)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(stored_added(&harness, "tab.zone2").is_empty());
    open_tab(&mut harness, Text::TabSignal);
    assert!(card_title(&harness, Text::ActiveSpeakers).is_positive());
}

/// Moves work on the columns the user sees: the spread right card goes back to the left.
#[test]
fn to_the_other_column_moves_a_spread_card_left() {
    let mut harness = home_with_two_cards();
    // The card's title, not the tab of the same name.
    harness
        .get_all_by_label(english(Text::Sound))
        .last()
        .expect("Sound card")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::ToOtherColumn)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        stored_columns(&harness, "tab.home"),
        [
            vec!["section.main_zone".to_owned(), "section.sound".to_owned()],
            Vec::new()
        ]
    );
}

/// The third column needs the spreading over two; without it the choice is greyed.
#[test]
fn the_third_column_is_chosen_in_settings() {
    let mut harness = harness_for(playing_state());
    open_appearance_menu(&mut harness);
    harness
        .get_by_role_and_label(Role::Switch, english(Text::ThirdColumn))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(stored_appearance(&harness).third_column);
    harness
        .get_by_role_and_label(Role::Switch, english(Text::AutoColumns))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let choice = harness.get_by_role_and_label(Role::Switch, english(Text::ThirdColumn));
    assert!(choice.accesskit_node().is_disabled());
}

#[test]
fn two_columns_can_be_switched_off_in_settings() {
    let mut harness = harness_for(playing_state());
    open_appearance_menu(&mut harness);
    harness
        .get_by_role_and_label(Role::Switch, english(Text::AutoColumns))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!stored_appearance(&harness).auto_columns);
}

/// Settings is a dialog of its own, not a drop-down that closes on every click.
#[test]
fn settings_open_a_dialog_that_stays_open_after_a_choice() {
    let mut harness = harness_for(playing_state());
    harness.get_by_label(english(Text::Settings)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::SettingsGeneral))
            .is_some()
    );
    harness.get_by_label(english(Text::Appearance)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::ThemeDark)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(stored_appearance(&harness).theme, ThemeChoice::Dark);
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::SettingsGeneral))
            .is_none()
    );
}

fn with_active_speakers() -> DeviceModel {
    let mut model = with_speaker_map(0);
    if let Some(map) = model.state.speaker_map.as_mut() {
        map.active_speakers = vec![cell("FL", 0, 1, 1, true)];
    }
    model
}

/// A fresh start shows Home with the main zone and the speaker view.
#[test]
fn a_fresh_start_opens_home_with_main_zone_and_speakers() {
    let harness = fresh_harness(vec![with_active_speakers()]);
    assert!(tab_is_chosen(&harness, Text::TabHome));
    assert!(harness.query_by_label(english(Text::MainZone)).is_some());
    assert!(
        harness
            .query_by_label(english(Text::ActiveSpeakers))
            .is_some()
    );
}

#[test]
fn default_brings_the_default_home_back() {
    let mut harness = fresh_harness(vec![with_active_speakers()]);
    pick_from_context_menu(&mut harness, english(Text::MainZone), Text::RemoveFromHome);
    assert!(harness.query_by_label(english(Text::MainZone)).is_none());
    start_customising(&mut harness);
    harness
        .get_by_label(english(Text::CustomiseDefault))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(english(Text::CustomiseResetConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    open_tab(&mut harness, Text::TabHome);
    assert!(harness.query_by_label(english(Text::MainZone)).is_some());
}

/// Every choice row of the settings dialog sits side by side.
#[test]
fn the_settings_choices_sit_side_by_side() {
    let mut harness = harness_for(playing_state());
    open_appearance_menu(&mut harness);
    let rect = |text: Text| harness.get_by_label(english(text)).rect();
    for (first, second) in [
        (Text::ThemeSystem, Text::ThemeLight),
        (Text::ThemeLight, Text::ThemeDark),
    ] {
        assert!((rect(first).center().y - rect(second).center().y).abs() < 1.0);
        assert!(rect(first).right() < rect(second).left());
    }
}

/// A playing receiver that reports a channel level, so the Sound card has its channel levels.
fn levels_state() -> ReceiverState {
    let mut state = playing_state();
    state.audio.channel_volumes.insert(
        Channel::Known(KnownChannel::FrontLeft),
        ChannelLevel::from_decibels(0.0).unwrap(),
    );
    state
}

fn stored_columns(harness: &Harness<'_, Fixture>, tab: &str) -> Vec<Vec<String>> {
    load_state(&state_folder(harness))
        .customisations
        .get(TEST_MODEL)
        .and_then(|customisation| customisation.columns.get(tab).cloned())
        .unwrap_or_default()
}

fn home_with_two_cards() -> Harness<'static, Fixture> {
    let mut harness = harness_for_on(Text::TabSound, levels_state());
    collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
    collect(&mut harness, &CustomKey::Section(SectionId::Sound));
    open_tab(&mut harness, Text::TabHome);
    harness
}

fn channel_levels_on_the_right(harness: &mut Harness<'_, Fixture>) {
    harness
        .state_mut()
        .dashboard
        .customisations
        .entry(TEST_MODEL.to_owned())
        .or_default()
        .columns
        .insert(
            "tab.sound".to_owned(),
            vec![
                vec!["section.sound".to_owned()],
                vec!["section.channel_levels".to_owned()],
            ],
        );
    harness.run_steps(SETTLE_FRAMES);
}

/// Two columns on every tab; an empty right one shows only while customising.
#[test]
fn outside_customise_an_empty_right_column_is_not_drawn() {
    let harness = harness_for_on(Text::TabSound, levels_state());
    assert!(harness.query_by_label(english(Text::DropHere)).is_none());
    assert!(
        top_of(&harness, english(Text::ChannelLevels)) > top_of(&harness, english(Text::SoundMode))
    );
}

#[test]
fn customise_shows_a_drop_area_in_the_empty_column() {
    let mut harness = harness_for_on(Text::TabSound, levels_state());
    without_spread(&mut harness);
    start_customising(&mut harness);
    let drop = rect_of(&harness, english(Text::DropHere));
    assert!(drop.left() > rect_of(&harness, english(Text::SoundMode)).right());
}

#[test]
fn dragging_a_card_into_the_drop_area_shows_two_columns() {
    let mut harness = home_with_two_cards();
    without_spread(&mut harness);
    start_customising(&mut harness);
    let from = centre_of_handle(&harness, english(Text::Sound));
    let to = rect_of(&harness, english(Text::DropHere)).center();
    drag(&mut harness, from, to);
    assert_eq!(
        stored_columns(&harness, "tab.home")[1],
        ["section.sound".to_owned()]
    );
    let sound = centre_of_handle(&harness, english(Text::Sound));
    let main_zone = centre_of_handle(&harness, english(Text::MainZone));
    assert!(sound.x > main_zone.x + 100.0);
}

#[test]
fn to_the_other_column_moves_a_card() {
    let mut harness = home_with_two_cards();
    without_spread(&mut harness);
    pick_from_context_menu(&mut harness, english(Text::MainZone), Text::ToOtherColumn);
    assert_eq!(
        stored_columns(&harness, "tab.home"),
        [
            vec!["section.sound".to_owned()],
            vec!["section.main_zone".to_owned()]
        ]
    );
}

#[test]
fn to_the_other_column_moves_a_sub_section_out() {
    let mut harness = harness_for_on(Text::TabSound, levels_state());
    without_spread(&mut harness);
    pick_from_context_menu(
        &mut harness,
        english(Text::ChannelLevels),
        Text::ToOtherColumn,
    );
    assert_eq!(
        stored_columns(&harness, "tab.sound")[1],
        ["section.channel_levels".to_owned()]
    );
    assert!(
        rect_of(&harness, english(Text::ChannelLevels)).left()
            > rect_of(&harness, english(Text::SoundMode)).right()
    );
}

#[test]
fn back_into_the_card_brings_it_back() {
    let mut harness = harness_for_on(Text::TabSound, levels_state());
    right_click(&mut harness, english(Text::ChannelLevels));
    assert!(
        harness
            .query_by_label(english(Text::BackIntoCard))
            .is_none()
    );
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    channel_levels_on_the_right(&mut harness);
    pick_from_context_menu(
        &mut harness,
        english(Text::ChannelLevels),
        Text::BackIntoCard,
    );
    assert!(
        stored_columns(&harness, "tab.sound")
            .iter()
            .flatten()
            .all(|key| key != "section.channel_levels")
    );
}

#[test]
fn narrow_window_stacks_the_columns() {
    let mut harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, levels_state())],
        NARROW,
    );
    channel_levels_on_the_right(&mut harness);
    let sound_mode = rect_of(&harness, english(Text::SoundMode));
    let levels = rect_of(&harness, english(Text::ChannelLevels));
    assert!(levels.top() > sound_mode.top());
    assert!(levels.left() < sound_mode.right());
}

#[test]
fn narrow_customise_puts_the_drop_area_below() {
    let mut harness = harness_on(
        Text::TabSound,
        vec![device(LIVING_ROOM, 2, true, levels_state())],
        NARROW,
    );
    start_customising(&mut harness);
    let drop = rect_of(&harness, english(Text::DropHere));
    assert!(drop.top() > top_of(&harness, english(Text::ChannelLevels)));
    assert!(drop.left() < rect_of(&harness, english(Text::SoundMode)).right());
}

#[test]
fn default_resets_the_columns() {
    let mut harness = harness_for_on(Text::TabSound, levels_state());
    pick_from_context_menu(
        &mut harness,
        english(Text::ChannelLevels),
        Text::ToOtherColumn,
    );
    start_customising(&mut harness);
    harness
        .get_by_label(english(Text::CustomiseDefault))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(english(Text::CustomiseResetConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(stored_columns(&harness, "tab.sound").is_empty());
}

/// A detached Audyssey part gets the heading it lacks inside the Sound card.
#[test]
fn a_detached_audyssey_part_has_a_title() {
    let mut state = levels_state();
    state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Off));
    let mut harness = harness_for_on(Text::TabSound, state);
    without_spread(&mut harness);
    let before = harness.query_all_by_label(english(Text::Audyssey)).count();
    harness
        .state_mut()
        .dashboard
        .customisations
        .entry(TEST_MODEL.to_owned())
        .or_default()
        .columns
        .insert(
            "tab.sound".to_owned(),
            vec![
                vec!["section.sound".to_owned()],
                vec!["section.audyssey".to_owned()],
            ],
        );
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.query_all_by_label(english(Text::Audyssey)).count(),
        before + 1
    );
}

/// The left column emptied by other means (here: the left card taken off Home) gets the drop
/// area, not the right one that holds the remaining card.
#[test]
fn an_empty_left_column_gets_the_drop_area() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    without_spread(&mut harness);
    collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
    collect(&mut harness, &CustomKey::Section(SectionId::Device));
    open_tab(&mut harness, Text::TabHome);
    // The card's title, not the tab of the same name.
    harness
        .get_all_by_label(english(Text::Device))
        .last()
        .expect("Device card")
        .click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::ToOtherColumn)).click();
    harness.run_steps(SETTLE_FRAMES);
    pick_from_context_menu(&mut harness, english(Text::MainZone), Text::RemoveFromHome);
    start_customising(&mut harness);
    let drop = rect_of(&harness, english(Text::DropHere));
    let device = centre_of_handle(&harness, english(Text::Device));
    assert!(drop.right() < device.x, "{drop:?} {device:?}");
}

/// Enter on the focused wheel has no point to pick: it must not pin the default blue.
#[test]
fn a_keyboard_press_on_the_wheel_chooses_nothing() {
    let mut harness = harness_for(playing_state());
    open_accent_picker(&mut harness);
    harness.get_by_label(english(Text::AccentWheel)).focus();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(stored_appearance(&harness).accent, None);
}

#[test]
fn the_wheel_tells_its_colour() {
    let mut harness = harness_with_state("[appearance]\naccent = \"#a3a0d8\"\n");
    open_accent_picker(&mut harness);
    let value = harness
        .get_by_label(english(Text::AccentWheel))
        .accesskit_node()
        .value();
    assert_eq!(value.as_deref(), Some("#a3a0d8"));
}

/// A detached part of a card that is on Home is on Home too: its menu takes it off, it does not
/// offer to add it again.
#[test]
fn a_detached_part_of_a_card_on_home_offers_removal() {
    let mut harness = harness_for_on(Text::TabSound, levels_state());
    collect(&mut harness, &CustomKey::Section(SectionId::Sound));
    channel_levels_on_the_right(&mut harness);
    right_click(&mut harness, english(Text::ChannelLevels));
    assert!(
        harness
            .query_by_label(english(Text::RemoveFromHome))
            .is_some()
    );
    assert!(harness.query_by_label(english(Text::AddToHome)).is_none());
}

fn add_to_tab(harness: &mut Harness<'_, Fixture>, tab: DashboardTab, key: &CustomKey) {
    harness
        .state_mut()
        .dashboard
        .customisations
        .entry(TEST_MODEL.to_owned())
        .or_default()
        .add_to_tab(tab, key);
    harness.run_steps(SETTLE_FRAMES);
}

fn listen_with_lfe_copy() -> Harness<'static, Fixture> {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    add_to_tab(
        &mut harness,
        DashboardTab::Listen,
        &CustomKey::Item(ItemId::Lfe),
    );
    harness
}

/// A copy on another tab has no checkbox, or hiding it would hide its origin.
#[test]
fn a_copy_has_no_checkbox() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    add_to_tab(
        &mut harness,
        DashboardTab::Listen,
        &CustomKey::Section(SectionId::Sound),
    );
    start_customising(&mut harness);
    let label = show_label(english(Text::Lfe));
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &label)
            .is_none()
    );
    open_tab(&mut harness, Text::TabSound);
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &label)
            .is_some()
    );
}

#[test]
fn a_copy_offers_remove_from_tab() {
    let mut harness = listen_with_lfe_copy();
    right_click(&mut harness, english(Text::Lfe));
    assert!(harness.query_by_label(english(Text::Hide)).is_none());
    harness.get_by_label(english(Text::RemoveFromTab)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::Lfe)).is_none());
    let state = load_state(&state_folder(&harness));
    assert!(
        state
            .customisations
            .get(TEST_MODEL)
            .is_none_or(|customisation| customisation.added.is_empty())
    );
}

#[test]
fn a_copy_of_a_hidden_row_is_not_faint() {
    let mut harness = listen_with_lfe_copy();
    hide(&mut harness, &CustomKey::Item(ItemId::Lfe));
    start_customising(&mut harness);
    right_click(&mut harness, english(Text::Lfe));
    assert!(harness.query_by_label(english(Text::ShowAgain)).is_none());
    assert!(
        harness
            .query_by_label(english(Text::RemoveFromTab))
            .is_some()
    );
}

/// The accessible name of a panel entry: the panel's name, then the part's.
fn entry_label(group: &str, name: &str) -> String {
    format!("{}: {group} › {name}", english(Text::AddParts))
}

/// A panel group "tab › card".
fn group(tab: Text, card: Text) -> String {
    format!("{} › {}", english(tab), english(card))
}

fn sound_group() -> String {
    group(Text::TabSound, Text::Sound)
}

fn stored_added(harness: &Harness<'_, Fixture>, tab: &str) -> Vec<String> {
    load_state(&state_folder(harness))
        .customisations
        .get(TEST_MODEL)
        .and_then(|customisation| customisation.added.get(tab).cloned())
        .map(|keys| keys.into_iter().collect())
        .unwrap_or_default()
}

/// Selects what is in the search field and types `text` over it.
fn search_parts(harness: &mut Harness<'_, Fixture>, text: &str) {
    harness.get_by_label(english(Text::Search)).click();
    harness.run_steps(2);
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
    harness.get_by_label(english(Text::Search)).type_text(text);
    harness.run_steps(SETTLE_FRAMES);
}

/// Searches for `name` so its entry is in view, then clicks it.
fn click_entry(harness: &mut Harness<'_, Fixture>, group: &str, name: &str) {
    search_parts(harness, &name.to_lowercase());
    let label = entry_label(group, name);
    harness.get_by_role_and_label(Role::Button, &label).click();
    harness.run_steps(SETTLE_FRAMES);
}

/// The name of a card or sub-section in the list.
fn whole(card: Text) -> String {
    format!("{} ({})", english(card), english(Text::WholeCard))
}

/// The state a list entry tells a screen reader besides its name.
fn entry_state(harness: &Harness<'_, Fixture>, label: &str) -> Option<String> {
    harness
        .get_by_role_and_label(Role::Button, label)
        .accesskit_node()
        .data()
        .description()
        .map(str::to_owned)
}

/// In Customise mode a side panel lists the parts of the other tabs; a click adds a copy.
#[test]
fn customise_shows_the_add_parts_panel() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    assert!(harness.query_by_label(english(Text::AddParts)).is_none());
    start_customising(&mut harness);
    assert!(harness.query_by_label(english(Text::AddParts)).is_some());
}

#[test]
fn clicking_an_entry_adds_it_to_the_shown_tab() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    start_customising(&mut harness);
    click_entry(&mut harness, &sound_group(), english(Text::Lfe));
    assert_eq!(
        stored_added(&harness, "tab.listen"),
        ["item.lfe".to_owned()]
    );
}

/// A part added already stays in the list with a tick and cannot be added again.
#[test]
fn an_added_entry_is_ticked_and_not_clickable() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    start_customising(&mut harness);
    let label = entry_label(&sound_group(), english(Text::Lfe));
    search_parts(&mut harness, "lfe");
    assert_eq!(entry_state(&harness, &label), None);
    click_entry(&mut harness, &sound_group(), english(Text::Lfe));
    let added = stored_added(&harness, "tab.listen");
    assert_eq!(added, ["item.lfe".to_owned()]);
    assert_eq!(
        entry_state(&harness, &label).as_deref(),
        Some(english(Text::Present))
    );
    let entry = harness.get_by_role_and_label(Role::Button, &label);
    assert!(entry.accesskit_node().is_disabled());
    entry.click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(stored_added(&harness, "tab.listen"), added);
}

/// What the shown tab has by itself was listed as "present" and only made the list longer.
#[test]
fn own_parts_of_the_shown_tab_are_not_listed() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    // Bass Sync does not apply right now; it is the tab's own all the same.
    for name in [Text::Lfe, Text::BassSync] {
        search_parts(&mut harness, english(name));
        let label = entry_label(&sound_group(), english(name));
        assert!(harness.query_by_label(&label).is_none(), "{label}");
    }
    open_tab(&mut harness, Text::TabListen);
    let label = entry_label(&sound_group(), english(Text::BassSync));
    assert!(harness.query_by_label(&label).is_some());
}

#[test]
fn an_unavailable_entry_is_marked() {
    // Bass Sync is not reported in this state, so it does not apply right now.
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    start_customising(&mut harness);
    search_parts(&mut harness, "bass sync");
    let label = entry_label(&sound_group(), english(Text::BassSync));
    assert_eq!(
        entry_state(&harness, &label).as_deref(),
        Some(english(Text::NotAvailableNow))
    );
    click_entry(&mut harness, &sound_group(), english(Text::BassSync));
    assert_eq!(
        stored_added(&harness, "tab.listen"),
        ["item.sound_detail.bass_sync".to_owned()]
    );
}

#[test]
fn search_filters_the_list() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    start_customising(&mut harness);
    let lfe = entry_label(&sound_group(), english(Text::Lfe));
    let bass = entry_label(&sound_group(), english(Text::Bass));
    search_parts(&mut harness, "LFE");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &lfe)
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &bass)
            .is_none()
    );
    search_parts(&mut harness, "zzz");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &lfe)
            .is_none()
    );
    assert!(
        harness
            .query_by_label(english(Text::AddPartsNoMatch))
            .is_some()
    );
}

#[test]
fn on_home_a_click_collects() {
    let mut harness = home_with_two_cards();
    start_customising(&mut harness);
    click_entry(
        &mut harness,
        &group(Text::TabDevice, Text::Device),
        english(Text::Dimmer),
    );
    let state = load_state(&state_folder(&harness));
    let collected = state.customisations[TEST_MODEL]
        .collected
        .clone()
        .unwrap_or_default();
    assert!(collected.contains("item.dimmer"));
}

/// The heading of an area in the panel.
fn area_heading(tab: Text) -> String {
    format!("{}: {}", english(Text::AddParts), english(tab))
}

fn is_listed(harness: &Harness<'_, Fixture>, label: &str) -> bool {
    harness
        .query_by_role_and_label(Role::Button, label)
        .is_some()
}

/// The first area of the panel is open, the others are folded; a search shows what matches in
/// all of them and leaves the folding as it was.
#[test]
fn the_panel_folds_its_areas_and_a_search_opens_them() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    start_customising(&mut harness);
    let sound = entry_label(&sound_group(), english(Text::Bass));
    let zone2 = entry_label(&group(Text::TabZone2, Text::Zone2), english(Text::Bass));
    assert!(is_listed(&harness, &sound));
    assert!(!is_listed(&harness, &zone2));
    search_parts(&mut harness, "bass");
    assert!(is_listed(&harness, &sound) && is_listed(&harness, &zone2));
    let device = area_heading(Text::TabDevice);
    assert!(harness.query_by_label(&device).is_none());
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    harness.run_steps(SETTLE_FRAMES);
    assert!(is_listed(&harness, &sound) && !is_listed(&harness, &zone2));
    harness.get_by_label(&area_heading(Text::TabSound)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!is_listed(&harness, &sound));
}

/// Where the list stands beside the cards: the window the app opens with, and the smaller one of
/// the pictures in the README.
const PANEL_WINDOWS: [Vec2; 2] = [Vec2::new(1116.0, 706.0), Vec2::new(1200.0, 780.0)];

/// The first window the header layout shows three columns in, the window's margins included.
const NARROWEST_THREE_COLUMNS: Vec2 = Vec2::new(1096.0, 780.0);

/// A receiver with a value for nearly every row, for checks over all of them.
fn with_every_row(has_dirac: bool) -> DeviceModel {
    let mut state = levels_state();
    let audio = &mut state.audio;
    audio.audyssey_calibrated = Some(true);
    audio.dynamic_eq = Some(true);
    audio.dynamic_volume = Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Medium));
    audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Audyssey));
    audio.reference_level = Some(10);
    audio.tone_control = Some(true);
    audio.subwoofer_mode = Some(true);
    audio.lfe = Some(-10);
    audio.subwoofer_levels = BTreeMap::from([
        (1, ChannelLevel::from_decibels(-10.5).expect("valid level")),
        (2, ChannelLevel::from_decibels(0.0).expect("valid level")),
    ]);
    audio.sound_details = [
        SoundDetail::DialogueEnhancer(Intensity::Medium),
        SoundDetail::AudioDelay(200),
        SoundDetail::BassSync(16),
        SoundDetail::GraphicEq(true),
        SoundDetail::HeadphoneEq(true),
        SoundDetail::Restorer(Intensity::Medium),
        SoundDetail::DynamicCompression(DynamicCompression::Medium),
        SoundDetail::LoudnessManagement(true),
        SoundDetail::CinemaEq(true),
        SoundDetail::AudysseyLfc(true),
        SoundDetail::ContainmentAmount(7),
        SoundDetail::CenterSpread(true),
        SoundDetail::SpeakerVirtualizer(true),
        SoundDetail::NeuralX(true),
        SoundDetail::DialogControl(6),
        SoundDetail::ImaxHighPass(250),
        SoundDetail::ImaxLowPass(250),
        SoundDetail::EffectLevel(15),
        SoundDetail::DelayTime(300),
        SoundDetail::AuroMaticStrength(16),
    ]
    .into_iter()
    .map(|detail| (detail.kind(), detail))
    .collect();
    let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::One);
    state.device.details.insert(preset.kind(), preset);
    state.device.details.insert(
        DeviceDetailKind::HdmiAudioOutput,
        DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
    );
    device(LIVING_ROOM, 2, has_dirac, state)
}

/// What touches: a label with a control or with another label.
fn touching_labels(harness: &Harness<'_, Fixture>) -> Vec<String> {
    const CONTROLS: [Role; 6] = [
        Role::Button,
        Role::Switch,
        Role::ComboBox,
        Role::CheckBox,
        Role::Slider,
        Role::TextInput,
    ];
    struct Widget {
        place: Rect,
        name: String,
        role: Role,
    }
    let widgets = |role: Role| {
        harness.query_all_by_role(role).map(move |node| {
            let data = node.accesskit_node();
            Widget {
                place: node.rect(),
                name: data.label().or(data.value()).unwrap_or_default(),
                role,
            }
        })
    };
    let mut others: Vec<Widget> = CONTROLS.into_iter().flat_map(widgets).collect();
    let mut found = Vec::new();
    for label in widgets(Role::Label).filter(|label| label.place.is_positive()) {
        let near = label
            .place
            .shrink2(Vec2::new(0.0, 1.0))
            .expand2(Vec2::new(1.0, 0.0));
        for other in others.iter().filter(|other| other.place.intersects(near)) {
            // A read-only value is a checkbox as a whole: its name and value stand inside it.
            let inside = other.role == Role::CheckBox && other.place.contains_rect(label.place);
            if !inside {
                found.push(format!("{:?} and {:?}", label.name, other.name));
            }
        }
        others.push(label);
    }
    found
}

/// Beside the panel the cards are narrower: German names ran into their drop-downs.
#[test]
fn customising_keeps_every_name_clear_of_its_control() {
    let tabs = [
        Text::TabListen,
        Text::TabSound,
        Text::TabSignal,
        Text::TabZone2,
        Text::TabDevice,
    ];
    for language in Language::ALL {
        for has_dirac in [true, false] {
            for size in PANEL_WINDOWS.into_iter().chain([SMALLEST_WINDOW]) {
                let mut harness = customising_in(with_every_row(has_dirac), language, size);
                // In one column the sub-sections stay in their card, which leaves them less room.
                let appearance = &mut harness.state_mut().dashboard.view.appearance;
                appearance.auto_columns = has_dirac;
                for tab in tabs {
                    harness
                        .get_by_role_and_label(Role::Tab, tr(language, tab))
                        .click();
                    harness.run_steps(SETTLE_FRAMES);
                    let touching = touching_labels(&harness);
                    assert!(
                        touching.is_empty(),
                        "{language:?} {size} {tab:?}: {touching:#?}"
                    );
                }
            }
        }
    }
}

/// The receiver whose curves can be set: that row holds a value and a button.
fn with_every_row_and_curves() -> DeviceModel {
    equalizer_model(with_every_row(true).state)
}

/// The row with the longest name, value and button has the least room where cards are narrowest.
#[test]
fn the_equalizer_row_stays_clear_of_its_name_in_narrow_cards() {
    for language in Language::ALL {
        let devices = vec![with_every_row_and_curves()];
        let mut three_columns = header_harness_in(devices, NARROWEST_THREE_COLUMNS, language, "");
        let mut beside_the_panel =
            customising_in(with_every_row_and_curves(), language, PANEL_WINDOWS[0]);
        for harness in [&mut three_columns, &mut beside_the_panel] {
            harness
                .get_by_role_and_label(Role::Tab, tr(language, Text::TabSound))
                .click();
            harness.run_steps(SETTLE_FRAMES);
            let adjust = tr(language, Text::EqualizerAdjust);
            assert!(harness.query_by_label(adjust).is_some());
            let touching = touching_labels(harness);
            assert!(touching.is_empty(), "{language:?}: {touching:#?}");
        }
    }
}

/// In the header layout three columns begin where cards are narrower than anywhere else.
#[test]
fn three_columns_below_the_player_header_keep_names_clear() {
    for language in Language::ALL {
        let devices = vec![with_every_row(true)];
        let mut harness = header_harness_in(devices, NARROWEST_THREE_COLUMNS, language, "");
        for tab in [
            Text::TabListen,
            Text::TabSound,
            Text::TabSignal,
            Text::TabZone2,
            Text::TabDevice,
        ] {
            harness
                .get_by_role_and_label(Role::Tab, tr(language, tab))
                .click();
            harness.run_steps(SETTLE_FRAMES);
            let touching = touching_labels(&harness);
            assert!(touching.is_empty(), "{language:?} {tab:?}: {touching:#?}");
        }
    }
}

/// A tab long enough to scroll stood half a scroll bar further left than the tab row.
#[test]
fn a_tab_that_scrolls_stays_below_the_tab_row() {
    let inset = |height: f32, layout: &str| {
        let looks = format!("{RECEIVER_TABS_STATE}\n[appearance]\nlayout = \"{layout}\"\n");
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(folder.path().join("denon-desktop.state.toml"), looks).expect("write");
        let size = Vec2::new(1084.0, height);
        let devices = vec![with_every_row(true)];
        let mut harness = harness_in(devices, Language::English, size, folder.path());
        open_tab(&mut harness, Text::TabSound);
        let first_tab = harness.get_by_role_and_label(Role::Tab, english(Text::TabListen));
        card_title(&harness, Text::Sound).left() - first_tab.rect().left()
    };
    for layout in ["classic", "player_header"] {
        let (scrolling, whole) = (inset(500.0, layout), inset(1_800.0, layout));
        assert!(
            (scrolling - whole).abs() < 0.5,
            "{layout}: {scrolling} {whole}"
        );
    }
}

fn customising_in(
    device: DeviceModel,
    language: Language,
    size: Vec2,
) -> Harness<'static, Fixture> {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        RECEIVER_TABS_STATE,
    )
    .expect("write");
    let mut harness = harness_in(vec![device], language, size, folder.path());
    harness.state_mut()._state_folder = Some(folder);
    harness.get_by_label(tr(language, Text::Customise)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness
}

/// Each drop-down took the room its own label left, so their left edges stood ragged.
#[test]
fn drop_downs_in_narrow_cards_line_up() {
    for size in PANEL_WINDOWS {
        let harness = customising_in(living_room(), Language::German, size);
        let lefts: Vec<f32> = harness
            .query_all_by_role(Role::ComboBox)
            .map(|node| node.rect().left())
            .collect();
        assert!(lefts.len() > 2, "{lefts:?}");
        assert!(
            lefts.iter().all(|left| (left - lefts[0]).abs() < SAME_LINE),
            "{size} {lefts:?}"
        );
    }
}

/// Names given to the quick select slots shrink with the card instead of covering their label.
#[test]
fn long_quick_select_names_stay_right_of_their_label() {
    for size in PANEL_WINDOWS {
        let mut device = living_room();
        for slot in 1..=4 {
            let name = QuickSelectName {
                name: "Living room films".to_owned(),
                source: None,
            };
            device.state.device.names.quick_selects.insert(slot, name);
        }
        let harness = customising_in(device, Language::German, size);
        assert!(touching_labels(&harness).is_empty(), "{size}");
    }
}

/// Entering Customise must not change the arrangement being customised.
#[test]
fn the_panel_stands_beside_the_same_two_columns() {
    for size in PANEL_WINDOWS {
        let mut harness = harness_on(Text::TabListen, vec![living_room()], size);
        assert!(titles_side_by_side(
            &harness,
            Text::MainZone,
            Text::NowPlaying
        ));
        start_customising(&mut harness);
        assert!(titles_side_by_side(
            &harness,
            Text::MainZone,
            Text::NowPlaying
        ));
        let panel = rect_of(&harness, english(Text::AddParts));
        assert!(panel.left() > rect_of(&harness, english(Text::NowPlaying)).right());
        assert!(add_button(&harness).is_none(), "{size}");
    }
}

/// Between the width for two columns and the width for the panel beside them.
#[test]
fn without_room_for_the_panel_the_columns_keep_the_whole_width() {
    let mut harness = harness_on(
        Text::TabListen,
        vec![living_room()],
        Vec2::new(1000.0, 700.0),
    );
    start_customising(&mut harness);
    assert!(titles_side_by_side(
        &harness,
        Text::MainZone,
        Text::NowPlaying
    ));
    assert!(add_button(&harness).is_some());
}

/// The header's button for adding parts.
fn add_button<'a>(harness: &'a Harness<'_, Fixture>) -> Option<egui_kittest::Node<'a>> {
    harness.query_by_role_and_label(Role::Button, english(Text::AddParts))
}

fn open_chooser(harness: &mut Harness<'_, Fixture>) {
    add_button(harness).expect("the add button").click();
    harness.run_steps(SETTLE_FRAMES);
}

fn chooser_title(harness: &Harness<'_, Fixture>, tab: Text) -> Option<Rect> {
    let title = denon_desktop::text::add_to_title(Language::English, english(tab));
    harness.query_by_label(&title).map(|node| node.rect())
}

fn narrow_chooser() -> Harness<'static, Fixture> {
    let mut harness = harness_on(Text::TabListen, vec![living_room()], SMALLEST_WINDOW);
    start_customising(&mut harness);
    open_chooser(&mut harness);
    harness
}

/// A part the receiver does not offer now was stored, but its entry stayed as it was: nothing
/// showed that the click had worked.
#[test]
fn a_part_not_offered_now_gets_its_tick_when_added() {
    for tab in [Text::TabListen, Text::TabHome] {
        let mut harness = harness_on(Text::TabListen, vec![living_room()], SMALLEST_WINDOW);
        collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
        open_tab(&mut harness, tab);
        start_customising(&mut harness);
        open_chooser(&mut harness);
        search_parts(&mut harness, &english(Text::BassSync).to_lowercase());
        let entry = |harness: &Harness<'_, Fixture>| {
            let node = harness
                .get_all_by_role(Role::Button)
                .find(|node| {
                    let label = node.accesskit_node().label().unwrap_or_default();
                    label.ends_with(&format!("› {}", english(Text::BassSync)))
                })
                .expect("the entry");
            let data = node.accesskit_node();
            (node.rect(), data.is_disabled(), data.description())
        };
        let (place, disabled, _) = entry(&harness);
        assert!(!disabled);
        harness.hover_at(place.center());
        harness.run_steps(2);
        harness.drag_at(place.center());
        harness.drop_at(place.center());
        harness.run_steps(SETTLE_FRAMES);
        let (_, disabled, state) = entry(&harness);
        assert!(disabled, "{tab:?}");
        let state = state.expect("a state");
        for text in [Text::Present, Text::NotAvailableNow] {
            assert!(state.contains(english(text)), "{tab:?}: {state}");
        }
    }
}

/// Its only sub-section moved to the other column, so the copied card itself was not drawn and
/// was offered again; the click then changed nothing.
#[test]
fn a_copied_card_whose_sub_section_moved_out_is_not_offered_again() {
    let now_playing = CustomKey::Section(SectionId::NowPlaying);
    for tab in [Text::TabZone2, Text::TabHome] {
        let mut harness = harness_for(playing_song());
        add_to_tab(&mut harness, DashboardTab::Zone2, &now_playing);
        collect(&mut harness, &now_playing);
        collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
        open_tab(&mut harness, tab);
        start_customising(&mut harness);
        pick_from_context_menu(&mut harness, english(Text::Playback), Text::ToOtherColumn);
        harness.state_mut().devices[0].state.media = None;
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(english(Text::NowPlaying)).is_none());
        search_parts(&mut harness, "now playing");
        let group = group(Text::TabListen, Text::NowPlaying);
        for name in [
            whole(Text::NowPlaying),
            whole(Text::Playback),
            english(Text::LibraryPart).to_owned(),
            whole(Text::TrackDetails),
        ] {
            let label = entry_label(&group, &name);
            let entry = harness.get_by_role_and_label(Role::Button, &label);
            assert!(entry.accesskit_node().is_disabled(), "{tab:?}: {name}");
        }
        harness.get_by_label(english(Text::CustomiseDone)).click();
        harness.state_mut().devices[0].state.media = playing_song().media;
        harness.run_steps(SETTLE_FRAMES);
        let cards = harness.query_all_by_label(english(Text::NowPlaying));
        assert_eq!(cards.count(), 1, "{tab:?}");
    }
}

/// A search from before hid nearly every part when the list was opened again.
#[test]
fn the_list_of_parts_opens_without_the_last_search() {
    let mut harness = narrow_chooser();
    search_parts(&mut harness, "bass");
    let lfe = entry_label(&sound_group(), english(Text::Lfe));
    assert!(!is_listed(&harness, &lfe));
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    open_chooser(&mut harness);
    assert!(is_listed(&harness, &lfe), "opened again");

    let mut harness = harness_for_on(Text::TabListen, playing_state());
    start_customising(&mut harness);
    search_parts(&mut harness, "bass");
    harness.get_by_label(english(Text::CustomiseDone)).click();
    harness.run_steps(SETTLE_FRAMES);
    start_customising(&mut harness);
    assert!(is_listed(&harness, &lfe), "customised again");
}

/// In a narrow window the list stood below the tab, out of sight.
#[test]
fn a_narrow_window_adds_parts_from_a_chooser_that_stays_open() {
    let mut harness = harness_on(Text::TabListen, vec![living_room()], SMALLEST_WINDOW);
    start_customising(&mut harness);
    assert!(harness.query_by_label(english(Text::Search)).is_none());
    open_chooser(&mut harness);
    assert!(chooser_title(&harness, Text::TabListen).is_some());
    for (name, key) in [
        (Text::Lfe, "item.lfe"),
        (Text::SubwooferMode, "item.subwoofer_mode"),
    ] {
        click_entry(&mut harness, &sound_group(), english(name));
        let added = stored_added(&harness, "tab.listen");
        assert!(added.contains(&key.to_owned()), "{added:?}");
        assert!(chooser_title(&harness, Text::TabListen).is_some());
    }
}

#[test]
fn the_chooser_fits_the_smallest_window_and_lists_its_areas() {
    let mut harness = narrow_chooser();
    let window = Rect::from_min_size(Pos2::ZERO, SMALLEST_WINDOW);
    let title = chooser_title(&harness, Text::TabListen).expect("title");
    let close = rect_of(&harness, english(Text::Close));
    assert!(window.contains_rect(title) && window.contains_rect(close));
    let count_of = |harness: &Harness<'_, Fixture>, tab: Text| -> usize {
        let start = format!("{}, ", english(tab));
        harness
            .query_all_by_role(Role::Tab)
            .filter_map(|node| node.accesskit_node().label())
            .find_map(|label| label.strip_prefix(&start).map(str::to_owned))
            .and_then(|rest| rest.split(' ').next().and_then(|count| count.parse().ok()))
            .expect("an area")
    };
    let before = count_of(&harness, Text::TabSound);
    click_entry(&mut harness, &sound_group(), english(Text::Lfe));
    let found = count_of(&harness, Text::TabSound);
    assert_eq!(found, 0, "the only match is added");
    harness.get_by_label(english(Text::Search)).click();
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(count_of(&harness, Text::TabSound), before - 1);
    let zone2 = format!(
        "{}, {} ",
        english(Text::TabZone2),
        count_of(&harness, Text::TabZone2)
    );
    harness
        .get_all_by_role(Role::Tab)
        .find(|node| {
            let label = node.accesskit_node().label();
            label.is_some_and(|label| label.starts_with(&zone2))
        })
        .expect("the zone 2 area")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let bass = entry_label(&group(Text::TabZone2, Text::Zone2), english(Text::Bass));
    assert!(is_listed(&harness, &bass));
}

#[test]
fn the_chooser_takes_and_gives_back_the_keyboard() {
    let mut harness = narrow_chooser();
    assert!(harness.get_by_label(english(Text::Search)).is_focused());
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    assert!(chooser_title(&harness, Text::TabListen).is_none());
    assert!(add_button(&harness).expect("the add button").is_focused());
    assert!(
        harness
            .query_by_label(english(Text::CustomiseDone))
            .is_some()
    );
    open_chooser(&mut harness);
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(chooser_title(&harness, Text::TabListen).is_none());
    assert!(add_button(&harness).expect("the add button").is_focused());
}

/// The chooser is no dialog: receiver changes can still be taken back beside it.
#[test]
fn ctrl_z_still_takes_back_a_change_beside_the_chooser() {
    let mut harness = harness_on(Text::TabListen, vec![with_two_changes()], SMALLEST_WINDOW);
    start_customising(&mut harness);
    open_chooser(&mut harness);
    press_ctrl_z(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().undos.is_empty(), "the search has the keys");
    click_entry(&mut harness, &sound_group(), english(Text::Lfe));
    press_ctrl_z(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(harness.state().undos.len(), 1);
}

/// A menu or a question over the chooser closes on Escape first.
#[test]
fn escape_closes_what_is_over_the_chooser_first() {
    let cases = [
        (Text::DeviceMenu, Text::SearchFromMenu),
        (Text::CustomiseDefault, Text::CustomiseDefaultQuestion),
    ];
    for (opener, over) in cases {
        let mut harness = narrow_chooser();
        harness.get_by_label(english(opener)).click();
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(english(over)).is_some(), "{over:?}");
        harness.key_press(Key::Escape);
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(english(over)).is_none(), "{over:?}");
        assert!(
            chooser_title(&harness, Text::TabListen).is_some(),
            "{over:?}"
        );
        harness.key_press(Key::Escape);
        harness.run_steps(SETTLE_FRAMES);
        assert!(
            chooser_title(&harness, Text::TabListen).is_none(),
            "{over:?}"
        );
    }
}

#[test]
fn the_chooser_follows_the_tab_and_stays_on_clicks_outside() {
    let mut harness = harness_on(Text::TabListen, vec![living_room()], SMALLEST_WINDOW);
    collect(&mut harness, &CustomKey::Section(SectionId::MainZone));
    start_customising(&mut harness);
    open_chooser(&mut harness);
    harness
        .get_by_role_and_label(Role::Tab, english(Text::TabHome))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(chooser_title(&harness, Text::TabHome).is_some());
    click_entry(&mut harness, &sound_group(), english(Text::Lfe));
    assert!(collected_keys(&harness).iter().any(|key| key == "item.lfe"));
}

#[test]
fn done_another_receiver_and_a_lost_model_close_the_chooser() {
    let done: fn(&mut Harness<'_, Fixture>) = |harness| {
        harness.get_by_label(english(Text::CustomiseDone)).click();
    };
    let lost_model: fn(&mut Harness<'_, Fixture>) = |harness| {
        let model = harness.state_mut().devices[0].capabilities.take();
        harness.run_steps(SETTLE_FRAMES);
        harness.state_mut().devices[0].capabilities = model;
    };
    let other_receiver: fn(&mut Harness<'_, Fixture>) = |harness| {
        harness.state_mut().dashboard.select(1);
    };
    for (what, act) in [
        ("done", done),
        ("lost model", lost_model),
        ("other receiver", other_receiver),
    ] {
        let devices = vec![living_room(), device("B", 2, true, playing_state())];
        let mut harness = harness_on(Text::TabListen, devices, NARROW);
        start_customising(&mut harness);
        open_chooser(&mut harness);
        act(&mut harness);
        harness.run_steps(SETTLE_FRAMES);
        assert!(chooser_title(&harness, Text::TabListen).is_none(), "{what}");
    }
}

/// The word gives way to the plus alone before the buttons run into the receiver's name.
#[test]
fn the_add_button_fits_the_smallest_window() {
    for language in Language::ALL {
        for labels in ["text", "symbols_and_text"] {
            let mut harness = smallest_header(language, labels);
            harness.get_by_label(tr(language, Text::Customise)).click();
            harness.run_steps(SETTLE_FRAMES);
            let tab = harness.get_by_label(LIVING_ROOM).rect();
            for text in [
                Text::AddParts,
                Text::RemoteTitle,
                Text::DeviceMenu,
                Text::CustomiseDone,
            ] {
                let button = harness
                    .get_by_role_and_label(Role::Button, tr(language, text))
                    .rect();
                assert!(
                    button.left() >= tab.right(),
                    "{language:?} {labels} {text:?} {button} {tab}"
                );
            }
        }
    }
}

/// Zoomed in, the remote button left the window and others lay over the receiver's name; what
/// has no room there is in the device menu.
#[test]
fn the_customise_header_fits_the_smallest_window_zoomed_in() {
    for language in Language::ALL {
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(
            folder.path().join("denon-desktop.state.toml"),
            RECEIVER_TABS_STATE,
        )
        .expect("write");
        let size = SMALLEST_WINDOW_ZOOMED;
        let mut harness = harness_in(vec![living_room()], language, size, folder.path());
        harness.get_by_label(tr(language, Text::Customise)).click();
        harness.run_steps(SETTLE_FRAMES);
        let tab = harness.get_by_label(LIVING_ROOM).rect();
        let button = |harness: &Harness<'_, Fixture>, text: Text| {
            harness
                .get_by_role_and_label(Role::Button, tr(language, text))
                .rect()
        };
        for text in [Text::AddParts, Text::RemoteTitle, Text::DeviceMenu] {
            let place = button(&harness, text);
            assert!(
                place.left() >= tab.right(),
                "{language:?} {text:?} {place} {tab}"
            );
        }
        let menu = button(&harness, Text::DeviceMenu).center();
        harness.hover_at(menu);
        harness.drag_at(menu);
        harness.drop_at(menu);
        harness.run_steps(SETTLE_FRAMES);
        let reset = tr(language, Text::CustomiseDefault);
        harness.get_by_role_and_label(Role::Button, reset).click();
        harness.run_steps(SETTLE_FRAMES);
        let question = tr(language, Text::CustomiseDefaultQuestion);
        assert!(harness.query_by_label(question).is_some(), "{language:?}");
    }
}

/// The plus of the add button and the chosen one of joined choices carry the accent: their text
/// follows it, or a light accent would make it unreadable.
#[test]
fn the_add_button_follows_the_accent() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let state = format!("{RECEIVER_TABS_STATE}\n[appearance]\naccent = \"#ffd400\"\n");
    std::fs::write(folder.path().join("denon-desktop.state.toml"), state).expect("write");
    let mut harness = harness_in(
        vec![living_room()],
        Language::English,
        SMALLEST_WINDOW,
        folder.path(),
    );
    start_customising(&mut harness);
    let text = harness.output().shapes.iter().find_map(|clipped| {
        let eframe::egui::Shape::Text(text) = &clipped.shape else {
            return None;
        };
        let shows_add = text.galley.text().starts_with('+') && text.galley.text().len() > 1;
        shows_add.then_some(text.fallback_color)
    });
    assert_eq!(text, Some(Color32::BLACK));
}

/// Words only: the list draws no symbol either.
#[test]
fn the_list_draws_no_symbols_with_words_only() {
    for (labels, drawn) in [("text", false), ("symbols_and_text", true)] {
        let mut harness = harness_with_labels(labels);
        start_customising(&mut harness);
        let filter = icons::for_text(Text::DiracFilter).expect("a symbol");
        assert_eq!(painted_texts(&harness).contains(filter), drawn, "{labels}");
    }
}

/// The window opens 1200 points wide: Customise must not stack the two columns there.
#[test]
fn customise_keeps_two_columns_at_the_default_size() {
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = harness_on(Text::TabListen, vec![living_room()], size);
    start_customising(&mut harness);
    let controls = rect_of(&harness, english(Text::MainZone));
    let playing = rect_of(&harness, english(Text::NowPlaying));
    assert!(
        playing.left() > controls.right(),
        "{controls:?} {playing:?}"
    );
}

/// Two cards named "Sound" on Listen (its own and a copy of the Sound card) are told apart as on
/// Home: Listen's names its tab.
#[test]
fn listen_names_its_sound_card_beside_a_copied_sound_card() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    assert!(
        harness
            .query_by_label(english(Text::ListenSoundOnHome))
            .is_none()
    );
    add_to_tab(
        &mut harness,
        DashboardTab::Listen,
        &CustomKey::Section(SectionId::Sound),
    );
    assert!(
        harness
            .query_by_label(english(Text::ListenSoundOnHome))
            .is_some()
    );
}

/// "Remove from tab" also takes off added parts the receiver does not offer right now.
#[test]
fn removing_a_copy_takes_parts_not_offered_now() {
    let mut state = playing_state();
    state.audio.tone_control = Some(false);
    let mut harness = harness_for_on(Text::TabListen, state);
    add_to_tab(
        &mut harness,
        DashboardTab::Listen,
        &CustomKey::Section(SectionId::Sound),
    );
    add_to_tab(
        &mut harness,
        DashboardTab::Listen,
        &CustomKey::Item(ItemId::Bass),
    );
    pick_from_context_menu(&mut harness, english(Text::Lfe), Text::RemoveFromTab);
    assert!(stored_added(&harness, "tab.listen").is_empty());
}

/// The search also matches the card a part belongs to.
#[test]
fn searching_a_card_lists_its_rows() {
    let mut harness = harness_for_on(Text::TabSound, playing_state());
    start_customising(&mut harness);
    search_parts(&mut harness, "now playing");
    let label = entry_label(
        &group(Text::TabListen, Text::NowPlaying),
        &whole(Text::TrackDetails),
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &label)
            .is_some()
    );
}

/// Bass of the Sound card and of zone 2 are told apart by their card.
#[test]
fn equal_part_names_are_told_apart_by_their_card() {
    let mut harness = harness_for_on(Text::TabListen, playing_state());
    start_customising(&mut harness);
    search_parts(&mut harness, "bass");
    let sound = entry_label(&sound_group(), english(Text::Bass));
    let zone2 = entry_label(&group(Text::TabZone2, Text::Zone2), english(Text::Bass));
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &sound)
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &zone2)
            .is_some()
    );
}

#[test]
fn default_clears_the_copies() {
    let mut harness = listen_with_lfe_copy();
    start_customising(&mut harness);
    harness
        .get_by_label(english(Text::CustomiseDefault))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(english(Text::CustomiseResetConfirm))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(stored_added(&harness, "tab.listen").is_empty());
    assert!(harness.query_by_label(english(Text::Lfe)).is_none());
}

/// The volume is what Listen is opened for most; its reading stands out from the row labels.
#[test]
fn volume_reading_is_larger_than_the_row_labels() {
    let harness = harness(vec![living_room()], WIDE);
    let label = harness
        .get_all_by_role_and_label(Role::Label, english(Text::Volume))
        .next()
        .expect("volume label")
        .rect();
    let reading = rect_of(&harness, "-30.0 dB");
    assert!(
        reading.height() > 1.5 * label.height(),
        "reading {reading:?}, label {label:?}"
    );
}

/// Play and pause is the button pressed most; shuffle and repeat are settings, not transport.
#[test]
fn play_pause_is_the_widest_player_button() {
    let harness = harness_for(player_state());
    let width = |label: &str| {
        harness
            .get_all_by_role_and_label(Role::Button, label)
            .next()
            .expect(label)
            .rect()
            .width()
    };
    let pause = width(english(Text::Pause));
    let stop = width(english(Text::Stop));
    let shuffle = width(&format!("{}: off", english(Text::Shuffle)));
    assert!(pause > stop, "pause {pause}, stop {stop}");
    assert!(shuffle < stop, "shuffle {shuffle}, stop {stop}");
}

/// A slot named only by its number was a narrow strip that read as plain text; sharing out a
/// drop-down's width, five slots still stay wider than tall.
#[test]
fn a_numbered_quick_select_slot_is_a_comfortable_target() {
    const COMFORTABLE_WIDTH: f32 = 28.0;
    let harness = harness(vec![living_room()], WIDE);
    let slot = harness
        .get_all_by_label("1")
        .find(|node| node.accesskit_node().role() == Role::Button)
        .expect("quick select 1")
        .rect();
    assert!(slot.width() >= COMFORTABLE_WIDTH, "slot {slot:?}");
}

/// The large reading made the row taller; its label and buttons stayed at the top.
#[test]
fn volume_label_and_buttons_are_centred_on_the_reading() {
    let harness = harness(vec![living_room()], WIDE);
    let reading = rect_of(&harness, "-30.0 dB").center().y;
    let label = harness
        .get_all_by_role_and_label(Role::Label, english(Text::Volume))
        .next()
        .expect("volume label")
        .rect()
        .center()
        .y;
    let plus = harness
        .get_all_by_role_and_label(Role::Button, "+")
        .next()
        .expect("plus")
        .rect()
        .center()
        .y;
    assert!(
        (label - reading).abs() < SAME_LINE,
        "label {label}, reading {reading}"
    );
    assert!(
        (plus - reading).abs() < SAME_LINE,
        "plus {plus}, reading {reading}"
    );
}

/// On a wide window the cards stood at the left edge with the rest of the window empty.
#[test]
fn a_wide_window_centres_the_cards() {
    for size in [WIDE, THREE_CARDS_WIDE] {
        assert_cards_centred(&harness(vec![living_room()], size), size);
    }
}

/// The main zone and now playing stand side by side in the middle of the window.
fn assert_cards_centred(harness: &Harness<'_, Fixture>, size: Vec2) {
    const BALANCED: f32 = 24.0;
    let left_card = rect_of(harness, english(Text::MainZone));
    let right_card = rect_of(harness, english(Text::NowPlaying));
    let left_margin = left_card.left();
    let right_card_right = right_card.left() + (right_card.left() - left_card.left());
    let right_margin = size.x - right_card_right;
    assert!(
        (left_margin - right_margin).abs() < BALANCED,
        "left {left_margin}, right {right_margin}"
    );
}

/// Three columns are the user's choice; without it a wide window looks as it always did.
#[test]
fn a_wide_window_keeps_two_columns_until_the_third_is_chosen() {
    let harness = harness_on(
        Text::TabSound,
        vec![sound_in_three_parts()],
        THREE_CARDS_WIDE,
    );
    assert!(titles_side_by_side(
        &harness,
        Text::Sound,
        Text::SoundDetails
    ));
    assert!(!sound_stands_in_three_columns(&harness));
}

/// The signal values ran together as one loose line of text.
#[test]
fn each_signal_value_stands_on_its_own() {
    let mut state = playing_state();
    state.signal.input_format = Some("PCM".to_owned());
    state.signal.sample_rate = Some("48 kHz".to_owned());
    state.signal.channel_layout = Some("3/2/.1".to_owned());
    state.signal.output_resolution = Some("1080p50".to_owned());
    let harness = harness_for(state);
    for value in ["PCM", "48 kHz", "3/2/.1", "1080p50"] {
        assert!(harness.query_by_label(value).is_some(), "{value}");
    }
}

/// The card names its parts only while they are being arranged; otherwise the headings
/// repeated what the card already says.
#[test]
fn now_playing_has_no_sub_headings_outside_customising() {
    let harness = harness_for(player_state());
    assert!(
        harness
            .query_by_label(english(Text::TrackDetails))
            .is_none()
    );
    assert!(harness.query_by_label(english(Text::Playback)).is_none());
}

/// With nothing playing the card showed only a heading and the library button.
#[test]
fn now_playing_says_when_nothing_plays() {
    const NOTHING_PLAYING: &str = "Nothing is playing.";
    let idle = harness(vec![living_room()], WIDE);
    assert!(idle.query_by_label(NOTHING_PLAYING).is_some());
    let playing = harness_for(player_state());
    assert!(playing.query_by_label(NOTHING_PLAYING).is_none());
}

/// The playing entry was marked only by a small triangle.
#[test]
fn the_playing_queue_entry_has_a_tinted_row() {
    fn filled_rects(shape: &eframe::egui::Shape, out: &mut Vec<(Rect, eframe::egui::Color32)>) {
        match shape {
            eframe::egui::Shape::Rect(rect) => out.push((rect.rect, rect.fill)),
            eframe::egui::Shape::Vec(shapes) => {
                shapes.iter().for_each(|inner| filled_rects(inner, out))
            }
            _ => {}
        }
    }
    const ROW_AT_MOST: f32 = 80.0;
    const ROW_AT_LEAST: f32 = 200.0;
    let harness = queue_harness(4, 4);
    let tokens = Tokens::get(&harness.ctx);
    let title = rect_of(&harness, "SONG_2").center();
    let mut rects = Vec::new();
    for clipped in &harness.output().shapes {
        filled_rects(&clipped.shape, &mut rects);
    }
    let tinted = rects.iter().any(|(rect, fill)| {
        fill.a() > 0
            && *fill != tokens.card
            && *fill != tokens.field
            && rect.contains(title)
            && rect.height() < ROW_AT_MOST
            && rect.width() > ROW_AT_LEAST
    });
    assert!(tinted, "no tinted row behind the playing entry");
}

/// Without a connection the app does not know whether anything plays; the card said it did not.
#[test]
fn an_unreachable_receiver_does_not_claim_nothing_plays() {
    let mut model = living_room();
    model.resync(Snapshot {
        connection: ConnectionState::Disconnected,
        state: playing_state(),
        capabilities: Some(capabilities(2, true)),
        speaker_map_expected: false,
        details_expected: false,
        hdmi_read: Default::default(),
        dirac_slot_awaited: false,
    });
    let harness = harness(vec![model], WIDE);
    assert!(harness.query_by_label("Nothing is playing.").is_none());
}

/// The entry menu button filled its resting background with the card colour, a box on the
/// playing entry's tinted row.
#[test]
fn a_resting_entry_menu_button_paints_no_background() {
    fn rects(shape: &eframe::egui::Shape, out: &mut Vec<Rect>) {
        match shape {
            eframe::egui::Shape::Rect(rect) if rect.fill.a() > 0 => out.push(rect.rect),
            eframe::egui::Shape::Vec(shapes) => shapes.iter().for_each(|inner| rects(inner, out)),
            _ => {}
        }
    }
    let harness = queue_harness(4, 4);
    let label = format!("{}: SONG_2", english(Text::QueueEntryActions));
    let button = harness.get_by_label(&label).rect();
    let mut painted = Vec::new();
    for clipped in &harness.output().shapes {
        rects(&clipped.shape, &mut painted);
    }
    assert!(
        !painted.contains(&button),
        "filled background at {button:?}"
    );
}

/// Every piece of text the last frame painted, for checks on symbols drawn inside text.
fn painted_texts(harness: &Harness<'_, Fixture>) -> String {
    fn walk(shape: &eframe::egui::Shape, out: &mut String) {
        match shape {
            eframe::egui::Shape::Text(text) => out.push_str(text.galley.text()),
            eframe::egui::Shape::Vec(shapes) => shapes.iter().for_each(|inner| walk(inner, out)),
            _ => {}
        }
    }
    let mut texts = String::new();
    for clipped in &harness.output().shapes {
        walk(&clipped.shape, &mut texts);
    }
    texts
}

/// The header's words took more room than the receiver tabs; its buttons are symbols now, and
/// a screen reader still hears their names.
#[test]
fn header_buttons_are_symbols_with_their_names() {
    const SYMBOL_BUTTON_AT_MOST: f32 = 34.0;
    let harness = harness(vec![living_room()], WIDE);
    for text in [Text::Settings, Text::Customise, Text::DeviceMenu] {
        let button = harness.get_by_label(english(text)).rect();
        assert!(
            button.width() <= SYMBOL_BUTTON_AT_MOST,
            "{text:?}: {button:?}"
        );
    }
}

#[test]
fn the_tabs_draw_their_symbols() {
    const LISTEN: char = '\u{EABD}';
    const SOUND: char = '\u{EC38}';
    let harness = harness(vec![living_room()], WIDE);
    let texts = painted_texts(&harness);
    assert!(texts.contains(LISTEN) && texts.contains(SOUND), "{texts:?}");
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, english(Text::TabListen))
            .is_some()
    );
}

#[test]
fn zone_rows_draw_their_symbols() {
    const POWER: char = icons::POWER;
    const SLEEP: char = icons::SLEEP;
    let harness = harness(vec![living_room()], WIDE);
    let texts = painted_texts(&harness);
    assert!(texts.contains(POWER) && texts.contains(SLEEP), "{texts:?}");
    assert!(!first_switch_disabled(&harness, english(Text::Power)));
}

/// The symbol follows the receiver's token, so a renamed source keeps it.
#[test]
fn the_source_shows_the_symbol_of_its_kind() {
    const DISC: char = '\u{EA90}';
    let harness = harness(vec![living_room()], WIDE);
    assert!(painted_texts(&harness).contains(DISC));
}

/// The Signal tab draws the same symbol, so the chip is told apart by the count.
#[test]
fn signal_chips_draw_the_kind_of_value() {
    let symbols = |state: ReceiverState| {
        let harness = harness_for(state);
        painted_texts(&harness)
            .chars()
            .filter(|c| Some(*c) == icons::signal(SignalValue::InputFormat))
            .count()
    };
    let mut without = playing_state();
    without.signal.input_format = None;
    assert_eq!(symbols(playing_state()), symbols(without) + 1);
}

/// With a symbol before each source the choices shrank to their text, and the chosen one was
/// marked only behind its name instead of across the list.
#[test]
fn source_choices_span_the_list() {
    let mut state = playing_state();
    state.sources = [("BD", "Blu-ray"), ("TV", "TV Audio")]
        .into_iter()
        .map(|(token, name)| {
            let info = SourceInfo {
                name: Some(name.to_owned()),
                used: Some(true),
                ..SourceInfo::default()
            };
            (token.to_owned(), info)
        })
        .collect();
    let mut harness = harness_for(state);
    harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|label| label == english(Text::Source))
        })
        .expect("source drop-down")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let width = |name: &str| {
        harness
            .get_all_by_label(name)
            .last()
            .expect(name)
            .rect()
            .width()
    };
    assert!(
        (width("Blu-ray") - width("TV Audio")).abs() < SAME_LINE,
        "Blu-ray {}, TV Audio {}",
        width("Blu-ray"),
        width("TV Audio")
    );
}

/// The receiver tabs' state with the given choice for how labels are shown.
fn harness_with_labels(labels: &str) -> Harness<'static, Fixture> {
    harness_with_state(&format!(
        "{RECEIVER_TABS_STATE}\n[appearance]\nlabels = \"{labels}\"\n"
    ))
}

fn settings_button_width(harness: &Harness<'_, Fixture>) -> f32 {
    harness
        .get_all_by_role_and_label(Role::Button, english(Text::Settings))
        .next()
        .expect("settings button")
        .rect()
        .width()
}

/// "Text only" brings back the words everywhere and draws no symbol.
#[test]
fn text_labels_draw_no_symbols() {
    const LISTEN: char = '\u{EABD}';
    const POWER: char = icons::POWER;
    const SETTINGS: char = icons::SETTINGS;
    let harness = harness_with_labels("text");
    let texts = painted_texts(&harness);
    for symbol in [LISTEN, POWER, SETTINGS] {
        assert!(!texts.contains(symbol), "U+{:04X}", u32::from(symbol));
    }
    assert!(settings_button_width(&harness) > 34.0);
}

#[test]
fn the_labels_are_chosen_in_the_settings() {
    let mut harness = harness_for(playing_state());
    assert!(settings_button_width(&harness) <= 34.0);
    open_settings_tab(&mut harness, Text::Appearance);
    harness.get_by_label("Text only").click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(settings_button_width(&harness) > 34.0);
}

/// The other cards' rows carry symbols too, not only the zone card's.
#[test]
fn sound_rows_draw_their_symbols() {
    const SOUND_MODE: char = '\u{EAFC}';
    let harness = harness_for(playing_state());
    assert!(painted_texts(&harness).contains(SOUND_MODE));
}

/// A card without any symbol (the channel levels, named by their channels) keeps no empty
/// symbol column; its labels start where its heading does.
#[test]
fn a_card_without_symbols_keeps_its_labels_flush() {
    let mut state = playing_state();
    state.audio.channel_volumes.insert(
        Channel::Known(KnownChannel::FrontLeft),
        ChannelLevel::from_decibels(0.0).unwrap(),
    );
    let harness = harness_for_on(Text::TabSound, state);
    let heading = rect_of(&harness, english(Text::ChannelLevels));
    let label = harness
        .get_all_by_role_and_label(Role::Label, "FL")
        .next()
        .expect("front left")
        .rect();
    assert!(
        (label.left() - heading.left()).abs() < SAME_LINE,
        "label {label:?}, heading {heading:?}"
    );
}

/// Bass, treble and the Audyssey values had no symbol and stood out among rows that had one.
#[test]
fn tone_and_audyssey_rows_draw_their_symbols() {
    const BASS: char = '\u{EC88}';
    const DYNAMIC_EQ: char = '\u{EA5C}';
    let mut state = playing_state();
    state.audio.tone_control = Some(true);
    let harness = harness_for_on(Text::TabSound, state);
    let texts = painted_texts(&harness);
    assert!(
        texts.contains(BASS) && texts.contains(DYNAMIC_EQ),
        "{texts:?}"
    );
}

/// The quick select slots ended under the drop-downs' right edge but started further in; they
/// share out the drop-downs' width.
#[test]
fn quick_select_slots_span_the_drop_down_width() {
    let harness = harness(vec![living_room()], WIDE);
    let source = harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|label| label == english(Text::Source))
        })
        .expect("source drop-down")
        .rect();
    let slot = |name: &str| {
        harness
            .get_all_by_label(name)
            .find(|node| node.accesskit_node().role() == Role::Button)
            .expect(name)
            .rect()
    };
    let first = slot("1");
    let last = slot("5");
    assert!(
        (first.left() - source.left()).abs() < SAME_LINE,
        "{first:?} {source:?}"
    );
    assert!(
        (last.right() - source.right()).abs() < SAME_LINE,
        "{last:?} {source:?}"
    );
}

fn harness_with_appearance(device: DeviceModel, appearance: &str) -> Harness<'static, Fixture> {
    harness_with_state_for(
        vec![device],
        &format!("{RECEIVER_TABS_STATE}\n[appearance]\n{appearance}\n"),
    )
}

/// The receiver itself can show 0–98 instead of dB; the app follows the choice.
#[test]
fn the_volume_shows_on_the_receivers_scale_when_chosen() {
    let harness = harness_with_appearance(living_room(), "volume_scale = \"absolute\"");
    assert!(harness.query_by_label("50.0").is_some());
    assert!(harness.query_by_label("-30.0 dB").is_none());
}

#[test]
fn the_volume_scale_is_chosen_in_the_settings() {
    let mut harness = harness_for(playing_state());
    harness
        .get_all_by_role_and_label(Role::Button, english(Text::Settings))
        .next()
        .expect("settings")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_label(english(Text::VolumeScaleAbsolute))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("50.0").is_some());
}

/// With zone 2 off its volume is left out; with the option it stays, greyed out and inert.
#[test]
fn unavailable_settings_show_greyed_out_when_chosen() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    let device = device(LIVING_ROOM, 2, true, state);
    let mut hidden = harness_with_appearance(device.clone(), "");
    open_tab(&mut hidden, Text::TabZone2);
    assert!(hidden.query_by_role(Role::Slider).is_none());
    let mut shown = harness_with_appearance(device, "show_unavailable = true");
    open_tab(&mut shown, Text::TabZone2);
    let slider = shown.get_by_role(Role::Slider);
    assert!(slider.accesskit_node().is_disabled());
}

#[test]
fn showing_unavailable_settings_is_chosen_in_the_settings() {
    let mut state = playing_state();
    state.audio.tone_control = Some(false);
    let mut harness = harness_for(state);
    assert!(harness.query_by_label(english(Text::Bass)).is_none());
    harness
        .get_all_by_role_and_label(Role::Button, english(Text::Settings))
        .next()
        .expect("settings")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness
        .get_by_role_and_label(Role::Switch, english(Text::ShowUnavailable))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    open_tab(&mut harness, Text::TabSound);
    assert!(harness.query_by_label(english(Text::Bass)).is_some());
}

/// With the option on, a sound detail the current mode does not offer is listed greyed out
/// instead of leaving the card empty.
#[test]
fn unavailable_sound_details_are_listed_when_chosen() {
    let mut harness = harness_with_appearance(living_room(), "show_unavailable = true");
    open_tab(&mut harness, Text::TabSound);
    assert!(
        harness
            .query_by_label(english(Text::DialogueEnhancer))
            .is_some()
    );
}

/// The Device and Signal cards had rows without a symbol; they have their own now.
#[test]
fn device_and_signal_rows_draw_their_symbols() {
    const PRESET: char = '\u{EF11}';
    const VIDEO: char = '\u{ED22}';
    let with_preset = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    let mut device_tab = harness_with_appearance(with_preset, "show_unavailable = true");
    open_tab(&mut device_tab, Text::TabDevice);
    assert!(painted_texts(&device_tab).contains(PRESET));
    let with_video = with_device_detail(DeviceDetail::VideoProcessing(VideoProcessing::Auto));
    let mut signal_tab = harness_with_appearance(with_video, "show_unavailable = true");
    open_tab(&mut signal_tab, Text::TabSignal);
    assert!(painted_texts(&signal_tab).contains(VIDEO));
}

fn expecting_speaker_map(expected: bool) -> DeviceModel {
    DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection: ConnectionState::Online,
            state: playing_state(),
            capabilities: Some(capabilities(2, true)),
            speaker_map_expected: expected,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    )
}

/// The grids' cards appeared only when the map arrived and pushed the tab around; while it is
/// still to come they stand at their place with a note.
#[test]
fn the_grid_cards_wait_in_place_while_the_map_is_read() {
    let reading = harness_on(Text::TabSignal, vec![expecting_speaker_map(true)], WIDE);
    assert!(
        reading
            .query_by_label(english(Text::ActiveSpeakers))
            .is_some()
    );
    assert_eq!(
        reading
            .query_all_by_role_and_label(Role::Label, english(Text::BeingRead))
            .count(),
        2
    );
    let none_coming = harness_on(Text::TabSignal, vec![expecting_speaker_map(false)], WIDE);
    assert!(
        none_coming
            .query_by_label(english(Text::ActiveSpeakers))
            .is_none()
    );
}

/// Greyed-out extras come on top of what applies now: the note why a zone's controls are off
/// stays.
#[test]
fn the_zone_off_note_stays_with_unavailable_settings_shown() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    let device = device(LIVING_ROOM, 2, true, state);
    let mut harness = harness_with_appearance(device, "show_unavailable = true");
    open_tab(&mut harness, Text::TabZone2);
    assert!(harness.query_by_label(english(Text::ZoneIsOff)).is_some());
}

#[test]
fn the_audyssey_note_stays_with_unavailable_settings_shown() {
    let mut state = playing_state();
    state.audio.audyssey_calibrated = Some(false);
    let device = device(LIVING_ROOM, 2, true, state);
    let mut harness = harness_with_appearance(device, "show_unavailable = true");
    open_tab(&mut harness, Text::TabSound);
    let note = english(Text::AudysseyNotCalibrated);
    assert!(harness.query_by_label(note).is_some());
}

/// The part menu offers moves within what applies now, the arrangement the app applies them to;
/// greyed rows after the last part do not count as a place to move to.
#[test]
fn the_part_menu_counts_only_what_applies_now() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    let device = device(LIVING_ROOM, 2, true, state);
    let mut harness = harness_with_appearance(device, "show_unavailable = true");
    open_tab(&mut harness, Text::TabZone2);
    right_click(&mut harness, english(Text::ZoneIsOff));
    let move_down = harness.get_by_label(english(Text::MoveDown));
    assert!(move_down.accesskit_node().is_disabled());
}

/// The maximum volume follows the chosen scale like the zone volumes.
#[test]
fn the_maximum_volume_shows_on_the_chosen_scale() {
    let mut state = playing_state();
    state.maximum_volume = Some(volume(10.0));
    let device = device(LIVING_ROOM, 2, true, state);
    let mut harness = harness_with_appearance(device, "volume_scale = \"absolute\"");
    harness.get_by_label(english(Text::DeviceInfo)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("90.0").is_some());
}

/// The symbol before the shown source is drawn only; a screen reader hears the source's name.
#[test]
fn the_source_choice_reads_its_name_without_the_symbol() {
    let harness = harness_for(playing_state());
    let values: Vec<String> = harness
        .get_all_by_role(Role::ComboBox)
        .filter_map(|node| node.accesskit_node().value())
        .collect();
    assert!(values.iter().any(|value| value == "Blu-ray"), "{values:?}");
    let private_use = |value: &String| {
        value
            .chars()
            .any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c))
    };
    assert!(!values.iter().any(private_use), "{values:?}");
}

/// The spinner of a grid being read is named by its note, not an unnamed progress node.
#[test]
fn the_reading_spinner_is_named() {
    let harness = harness_on(Text::TabSignal, vec![expecting_speaker_map(true)], WIDE);
    let note = english(Text::BeingRead);
    let spinners: Vec<_> = harness.get_all_by_role(Role::ProgressIndicator).collect();
    assert!(!spinners.is_empty());
    assert!(
        spinners
            .iter()
            .all(|node| node.accesskit_node().label().as_deref() == Some(note))
    );
}

/// A greyed-out part is not in the arrangement, so once hidden it could not be shown again until
/// it applies; its menu offers no Hide.
#[test]
fn a_greyed_out_part_offers_no_hide() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    let device = device(LIVING_ROOM, 2, true, state);
    let mut harness = harness_with_appearance(device, "show_unavailable = true");
    open_tab(&mut harness, Text::TabZone2);
    right_click(&mut harness, english(Text::Mute));
    assert!(
        harness
            .query_by_label(english(Text::CustomiseMenu))
            .is_some()
    );
    assert!(harness.query_by_label(english(Text::Hide)).is_none());
}

/// Greyed out or not, the same tabs stand: a tab holding only greyed-out parts would count as
/// empty for a menu move and be passed over while it stood on screen.
#[test]
fn unavailable_settings_add_no_tab() {
    let mut state = playing_state();
    state.zone2.power = Some(false);
    let device = device(LIVING_ROOM, 2, true, state);
    let tabs = |harness: &Harness<'_, Fixture>| -> Vec<String> {
        harness
            .get_all_by_role(Role::Tab)
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    };
    let state_with = |appearance: &str| {
        format!(
            "start_tab = \"last_used\"

[customisations.Test]
collected = []
             hidden = [\"item.power.zone2\", \"item.zone_off_notice.zone2\"]

             [appearance]
{appearance}
"
        )
    };
    let normal = harness_with_state_for(vec![device.clone()], &state_with(""));
    let greyed = harness_with_state_for(vec![device], &state_with("show_unavailable = true"));
    let zone2 = english(Text::TabZone2).to_owned();
    assert!(!tabs(&normal).contains(&zone2), "{:?}", tabs(&normal));
    assert_eq!(tabs(&greyed), tabs(&normal));
}

/// Allowing loud volumes lifts the volume limit; with symbols and text the switch keeps its word,
/// a loudspeaker alone did not say what it does.
#[test]
fn the_loud_switch_keeps_its_word_beside_the_symbol() {
    let harness = harness_with_labels("symbols_and_text");
    let texts = painted_texts(&harness);
    assert!(texts.contains(english(Text::AllowLoud)), "{texts:?}");
    assert!(texts.contains(icons::VOLUME), "{texts:?}");
}

/// Zone 2 steps in whole decibels; on the 0–98 scale the receiver shows it without a decimal
/// ("40", measured on an AVC-X3800H), the main zone with one ("55.0").
#[test]
fn zone2_shows_whole_numbers_on_the_receivers_scale() {
    let mut harness = harness_with_appearance(living_room(), "volume_scale = \"absolute\"");
    assert!(harness.query_by_label("50.0").is_some());
    open_tab(&mut harness, Text::TabZone2);
    assert!(harness.query_by_label("40").is_some());
    assert!(harness.query_by_label("40.0").is_none());
}

/// A screen reader hears the volume as the screen shows it, on the chosen scale.
#[test]
fn the_volume_slider_reads_the_chosen_scale() {
    let harness = harness_with_appearance(living_room(), "volume_scale = \"absolute\"");
    let values: Vec<String> = harness
        .get_all_by_role(Role::Slider)
        .filter_map(|node| node.accesskit_node().value())
        .collect();
    assert!(values.iter().any(|value| value == "50.0"), "{values:?}");
}

/// A framed chip is no single widget, so a wrapping line does not break before it on its own;
/// with symbols and long values the chips must still stay inside a narrow window.
#[test]
fn signal_chips_wrap_inside_a_narrow_window() {
    let mut state = playing_state();
    state.signal.input_format = Some("Dolby Atmos (Dolby TrueHD)".to_owned());
    state.signal.sample_rate = Some("48 kHz".to_owned());
    state.signal.channel_layout = Some("5.1.4 channels plus height".to_owned());
    state.signal.output_resolution = Some("3840x2160p 59.94 Hz HDR10+".to_owned());
    let harness = harness(vec![device(LIVING_ROOM, 2, true, state)], NARROW);
    for value in [
        "Dolby Atmos (Dolby TrueHD)",
        "5.1.4 channels plus height",
        "3840x2160p 59.94 Hz HDR10+",
    ] {
        let right = harness.get_by_label(value).rect().right();
        assert!(right <= NARROW.x, "{value} ends at {right}");
    }
}

/// Wayland tells no program where its windows are, and the size was lost along with the place.
#[test]
fn a_window_without_a_known_place_keeps_its_size() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let mut dashboard = Dashboard::new(Language::English, folder.path().to_path_buf());
    let context = Context::default();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
        ..RawInput::default()
    };
    let mut output = context.run_ui(input, |ui| dashboard.follow_window(ui.ctx()));
    output.textures_delta.clear();
    dashboard.store_window();
    let window = load_state(folder.path()).window.expect("a stored window");
    assert_eq!((window.width, window.height), (900.0, 600.0));
}

/// `living_room` with three sources read for the Inputs window; with `page`, the page's
/// choices too.
fn with_inputs(page: bool) -> DeviceModel {
    let mut model = living_room();
    for (source, hdmi) in [
        (KnownSource::SatelliteCable, Connector::Hdmi(1)),
        (KnownSource::Cd, Connector::Off),
        (KnownSource::Aux2, Connector::Hdmi(6)),
    ] {
        model.state.sources.insert(
            source.token().to_owned(),
            SourceInfo {
                name: Some(source.token().to_owned()),
                used: Some(true),
                connectors: BTreeMap::from([(ConnectorKind::Hdmi, hdmi)]),
                input_mode: Some(SourceInputMode::Auto),
                level: Some(0),
                ..SourceInfo::default()
            },
        );
    }
    let entry = |source: KnownSource| InputPageSource {
        source: Source::Known(source),
        default_name: Some(source.token().to_owned()),
        changeable: BTreeSet::from([
            InputField::Name,
            InputField::Usage,
            InputField::Connector(ConnectorKind::Hdmi),
            InputField::InputMode,
            InputField::Level,
        ]),
        input_modes: vec![SourceInputMode::Auto, SourceInputMode::Hdmi],
    };
    let page = page.then(|| InputSetupPage {
        columns: BTreeSet::from([ConnectorKind::Hdmi]),
        sources: vec![
            entry(KnownSource::SatelliteCable),
            entry(KnownSource::Cd),
            entry(KnownSource::Aux2),
        ],
        choices: BTreeMap::from([(
            ConnectorKind::Hdmi,
            vec![Connector::Off, Connector::Hdmi(1), Connector::Hdmi(6)],
        )]),
        name_limit: 16,
    });
    let read = model.start_input_setup_read();
    model.answer_input_setup_read(read, source_read(page));
    model
}

/// Opens the window and answers a fresh read with what the test model holds, in the same frame
/// gap as the app can: the read starts after the click and is answered before the next frame.
fn open_inputs(harness: &mut Harness<'_, Fixture>) {
    harness.get_by_label(english(Text::Inputs)).click();
    answer_inputs_again(harness);
}

fn answer_inputs_again(harness: &mut Harness<'_, Fixture>) {
    harness.step();
    let model = &mut harness.state_mut().devices[0];
    let answer = model
        .input_setup()
        .cloned()
        .expect("a test model with a read");
    let read = model.start_input_setup_read();
    model.answer_input_setup_read(read, answer);
    harness.run_steps(SETTLE_FRAMES);
}

/// Hands the window's actions to the model, as the app does, so they are pending.
fn submit_sent(harness: &mut Harness<'_, Fixture>) -> Vec<Action> {
    let sent: Vec<Action> = harness
        .state_mut()
        .actions
        .drain(..)
        .map(|(_, action)| action)
        .collect();
    for action in &sent {
        let device = &mut harness.state_mut().devices[0];
        let _ = device.submit(action, Origin::Click, 0.0, CLOCK, false);
    }
    sent
}

fn field(source: &str, text: Text) -> String {
    format!("{source} {}", english(text))
}

fn type_name(harness: &mut Harness<'_, Fixture>, source: &str, name: &str) {
    let label = field(source, Text::InputsName);
    harness.get_by_label(&label).focus();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.get_by_label(&label).type_text(name);
    harness.run_steps(SETTLE_FRAMES);
}

#[test]
fn the_inputs_window_is_requested_and_lists_every_source() {
    let mut harness = harness(vec![living_room()], WIDE);
    harness.get_by_label(english(Text::Inputs)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness
            .state_mut()
            .dashboard
            .take_input_setup_read_request(),
        Some(LIVING_ROOM.to_owned())
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsReading))
            .is_some()
    );
    harness.state_mut().devices[0] = with_inputs(true);
    harness.run_steps(SETTLE_FRAMES);
    for source in ["SAT/CBL", "CD", "AUX2"] {
        let label = field(source, Text::InputsName);
        assert!(harness.query_by_label(&label).is_some(), "{label}");
    }
}

#[test]
fn an_edited_name_counts_as_one_change_and_apply_sends_it() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    assert!(harness.query_by_label("1 change").is_some());
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    let sent: Vec<Action> = harness
        .state_mut()
        .actions
        .drain(..)
        .map(|(_, action)| action)
        .collect();
    assert_eq!(
        sent,
        [Action::SetSourceValue {
            source: KnownSource::Aux2,
            value: InputValue::Name("Player".to_owned()),
        }]
    );
}

#[test]
fn a_change_the_receiver_did_not_take_shows_not_taken() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsNotTaken))
            .is_some()
    );
}

/// `with_inputs` with all three connector columns, as the receiver's page has them.
fn with_three_columns() -> DeviceModel {
    let mut model = with_inputs(true);
    let Some(InputSetupDetails::Read(mut read)) = model.input_setup().cloned() else {
        panic!("a read");
    };
    let page = read.page.as_mut().expect("a page");
    page.columns = BTreeSet::from([
        ConnectorKind::Hdmi,
        ConnectorKind::Digital,
        ConnectorKind::Analog,
    ]);
    page.choices.insert(
        ConnectorKind::Digital,
        vec![Connector::Off, Connector::Optical(1), Connector::Coaxial(1)],
    );
    page.choices.insert(
        ConnectorKind::Analog,
        vec![Connector::Off, Connector::Analog(1)],
    );
    for entry in &mut page.sources {
        entry.changeable.extend([
            InputField::Connector(ConnectorKind::Digital),
            InputField::Connector(ConnectorKind::Analog),
        ]);
    }
    for info in model.state.sources.values_mut() {
        info.connectors
            .insert(ConnectorKind::Digital, Connector::Optical(1));
        info.connectors
            .insert(ConnectorKind::Analog, Connector::Analog(1));
    }
    let next = model.start_input_setup_read();
    model.answer_input_setup_read(next, InputSetupDetails::Read(read));
    model
}

/// The smallest window the app allows.
const SMALLEST_WINDOW: Vec2 = Vec2::new(640.0, 480.0);
/// The smallest window at the largest zoom.
const SMALLEST_WINDOW_ZOOMED: Vec2 = Vec2::new(427.0, 320.0);

/// At the smallest window a note on a row was drawn past the right edge, and the table could
/// not be scrolled sideways to the last column.
#[test]
fn the_smallest_window_keeps_notes_and_every_column_reachable() {
    for language in [Language::English, Language::German] {
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(
            folder.path().join("denon-desktop.state.toml"),
            RECEIVER_TABS_STATE,
        )
        .expect("write");
        let mut harness = harness_in(
            vec![with_three_columns()],
            language,
            SMALLEST_WINDOW,
            folder.path(),
        );
        let text = |text: Text| tr(language, text);
        harness.get_by_label(text(Text::Inputs)).click();
        answer_inputs_again(&mut harness);
        let name = format!("AUX2 {}", text(Text::InputsName));
        harness.get_by_label(&name).focus();
        harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        harness.get_by_label(&name).type_text("Player");
        harness.run_steps(SETTLE_FRAMES);
        harness.get_by_label(text(Text::Apply)).click();
        harness.run_steps(SETTLE_FRAMES);
        let inside = |rect: Rect| {
            rect.left() >= 0.0
                && rect.right() <= SMALLEST_WINDOW.x
                && rect.bottom() <= SMALLEST_WINDOW.y
        };
        let note = harness.get_by_label(text(Text::InputsNotTaken)).rect();
        assert!(inside(note), "{language:?}: the note is at {note:?}");
        let level = format!("AUX2 {}", text(Text::InputsLevel));
        harness.get_by_label(&level).scroll_to_me();
        harness.run_steps(SETTLE_FRAMES);
        let level = harness.get_by_label(&level).rect();
        assert!(inside(level), "{language:?}: the level is at {level:?}");
        for button in [Text::Apply, Text::InputsNamesDefaults] {
            let rect = harness.get_by_label(text(button)).rect();
            assert!(inside(rect), "{language:?}: {button:?} is at {rect:?}");
        }
    }
}

/// A receiver lists every known source; the table must leave its buttons on screen.
#[test]
fn a_long_source_list_keeps_the_buttons_in_the_smallest_window() {
    let mut model = with_three_columns();
    let Some(InputSetupDetails::Read(mut read)) = model.input_setup().cloned() else {
        panic!("a read");
    };
    let page = read.page.as_mut().expect("a page");
    let template = page.sources[0].clone();
    let template_info = model.state.sources["AUX2"].clone();
    for source in KnownSource::ALL {
        let entry = InputPageSource {
            source: Source::Known(*source),
            default_name: Some(source.token().to_owned()),
            ..template.clone()
        };
        if !page
            .sources
            .iter()
            .any(|known| known.source == entry.source)
        {
            page.sources.push(entry);
        }
        model
            .state
            .sources
            .entry(source.token().to_owned())
            .or_insert_with(|| template_info.clone());
    }
    assert_eq!(page.sources.len(), KnownSource::ALL.len());
    let next = model.start_input_setup_read();
    model.answer_input_setup_read(next, InputSetupDetails::Read(read));
    let mut harness = harness(vec![model], SMALLEST_WINDOW);
    open_inputs(&mut harness);
    for button in [Text::Apply, Text::Cancel, Text::InputsNamesDefaults] {
        let rect = harness.get_by_label(english(button)).rect();
        assert!(
            rect.bottom() <= SMALLEST_WINDOW.y && rect.right() <= SMALLEST_WINDOW.x,
            "{button:?} is at {rect:?}"
        );
    }
}

#[test]
fn a_value_changed_on_the_receiver_is_not_sent() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    harness.state_mut().devices[0]
        .state
        .sources
        .get_mut("AUX2")
        .expect("AUX2")
        .name = Some("Other".to_owned());
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state_mut().actions.is_empty());
    assert!(
        harness
            .query_by_label(english(Text::InputsChangedOnReceiver))
            .is_some()
    );
}

#[test]
fn factory_defaults_ask_first() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    harness
        .get_by_label(english(Text::InputsNamesDefaults))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsNamesDefaultsQuestion))
            .is_some()
    );
    assert_eq!(
        harness.state_mut().dashboard.take_input_defaults_request(),
        None
    );
    harness.get_by_label(english(Text::InputsReset)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state_mut().dashboard.take_input_defaults_request(),
        Some((LIVING_ROOM.to_owned(), InputDefaults::Names))
    );
}

/// A name reset that left a name unchanged went unmarked: the window read the names
/// again without a word.
#[test]
fn a_name_the_reset_left_shows_not_reset() {
    let mut model = with_inputs(true);
    model.state.sources.get_mut("AUX2").expect("AUX2").name = Some("Player".to_owned());
    let mut harness = harness(vec![model], WIDE);
    open_inputs(&mut harness);
    harness
        .get_by_label(english(Text::InputsNamesDefaults))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::InputsReset)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsNotReset))
            .is_none()
    );
    answer_inputs_again(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::InputsNotReset))
            .is_some()
    );
}

#[test]
fn a_connector_reset_says_it_cannot_be_checked() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    harness
        .get_by_label(english(Text::InputsAssignmentDefaults))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::InputsReset)).click();
    harness.run_steps(SETTLE_FRAMES);
    answer_inputs_again(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::InputsResetUnverified))
            .is_some()
    );
}

#[test]
fn a_cancelled_reset_sends_nothing() {
    for (button, question) in [
        (
            Text::InputsAssignmentDefaults,
            Text::InputsAssignmentDefaultsQuestion,
        ),
        (Text::InputsNamesDefaults, Text::InputsNamesDefaultsQuestion),
    ] {
        let mut harness = harness(vec![with_inputs(true)], WIDE);
        open_inputs(&mut harness);
        harness.get_by_label(english(button)).click();
        harness.run_steps(SETTLE_FRAMES);
        let shown = harness.get_by_label(english(question)).rect();
        // The window's own Cancel stays under the question; the question's is right below it.
        harness
            .get_all_by_label(english(Text::Cancel))
            .filter(|node| node.rect().top() >= shown.bottom())
            .min_by(|one, other| one.rect().top().total_cmp(&other.rect().top()))
            .expect("the question's Cancel")
            .click();
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(english(question)).is_none());
        assert_eq!(
            harness.state_mut().dashboard.take_input_defaults_request(),
            None,
            "{button:?}"
        );
    }
}

#[test]
fn closing_with_changes_asks_first() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    assert!(!read_again_button(&harness).accesskit_node().is_disabled());
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsDiscardQuestion))
            .is_some()
    );
}

#[test]
fn without_the_web_control_pages_connectors_are_read_only() {
    let mut harness = harness(vec![with_inputs(false)], WIDE);
    open_inputs(&mut harness);
    assert!(
        harness
            .query_by_label(&field("AUX2", Text::InputsName))
            .is_some()
    );
    assert!(
        harness
            .query_by_label(&field("AUX2", Text::InputsHdmi))
            .is_none()
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsNoPage))
            .is_some()
    );
}

/// In the table the name fields shrank to about four characters: a grid cell offered only the
/// width of the column header.
#[test]
fn the_name_field_has_room_for_a_full_name() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    let width = harness
        .get_by_label(&field("AUX2", Text::InputsName))
        .rect()
        .width();
    assert!(width >= 120.0, "{width}");
}

/// Reopened, the window built its rows from the read of the last opening, before the new one
/// had even started.
#[test]
fn a_reopened_window_waits_for_its_own_read() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Inputs)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsReading))
            .is_some()
    );
    assert!(
        harness
            .query_by_label(&field("AUX2", Text::InputsName))
            .is_none()
    );
}

/// A connector two sources use is named in the row, not only in a tooltip.
#[test]
fn a_shared_connector_names_the_other_source_in_the_row() {
    let mut model = with_inputs(true);
    model
        .state
        .sources
        .get_mut("CD")
        .expect("CD")
        .connectors
        .insert(ConnectorKind::Hdmi, Connector::Hdmi(1));
    let mut harness = harness(vec![model], WIDE);
    open_inputs(&mut harness);
    let note = format!("{} SAT/CBL", english(Text::InputsAlsoOn));
    assert!(harness.query_by_label(&note).is_some(), "{note}");
}

/// The X3600H reports `GAME` and `DVD`, which the table has no row for, so a connector shared
/// with one of them looked free.
#[test]
fn a_connector_shared_with_a_source_without_a_row_is_named() {
    let mut model = with_inputs(true);
    for (token, peer) in [("GAME", "AUX2"), ("DVD", "SAT/CBL")] {
        let shared = model.state.sources[peer].clone();
        model.state.sources.insert(token.to_owned(), shared);
    }
    let mut harness = harness(vec![model], WIDE);
    open_inputs(&mut harness);
    for token in ["GAME", "DVD"] {
        let note = format!("{} {token}", english(Text::InputsAlsoOn));
        assert_eq!(harness.query_all_by_label(&note).count(), 1, "{note}");
        let name = field(token, Text::InputsName);
        assert!(harness.query_by_label(&name).is_none(), "{name}");
    }
    answer_inputs_without(
        &mut harness,
        &[QueryTarget::SourceConnectors(ConnectorKind::Hdmi)],
    );
    let note = format!("{} DVD", english(Text::InputsAlsoOn));
    assert!(harness.query_by_label(&note).is_none(), "not read");
}

/// Two sources sharing both the digital and the analog connector got the same note twice in
/// each row.
#[test]
fn two_shared_connectors_of_one_peer_give_one_note_per_row() {
    for language in [Language::English, Language::German] {
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(
            folder.path().join("denon-desktop.state.toml"),
            RECEIVER_TABS_STATE,
        )
        .expect("write");
        let mut harness = harness_in(vec![with_three_columns()], language, WIDE, folder.path());
        harness.get_by_label(tr(language, Text::Inputs)).click();
        answer_inputs_again(&mut harness);
        let note = format!("{} CD", tr(language, Text::InputsAlsoOn));
        // The satellite and the AUX2 row each name the CD once; CD itself is not its own peer.
        assert_eq!(harness.query_all_by_label(&note).count(), 2, "{note}");
    }
}

/// Typed one key per frame, the space after "CD" vanished before "Player" came.
#[test]
fn a_space_typed_after_a_name_stays() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    let label = field("CD", Text::InputsName);
    harness.get_by_label(&label).focus();
    harness.key_press(Key::End);
    harness.get_by_label(&label).type_text(" ");
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(&label).type_text("Player");
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("1 change").is_some());
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    let sent: Vec<Action> = harness
        .state_mut()
        .actions
        .drain(..)
        .map(|(_, action)| action)
        .collect();
    assert_eq!(
        sent,
        [Action::SetSourceValue {
            source: KnownSource::Cd,
            value: InputValue::Name("CD Player".to_owned()),
        }]
    );
}

/// Without the web interface the window hid the connectors Telnet reported.
#[test]
fn without_the_pages_the_reported_connectors_are_shown() {
    let mut harness = harness(vec![with_inputs(false)], WIDE);
    open_inputs(&mut harness);
    assert!(harness.query_by_label("HDMI 6").is_some());
}

/// The connectors read as the receiver's short tokens ("HD1", "OP2"), which say little to
/// someone who does not know the command sheet.
#[test]
fn connectors_are_written_out() {
    for (language, hdmi, digital, analog) in [
        (Language::English, "HDMI 6", "Optical 1", "Analogue 1"),
        (Language::German, "HDMI 6", "Optisch 1", "Analog 1"),
    ] {
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(
            folder.path().join("denon-desktop.state.toml"),
            RECEIVER_TABS_STATE,
        )
        .expect("write");
        let mut harness = harness_in(vec![with_three_columns()], language, WIDE, folder.path());
        let text = |text: Text| tr(language, text);
        harness.get_by_label(text(Text::Inputs)).click();
        answer_inputs_again(&mut harness);
        for (column, shown) in [
            (Text::InputsHdmi, hdmi),
            (Text::InputsDigital, digital),
            (Text::InputsAnalog, analog),
        ] {
            let label = format!("AUX2 {}", text(column));
            let value = harness.get_by_label(&label).value();
            assert_eq!(value.as_deref(), Some(shown), "{language:?} {label}");
        }
    }
}

/// Two changes go out one after the other: the second only once the first was answered.
#[test]
fn apply_sends_one_change_at_a_time() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Disc");
    harness.get_by_label(english(Text::Apply)).click();
    harness.step();
    assert_eq!(submit_sent(&mut harness).len(), 1);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.state_mut().actions.is_empty(),
        "the first is still pending"
    );
}

/// Steps only while the app asks for another frame, as the native window does.
fn run_on_demand(harness: &mut Harness<'_, Fixture>) {
    const MOST_FRAMES: usize = 50;
    for _ in 0..MOST_FRAMES {
        harness.step();
        if !harness.ctx.has_requested_repaint() {
            return;
        }
    }
    panic!("still asking for frames after {MOST_FRAMES}");
}

/// The app draws only on demand: Apply stopped part-way, "Applying…" and a locked table, until the
/// pointer moved.
#[test]
fn apply_finishes_without_further_input() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Disc");
    harness.get_by_label(english(Text::Apply)).click();
    // Only the frames the app asks for; the changes are answered at once (none pending).
    run_on_demand(&mut harness);
    let sent = harness.state_mut().actions.len();
    assert_eq!(sent, 2, "both changes sent");
    assert!(
        harness
            .query_by_label(english(Text::InputsApplying))
            .is_none()
    );
}

/// Cancel and Discard closed the window while sent changes kept arriving: the question now says
/// what is already on its way, and the rest is not sent.
#[test]
fn closing_while_applying_stops_what_is_not_sent_yet() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Disc");
    harness.get_by_label(english(Text::Apply)).click();
    harness.step();
    submit_sent(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsStopQuestion))
            .is_some()
    );
    harness.get_by_label(english(Text::InputsStop)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(&field("CD", Text::InputsName))
            .is_none(),
        "closed"
    );
    harness.state_mut().devices[0] = with_inputs(true);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.state_mut().actions.is_empty(),
        "the second change was not sent"
    );
}

/// A name typed while an earlier change was pending vanished when that change was answered.
#[test]
fn the_table_cannot_be_edited_while_applying() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    harness.get_by_label(english(Text::Apply)).click();
    harness.step();
    submit_sent(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    let disabled = harness
        .get_by_label(&field("CD", Text::InputsName))
        .accesskit_node()
        .is_disabled();
    assert!(disabled);
}

/// A note of an earlier Apply stayed beside the values of a new read.
#[test]
fn a_new_read_clears_the_notes_of_the_last_apply() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsNotTaken))
            .is_some()
    );
    answer_inputs_again(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::InputsNotTaken))
            .is_none()
    );
}

/// Apply after the connection dropped refused the edit and put the value read back in its
/// field, so the name had to be typed again.
#[test]
fn apply_waits_for_the_connection_and_keeps_the_edit() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    let lost = || -> Snapshot { unreachable!("connection events carry no state") };
    harness.state_mut().devices[0].apply(&Event::Connection(ConnectionState::Disconnected), lost);
    harness.run_steps(SETTLE_FRAMES);
    let apply = harness.get_by_label(english(Text::Apply));
    assert!(
        apply.accesskit_node().is_disabled(),
        "no Apply while offline"
    );
    let name = harness
        .get_by_label(&field("AUX2", Text::InputsName))
        .accesskit_node()
        .value();
    assert_eq!(name.as_deref(), Some("Player"));
}

/// The read after a reconnect started the draft again, so an edit typed before the connection
/// dropped was lost although the receiver still held the value it was made against.
#[test]
fn an_edit_survives_the_read_after_a_reconnect() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Disc");
    let lost = || -> Snapshot { unreachable!("connection events carry no state") };
    let model = &mut harness.state_mut().devices[0];
    model.apply(&Event::Connection(ConnectionState::Disconnected), lost);
    model.apply(&Event::Connection(ConnectionState::Online), lost);
    model.state.sources.get_mut("CD").expect("CD").name = Some("Compact".to_owned());
    harness.run_steps(SETTLE_FRAMES);
    answer_inputs_again(&mut harness);
    let value = |harness: &Harness<'_, Fixture>, source: &str| {
        harness
            .get_by_label(&field(source, Text::InputsName))
            .accesskit_node()
            .value()
    };
    assert_eq!(
        value(&harness, "AUX2").as_deref(),
        Some("Player"),
        "unchanged value: kept"
    );
    assert_eq!(
        value(&harness, "CD").as_deref(),
        Some("Compact"),
        "changed value: the receiver's"
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsChangedOnReceiver))
            .is_some(),
        "the dropped edit is marked"
    );
    assert!(harness.query_by_label("1 change").is_some());
    assert!(
        !harness
            .get_by_label(english(Text::Apply))
            .accesskit_node()
            .is_disabled()
    );
}

/// Answers a fresh read as `answer_inputs_again` does, with `unanswered` left unanswered.
fn answer_inputs_without(harness: &mut Harness<'_, Fixture>, unanswered: &[QueryTarget]) {
    harness.step();
    let model = &mut harness.state_mut().devices[0];
    let Some(InputSetupDetails::Read(read)) = model.input_setup().cloned() else {
        panic!("a test model with a read");
    };
    let answered = SOURCE_SETUP_LISTS
        .into_iter()
        .filter(|list| !unanswered.contains(list))
        .collect();
    let number = model.start_input_setup_read();
    model.answer_input_setup_read(
        number,
        InputSetupDetails::Read(InputSetupRead {
            page: read.page,
            answered,
        }),
    );
    harness.run_steps(SETTLE_FRAMES);
}

/// The read left the levels unanswered, yet the window showed the levels known before as read
/// and let them be changed.
#[test]
fn a_partly_answered_read_shows_the_unanswered_field_greyed_and_not_editable() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    harness.get_by_label(english(Text::Inputs)).click();
    answer_inputs_without(&mut harness, &[QueryTarget::SourceLevels]);
    let level_label = field("AUX2", Text::InputsLevel);
    let level = harness.get_by_label(&level_label);
    assert!(level.accesskit_node().is_disabled(), "not editable");
    assert_eq!(
        level.accesskit_node().value().as_deref(),
        Some(english(Text::SetupNotRead)),
        "not shown as read"
    );
    assert_ne!(level.accesskit_node().role(), Role::ComboBox, "no choice");
    let name_label = field("AUX2", Text::InputsName);
    let name = harness.get_by_label(&name_label);
    assert!(
        !name.accesskit_node().is_disabled(),
        "an answered list stays editable"
    );
}

/// The X3600H reports its game input as `GAME` in use, while the page's table names it `GAME1`:
/// the `GAME1` row has no reported usage and showed an empty box, which reads as "not shown".
#[test]
fn a_page_source_without_reported_usage_shows_unknown_not_unchecked() {
    let mut model = with_inputs(true);
    let reported_game = model.state.sources["AUX2"].clone();
    model.state.sources.insert("GAME".to_owned(), reported_game);
    let Some(InputSetupDetails::Read(mut read)) = model.input_setup().cloned() else {
        panic!("a test model with a read");
    };
    let page = read.page.as_mut().expect("a page");
    let game1 = InputPageSource {
        source: Source::Known(KnownSource::Game1),
        default_name: Some(KnownSource::Game1.token().to_owned()),
        ..page.sources[0].clone()
    };
    page.sources.push(game1);
    let number = model.start_input_setup_read();
    model.answer_input_setup_read(number, InputSetupDetails::Read(read));
    let mut harness = harness(vec![model], WIDE);
    open_inputs(&mut harness);
    let show_label = field(KnownSource::Game1.token(), Text::InputsShow);
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, &show_label)
            .is_none(),
        "no box that reads as unchecked"
    );
    let show = harness.get_by_label(&show_label);
    assert_eq!(
        show.accesskit_node().value().as_deref(),
        Some(UNKNOWN_VALUE)
    );
    assert!(show.accesskit_node().is_disabled(), "not editable");
}

/// After a reconnect the read left the names unanswered: the typed name was dropped as "changed
/// on the receiver", although the receiver's name was only not known.
#[test]
fn an_edit_whose_list_the_reconnect_read_left_unanswered_is_kept_and_not_sent() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    let lost = || -> Snapshot { unreachable!("connection events carry no state") };
    let model = &mut harness.state_mut().devices[0];
    model.apply(&Event::Connection(ConnectionState::Disconnected), lost);
    model.apply(&Event::Connection(ConnectionState::Online), lost);
    // The reconnect emptied the state, and the names list stayed unanswered.
    for info in model.state.sources.values_mut() {
        info.name = None;
    }
    harness.run_steps(SETTLE_FRAMES);
    answer_inputs_without(&mut harness, &[QueryTarget::SourceNames]);
    assert!(
        harness
            .query_by_label(english(Text::InputsChangedOnReceiver))
            .is_none(),
        "not dropped as changed"
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsCannotBeChecked))
            .is_some(),
        "marked"
    );
    assert!(harness.query_by_label("1 change").is_some(), "kept");
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.state().actions.is_empty(),
        "not sent while unknown: {:?}",
        harness.state().actions
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsCannotBeChecked))
            .is_some()
    );
    assert!(harness.query_by_label("1 change").is_some(), "still kept");
    let model = &mut harness.state_mut().devices[0];
    for (token, info) in &mut model.state.sources {
        info.name = Some(token.clone());
    }
    answer_inputs_without(&mut harness, &[]);
    let name_label = field("AUX2", Text::InputsName);
    let name = harness.get_by_label(&name_label);
    assert_eq!(name.accesskit_node().value().as_deref(), Some("Player"));
    assert!(!name.accesskit_node().is_disabled());
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    let sent: Vec<Action> = harness
        .state_mut()
        .actions
        .drain(..)
        .map(|(_, action)| action)
        .collect();
    assert_eq!(
        sent,
        [Action::SetSourceValue {
            source: KnownSource::Aux2,
            value: InputValue::Name("Player".to_owned()),
        }],
        "sent once the read answered the names"
    );
}

/// Every change was held because the read left its list unanswered, yet Apply stayed enabled
/// and sent nothing when clicked.
#[test]
fn apply_is_disabled_while_every_change_is_held() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    answer_inputs_without(&mut harness, &[QueryTarget::SourceNames]);
    assert!(harness.query_by_label("1 change").is_some(), "kept");
    let apply = harness.get_by_label(english(Text::Apply));
    assert!(apply.accesskit_node().is_disabled(), "nothing to send");
    answer_inputs_without(&mut harness, &[]);
    let apply = harness.get_by_label(english(Text::Apply));
    assert!(
        !apply.accesskit_node().is_disabled(),
        "sendable once the read answered the names"
    );
}

fn read_again_button<'a>(harness: &'a Harness<'_, Fixture>) -> egui_kittest::Node<'a> {
    harness.get_by_label(english(Text::InputsReadAgain))
}

/// A held edit waited for a reconnect, because nothing in the window could read again.
#[test]
fn read_again_reads_again_and_a_held_edit_becomes_sendable() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    let _ = harness
        .state_mut()
        .dashboard
        .take_input_setup_read_request();
    type_name(&mut harness, "AUX2", "Player");
    answer_inputs_without(&mut harness, &[QueryTarget::SourceNames]);
    assert!(
        harness
            .get_by_label(english(Text::Apply))
            .accesskit_node()
            .is_disabled(),
        "held: nothing to send"
    );
    assert!(!read_again_button(&harness).accesskit_node().is_disabled());
    read_again_button(&harness).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness
            .state_mut()
            .dashboard
            .take_input_setup_read_request(),
        Some(LIVING_ROOM.to_owned()),
        "the same read the window starts with"
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsReading))
            .is_some(),
        "reading"
    );
    answer_inputs_without(&mut harness, &[]);
    assert!(
        !harness
            .get_by_label(english(Text::Apply))
            .accesskit_node()
            .is_disabled(),
        "sendable once the read answered the names"
    );
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    let sent: Vec<Action> = harness
        .state_mut()
        .actions
        .drain(..)
        .map(|(_, action)| action)
        .collect();
    assert_eq!(
        sent,
        [Action::SetSourceValue {
            source: KnownSource::Aux2,
            value: InputValue::Name("Player".to_owned()),
        }]
    );
}

/// The read the button starts replaced the draft, so edits typed before it were lost.
#[test]
fn the_draft_is_kept_across_read_again() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Disc");
    let _ = harness
        .state_mut()
        .dashboard
        .take_input_setup_read_request();
    read_again_button(&harness).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .state_mut()
            .dashboard
            .take_input_setup_read_request()
            .is_some(),
        "reads again"
    );
    let model = &mut harness.state_mut().devices[0];
    model.state.sources.get_mut("CD").expect("CD").name = Some("Compact".to_owned());
    answer_inputs_without(&mut harness, &[]);
    let value = |harness: &Harness<'_, Fixture>, source: &str| {
        harness
            .get_by_label(&field(source, Text::InputsName))
            .accesskit_node()
            .value()
    };
    assert_eq!(value(&harness, "AUX2").as_deref(), Some("Player"), "kept");
    assert_eq!(value(&harness, "CD").as_deref(), Some("Compact"), "changed");
    assert!(
        harness
            .query_by_label(english(Text::InputsChangedOnReceiver))
            .is_some()
    );
    assert!(harness.query_by_label("1 change").is_some());
}

#[test]
fn read_again_is_off_while_applying() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    assert!(!read_again_button(&harness).accesskit_node().is_disabled());
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Disc");
    harness.get_by_label(english(Text::Apply)).click();
    harness.step();
    assert!(read_again_button(&harness).accesskit_node().is_disabled());
}

#[test]
fn read_again_is_off_while_a_question_is_open() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    assert!(!read_again_button(&harness).accesskit_node().is_disabled());
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsDiscardQuestion))
            .is_some()
    );
    assert!(read_again_button(&harness).accesskit_node().is_disabled());
}

#[test]
fn read_again_is_off_while_offline() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    assert!(!read_again_button(&harness).accesskit_node().is_disabled());
    let lost = || -> Snapshot { unreachable!("connection events carry no state") };
    let model = &mut harness.state_mut().devices[0];
    model.apply(&Event::Connection(ConnectionState::Disconnected), lost);
    harness.run_steps(SETTLE_FRAMES);
    assert!(read_again_button(&harness).accesskit_node().is_disabled());
}

#[test]
fn read_again_is_not_offered_while_the_window_reads() {
    let mut harness = harness(vec![living_room()], WIDE);
    harness.get_by_label(english(Text::Inputs)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsReading))
            .is_some()
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsReadAgain))
            .is_none()
    );
}

/// A second control renamed AUX2 while Apply's earlier change was pending; Apply still wrote
/// its own name over it, without the note that the receiver changed the value.
#[test]
fn a_value_changed_on_the_receiver_during_apply_is_not_written() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Disc");
    harness.get_by_label(english(Text::Apply)).click();
    harness.step();
    let first = harness.state_mut().actions.remove(0).1;
    assert!(
        matches!(
            first,
            Action::SetSourceValue {
                source: KnownSource::Cd,
                ..
            }
        ),
        "{first:?}"
    );
    let model = &mut harness.state_mut().devices[0];
    let Outcome::Send(_, request) = model.submit(&first, Origin::Click, 0.0, CLOCK, false) else {
        panic!("the first change goes out");
    };
    harness.run_steps(SETTLE_FRAMES);
    let model = &mut harness.state_mut().devices[0];
    model.state.sources.get_mut("AUX2").expect("AUX2").name = Some("Another".to_owned());
    model.state.sources.get_mut("CD").expect("CD").name = Some("Disc".to_owned());
    model.on_result(request, Ok(()));
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.state().actions.is_empty(),
        "{:?}",
        harness.state().actions
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsChangedOnReceiver))
            .is_some()
    );
}

/// A second control set CD's level while the undo's first level was on its way; the undo
/// still sent CD back to 0 dB without asking.
#[test]
fn a_value_changed_during_an_undo_asks_again() {
    let mut model = with_inputs(true);
    for source in [KnownSource::Aux2, KnownSource::Cd] {
        let action = Action::SetSourceValue {
            source,
            value: InputValue::Level(3),
        };
        let request = model
            .submit(&action, Origin::Batch(1), 0.0, CLOCK, false)
            .request()
            .expect("sent");
        model
            .state
            .sources
            .get_mut(source.token())
            .expect("source")
            .level = Some(3);
        model.on_result(request, Ok(()));
    }
    model.close_history_batch(1);
    let mut harness = harness(vec![model], WIDE);
    press_ctrl_z(&mut harness);
    let read = start_source_read(&mut harness);
    answer_source_read(&mut harness, read, 3);
    let (_, actions, first) = harness.state_mut().undos.pop().expect("an undo");
    assert_eq!(actions.len(), 2);
    let first = first.and_then(|outcome| outcome.request()).expect("sent");
    let model = &mut harness.state_mut().devices[0];
    model.state.sources.get_mut("CD").expect("CD").level = Some(6);
    model.on_result(first, Ok(()));
    let next = model.next_undo(1.0, CLOCK, false);
    assert_eq!(
        next, None,
        "CD changed: nothing more without a new decision"
    );
    harness.run_steps(SETTLE_FRAMES);
    let read = start_source_read(&mut harness);
    answer_source_read(&mut harness, read, 0);
    assert!(
        harness
            .query_by_label_contains(english(Text::HistoryChangedSince))
            .is_some(),
        "the undo asks again"
    );
    assert!(
        harness.state().undos.is_empty(),
        "nothing sent before the answer"
    );
}

/// A reset confirmed after the connection dropped still went out.
#[test]
fn a_reset_is_not_confirmed_while_the_receiver_is_unreachable() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    harness
        .get_by_label(english(Text::InputsNamesDefaults))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let lost = || -> Snapshot { unreachable!("connection events carry no state") };
    harness.state_mut().devices[0].apply(&Event::Connection(ConnectionState::Disconnected), lost);
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(english(Text::InputsReset)).is_none());
    assert_eq!(
        harness.state_mut().dashboard.take_input_defaults_request(),
        None
    );
}

/// After closing, a reconnect read the inputs again for a window no longer open.
#[test]
fn closing_the_window_ends_its_reads() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_input_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
}

/// The TV the X3800H reported on output 1 (2026-12-12).
fn hdmi_television() -> HdmiTelevision {
    let rates = |list: &[(u16, &str)]| -> Vec<FrameRate> {
        list.iter()
            .map(|(hertz, suffix)| FrameRate {
                hertz: *hertz,
                suffix: (*suffix).to_owned(),
            })
            .collect()
    };
    let family = |name: &str, list: &[(u16, &str)]| Resolution {
        family: name.to_owned(),
        rates: rates(list),
    };
    let all = [24, 25, 30, 50, 60, 100, 120].map(|hertz| (hertz, ""));
    HdmiTelevision {
        connected: Some(true),
        hdr: ["HDR10", "Dolby Vision", "HLG"].map(str::to_owned).to_vec(),
        resolutions: vec![
            family("480p", &[]),
            family("576i/p", &[]),
            family("1080i", &[(50, ""), (60, "")]),
            family("720p", &[(50, ""), (60, "")]),
            family("1080p", &all),
            family(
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

fn hdmi_source(name: &str) -> SourceInfo {
    SourceInfo {
        name: Some(name.to_owned()),
        used: Some(true),
        hdcp: Some(HdcpSetting::Auto),
        signal_format: Some(SignalFormat::Enhanced),
        ..SourceInfo::default()
    }
}

/// Blu-ray plays; Blu-ray, Media Player and TV Audio have their HDMI values read, output 1 has
/// the measured TV and output 2 nothing; the signal goes out as 8-bit RGB.
fn hdmi_state() -> ReceiverState {
    let mut state = playing_state();
    for (token, name) in [
        ("BD", "Blu-ray"),
        ("MPLAY", "Media Player"),
        ("TV", "TV Audio"),
    ] {
        state.sources.insert(token.to_owned(), hdmi_source(name));
    }
    state.sources.insert(
        "TUNER".to_owned(),
        SourceInfo {
            name: Some("Tuner".to_owned()),
            used: Some(true),
            ..SourceInfo::default()
        },
    );
    state
        .hdmi
        .televisions
        .insert(HdmiOutput::One, hdmi_television());
    state.hdmi.televisions.insert(
        HdmiOutput::Two,
        HdmiTelevision {
            connected: Some(false),
            ..HdmiTelevision::default()
        },
    );
    state.hdmi.signal.colour_space.output = Some(ColourSpace::Rgb);
    state.hdmi.signal.depth.output = Some(PixelDepth::Bits8);
    state
}

fn hdmi_read_offered() -> HdmiRead {
    HdmiRead {
        offered: HdmiOffered::Offered,
        failed: false,
        read_at: Some(std::time::SystemTime::now()),
    }
}

fn hdmi_device(state: ReceiverState, hdmi_read: HdmiRead) -> DeviceModel {
    DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(capabilities(2, true)),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read,
            dirac_slot_awaited: false,
        },
    )
}

fn hdmi_harness(state: ReceiverState, hdmi_read: HdmiRead) -> Harness<'static, Fixture> {
    harness_on(Text::TabSignal, vec![hdmi_device(state, hdmi_read)], WIDE)
}

const HDCP_OF_BLU_RAY: &str = "HDCP (Blu-ray)";

#[test]
fn hdmi_the_card_shows_the_tv_raster() {
    let harness = hdmi_harness(hdmi_state(), hdmi_read_offered());
    assert!(harness.query_by_label(english(Text::HdmiCard)).is_some());
    assert!(harness.query_by_label("TV on HDMI 1 supports").is_some());
    assert!(harness.query_by_label("TV on HDMI 2 supports").is_none());
    for chip in [
        "HDR10",
        "Dolby Vision",
        "HLG",
        "eARC",
        "ALLM",
        "VRR",
        "40Gbps",
    ] {
        assert!(harness.query_by_label(chip).is_some(), "{chip}");
    }
    for row in [
        "4K: 24, 25, 30, 50, 60, 100 AB, 120 AB Hz",
        "1080p: 24, 25, 30, 50, 60, 100, 120 Hz",
        "1080i: 50, 60 Hz",
        "720p: 50, 60 Hz",
        "576i/p: 50 Hz",
        "480p: 60 Hz",
    ] {
        assert!(harness.query_by_label(row).is_some(), "{row}");
    }
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        RECEIVER_TABS_STATE,
    )
    .expect("write");
    let devices = vec![hdmi_device(hdmi_state(), hdmi_read_offered())];
    let mut german = harness_in(devices, Language::German, WIDE, folder.path());
    german
        .get_by_role_and_label(Role::Tab, tr(Language::German, Text::TabSignal))
        .click();
    german.run_steps(SETTLE_FRAMES);
    assert!(
        german
            .query_by_label("Fernseher an HDMI 1 unterstützt")
            .is_some()
    );
}

#[test]
fn hdmi_two_tvs_show_two_blocks() {
    let mut state = hdmi_state();
    state
        .hdmi
        .televisions
        .insert(HdmiOutput::Two, hdmi_television());
    let harness = hdmi_harness(state, hdmi_read_offered());
    assert!(harness.query_by_label("TV on HDMI 1 supports").is_some());
    assert!(harness.query_by_label("TV on HDMI 2 supports").is_some());
}

#[test]
fn hdmi_no_tv_says_so() {
    let mut state = hdmi_state();
    state.hdmi.televisions.insert(
        HdmiOutput::One,
        HdmiTelevision {
            connected: Some(false),
            ..HdmiTelevision::default()
        },
    );
    let harness = hdmi_harness(state, hdmi_read_offered());
    assert!(
        harness
            .query_by_label(english(Text::NoTelevision))
            .is_some()
    );
    assert!(harness.query_by_label("TV on HDMI 1 supports").is_none());
}

#[test]
fn hdmi_an_unknown_value_shows_as_text() {
    let mut state = hdmi_state();
    let mut television = hdmi_television();
    television.unread = vec!["8K maybe".to_owned()];
    state.hdmi.televisions.insert(HdmiOutput::One, television);
    let harness = hdmi_harness(state, hdmi_read_offered());
    assert!(harness.query_by_label("8K maybe").is_some());
    assert!(
        harness
            .query_by_label("4K: 24, 25, 30, 50, 60, 100 AB, 120 AB Hz")
            .is_some()
    );
}

#[test]
fn hdmi_nothing_read_shows_dashes() {
    let mut state = hdmi_state();
    state.hdmi = HdmiState::default();
    let harness = hdmi_harness(state, HdmiRead::default());
    assert!(reads_as_row(&harness, english(Text::Television), "–"));
    assert!(reads_as_row(&harness, english(Text::ColourSpace), "–"));
    assert!(harness.query_by_label_contains("Last read at").is_none());
}

#[test]
fn hdmi_not_offered_shows_only_the_settings() {
    let mut state = hdmi_state();
    state.hdmi = HdmiState::default();
    let not_offered = HdmiRead {
        offered: HdmiOffered::NotOffered,
        failed: false,
        read_at: None,
    };
    let harness = hdmi_harness(state, not_offered);
    assert!(harness.query_by_label(english(Text::Television)).is_none());
    assert!(harness.query_by_label(english(Text::ColourSpace)).is_none());
    assert!(harness.query_by_label(HDCP_OF_BLU_RAY).is_some());
    assert!(harness.query_by_label("4K/8K format (Blu-ray)").is_some());
}

#[test]
fn hdmi_signal_rows_show_input_and_output() {
    let harness = hdmi_harness(hdmi_state(), hdmi_read_offered());
    assert!(reads_as_row(
        &harness,
        english(Text::ColourSpace),
        "– → RGB"
    ));
    assert!(reads_as_row(
        &harness,
        english(Text::ColourDepth),
        "– → 8 bits"
    ));
    assert!(harness.query_by_label(english(Text::Colorimetry)).is_none());

    let mut state = hdmi_state();
    state.hdmi.signal.colour_space.input = Some(ColourSpace::Other(7));
    state.hdmi.signal.colorimetry = InOut {
        input: Some(Colorimetry::Bt2020),
        output: Some(Colorimetry::Bt2020),
    };
    let harness = hdmi_harness(state, hdmi_read_offered());
    assert!(reads_as_row(
        &harness,
        english(Text::ColourSpace),
        "code 7 → RGB"
    ));
    assert!(reads_as_row(
        &harness,
        english(Text::Colorimetry),
        "BT.2020 → BT.2020"
    ));
}

#[test]
fn hdmi_tv_audio_rows_are_read_only() {
    let mut state = hdmi_state();
    state.main.source = Some(Source::from_token("TV"));
    let harness = hdmi_harness(state, hdmi_read_offered());
    assert!(reads_as_row(&harness, "HDCP (TV Audio)", "Auto"));
    assert!(reads_as_row(
        &harness,
        "4K/8K format (TV Audio)",
        "Enhanced"
    ));
    assert!(!has_combo_in_row(&harness, "HDCP (TV Audio)"));
}

#[test]
fn hdmi_tuner_has_no_hdmi_rows() {
    let mut state = hdmi_state();
    state.main.source = Some(Source::from_token("TUNER"));
    let harness = hdmi_harness(state, hdmi_read_offered());
    assert!(harness.query_by_label_contains("HDCP").is_none());
    assert!(harness.query_by_label("TV on HDMI 1 supports").is_some());
}

#[test]
fn hdmi_confirmation_sends_the_held_source() {
    let mut harness = hdmi_harness(hdmi_state(), hdmi_read_offered());
    let question = "Change HDCP of Blu-ray to 1.4? The picture can go black. To undo, pick the \
                    old value again.";
    let change = english(Text::ChangeHdmiSetting);

    pick_in_row(&mut harness, HDCP_OF_BLU_RAY, "1.4");
    assert!(harness.query_by_label(question).is_some());
    assert!(harness.state().actions.is_empty());
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(question).is_none());
    assert!(harness.state().actions.is_empty());

    pick_in_row(&mut harness, HDCP_OF_BLU_RAY, "1.4");
    harness.state_mut().devices[0].state.main.source = Some(Source::from_token("MPLAY"));
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(question).is_some());
    harness.get_by_role_and_label(Role::Button, change).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        harness.state().actions,
        vec![(
            LIVING_ROOM.to_owned(),
            Action::SetHdcp {
                source: KnownSource::BluRay,
                setting: HdcpSetting::Hdcp14,
            }
        )]
    );

    harness.state_mut().devices[0].state.main.source = Some(Source::from_token("BD"));
    harness.state_mut().actions.clear();
    harness.run_steps(SETTLE_FRAMES);
    pick_in_row(&mut harness, HDCP_OF_BLU_RAY, "Auto");
    assert!(harness.query_by_label_contains("Change HDCP").is_none());
    assert!(harness.state().actions.is_empty());
}

#[test]
fn hdmi_text_labels_name_the_chip_groups() {
    let text_state = format!("{RECEIVER_TABS_STATE}\n[appearance]\nlabels = \"text\"\n");
    let devices = vec![hdmi_device(hdmi_state(), hdmi_read_offered())];
    let mut words = harness_with_state_for(devices, &text_state);
    open_tab(&mut words, Text::TabSignal);
    let features = words.get_by_label(english(Text::TelevisionFeatures)).rect();
    let earc = words.get_by_label("eARC").rect();
    assert!(features.left() < earc.left() || features.bottom() <= earc.top());
    assert_eq!(words.query_all_by_label("HDR").count(), 2);

    let symbols = hdmi_harness(hdmi_state(), hdmi_read_offered());
    assert!(
        symbols
            .query_by_label(english(Text::TelevisionFeatures))
            .is_none()
    );
}

#[test]
fn hdmi_stale_values_are_dimmed_with_a_line() {
    let failed = HdmiRead {
        offered: HdmiOffered::Offered,
        failed: true,
        read_at: Some(std::time::SystemTime::now()),
    };
    let harness = hdmi_harness(hdmi_state(), failed);
    assert!(harness.query_by_label_contains("Last read at").is_some());
    let fresh = hdmi_harness(hdmi_state(), hdmi_read_offered());
    assert!(fresh.query_by_label_contains("Last read at").is_none());
}

#[test]
fn hdmi_the_card_fits_the_smallest_window() {
    const LONG_NAME: &str = "Blu-ray Player X";
    for language in [Language::English, Language::German] {
        let mut state = hdmi_state();
        state.sources.get_mut("BD").unwrap().name = Some(LONG_NAME.to_owned());
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(
            folder.path().join("denon-desktop.state.toml"),
            RECEIVER_TABS_STATE,
        )
        .expect("write");
        let devices = vec![hdmi_device(state, hdmi_read_offered())];
        let mut harness = harness_in(devices, language, SMALLEST_WINDOW, folder.path());
        let text = |text: Text| tr(language, text);
        harness
            .get_by_role_and_label(Role::Tab, text(Text::TabSignal))
            .click();
        harness.run_steps(SETTLE_FRAMES);
        let hdcp = format!("{} ({LONG_NAME})", text(Text::HdcpLabel));
        let format = format!("{} ({LONG_NAME})", text(Text::SignalFormatLabel));
        let heading = denon_desktop::text::television_on_output(language, 1);
        let labels = [
            heading.as_str(),
            "4K: 24, 25, 30, 50, 60, 100 AB, 120 AB Hz",
            "480p: 60 Hz",
            text(Text::ColourSpace),
            hdcp.as_str(),
            format.as_str(),
        ];
        for label in labels {
            harness.get_by_label(label).scroll_to_me();
            harness.run_steps(SETTLE_FRAMES);
            let rect = harness.get_by_label(label).rect();
            let inside = rect.left() >= 0.0
                && rect.right() <= SMALLEST_WINDOW.x
                && rect.top() >= 0.0
                && rect.bottom() <= SMALLEST_WINDOW.y;
            assert!(inside, "{language:?}: {label} is at {rect:?}");
        }
    }
}

#[test]
fn hdmi_the_card_reports_being_drawn() {
    let mut harness = hdmi_harness(hdmi_state(), hdmi_read_offered());
    assert_eq!(
        harness.state_mut().dashboard.take_hdmi_card_drawn(),
        Some(LIVING_ROOM.to_owned())
    );
    open_tab(&mut harness, Text::TabListen);
    harness.state_mut().dashboard.take_hdmi_card_drawn();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(harness.state_mut().dashboard.take_hdmi_card_drawn(), None);

    open_tab(&mut harness, Text::TabSignal);
    hide(&mut harness, &CustomKey::Section(SectionId::Hdmi));
    harness.state_mut().dashboard.take_hdmi_card_drawn();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(harness.state_mut().dashboard.take_hdmi_card_drawn(), None);

    let not_offered = HdmiRead {
        offered: HdmiOffered::NotOffered,
        failed: false,
        read_at: None,
    };
    let mut settings_only = hdmi_harness(hdmi_state(), not_offered);
    assert_eq!(
        settings_only.state_mut().dashboard.take_hdmi_card_drawn(),
        Some(LIVING_ROOM.to_owned())
    );

    let home = "start_tab = \"home\"\n\n[customisations.Test]\ncollected = [\"section.hdmi\"]\n";
    let devices = vec![hdmi_device(hdmi_state(), hdmi_read_offered())];
    let mut on_home = harness_with_state_for(devices, home);
    assert!(on_home.query_by_label("TV on HDMI 1 supports").is_some());
    assert_eq!(
        on_home.state_mut().dashboard.take_hdmi_card_drawn(),
        Some(LIVING_ROOM.to_owned())
    );
}

#[test]
fn hdmi_hiding_the_card_and_its_items() {
    let mut harness = hdmi_harness(hdmi_state(), hdmi_read_offered());
    hide(
        &mut harness,
        &CustomKey::Item(ItemId::HdmiSignal(HdmiSignalRow::ColourSpace)),
    );
    assert!(harness.query_by_label(english(Text::ColourSpace)).is_none());
    assert!(harness.query_by_label(english(Text::ColourDepth)).is_some());
    hide(
        &mut harness,
        &CustomKey::Item(ItemId::HdmiSetting(HdmiSettingKind::Hdcp)),
    );
    assert!(harness.query_by_label(HDCP_OF_BLU_RAY).is_none());
    assert!(harness.query_by_label("4K/8K format (Blu-ray)").is_some());
    hide(&mut harness, &CustomKey::Section(SectionId::Hdmi));
    assert!(harness.query_by_label("TV on HDMI 1 supports").is_none());
    assert!(harness.query_by_label("4K/8K format (Blu-ray)").is_none());
}

/// A chip that did not fit the line broke inside its frame, one letter per line ("VR" / "R").
#[test]
fn hdmi_chips_break_between_not_inside() {
    for size in [WIDE, SMALLEST_WINDOW] {
        let mut harness = harness_on(
            Text::TabSignal,
            vec![hdmi_device(hdmi_state(), hdmi_read_offered())],
            size,
        );
        harness.get_by_label("40Gbps").scroll_to_me();
        harness.run_steps(SETTLE_FRAMES);
        let line = harness.get_by_label("HDR10").rect().height();
        for chip in ["VRR", "ALLM", "40Gbps"] {
            let height = harness.get_by_label(chip).rect().height();
            assert!(
                height <= line + SAME_LINE,
                "{size:?}: {chip} is {height} high"
            );
        }
    }
}

/// With words as labels the chips followed their group word right to left, HLG first.
#[test]
fn hdmi_text_label_chips_keep_their_order() {
    let text_state = format!("{RECEIVER_TABS_STATE}\n[appearance]\nlabels = \"text\"\n");
    let devices = vec![hdmi_device(hdmi_state(), hdmi_read_offered())];
    let mut harness = harness_with_state_for(devices, &text_state);
    open_tab(&mut harness, Text::TabSignal);
    let left = |label: &str| harness.get_by_label(label).rect().left();
    assert!(left("HDR10") < left("Dolby Vision"));
    assert!(left("Dolby Vision") < left("HLG"));
    assert!(left("eARC") < left("ALLM"));
}

/// Files `action` as the receiver confirmed it, at `now`; the test sets the value the receiver
/// reports after it.
fn confirmed_change(model: &mut DeviceModel, action: &Action, now: f64) -> u64 {
    let outcome = model.submit(action, Origin::Click, now, CLOCK, false);
    let Outcome::Send(_, request) = outcome else {
        panic!("{action:?} is sent, not {outcome:?}");
    };
    model.on_result(request, Ok(()));
    model.history().entries().next().expect("an entry").id
}

fn main_volume(decibels: f32) -> Action {
    Action::SetVolume {
        zone: Zone::Main,
        decibels,
    }
}

fn main_mute(muted: bool) -> Action {
    Action::Mute {
        zone: Zone::Main,
        muted,
    }
}

/// The living room turned from -30 to -20 dB, then muted.
fn with_two_changes() -> DeviceModel {
    let mut model = living_room();
    confirmed_change(&mut model, &main_volume(-20.0), 0.0);
    model.state.main.volume = Some(volume(-20.0));
    confirmed_change(&mut model, &main_mute(true), 0.0);
    model.state.main.muted = Some(true);
    model
}

fn history_rows(harness: &Harness<'_, Fixture>, language: Language) -> Vec<HistoryRow> {
    let scale = harness.state().dashboard.view.appearance.volume_scale;
    let model = &harness.state().devices[0];
    model.history().rows(language, scale, model)
}

fn open_history(harness: &mut Harness<'_, Fixture>) {
    harness
        .get_by_role_and_label(Role::Button, english(Text::History))
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

fn undo_buttons(harness: &Harness<'_, Fixture>) -> usize {
    harness
        .query_all_by_role_and_label(Role::Button, english(Text::Undo))
        .count()
}

/// Clicks the undo button of the `position`th row that has one, newest first.
fn click_undo(harness: &mut Harness<'_, Fixture>, position: usize) {
    harness
        .get_all_by_role_and_label(Role::Button, english(Text::Undo))
        .nth(position)
        .expect("an undo button")
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

fn press_ctrl_z(harness: &mut Harness<'_, Fixture>) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run_steps(SETTLE_FRAMES);
}

/// The device whose Inputs read ended since the last call; the harness already let its model
/// forget the read, as the app does.
fn take_input_setup_close(harness: &mut Harness<'_, Fixture>) -> Option<String> {
    std::mem::take(&mut harness.state_mut().input_setups_closed).pop()
}

/// The same for the speaker setup read.
fn take_speaker_setup_close(harness: &mut Harness<'_, Fixture>) -> Option<String> {
    std::mem::take(&mut harness.state_mut().speaker_setups_closed).pop()
}

fn sent_undos(harness: &Harness<'_, Fixture>) -> Vec<(String, Vec<Action>)> {
    harness
        .state()
        .undos
        .iter()
        .map(|(device, actions, _)| (device.clone(), actions.clone()))
        .collect()
}

fn entry_undone(harness: &Harness<'_, Fixture>, entry: u64) -> bool {
    let model = &harness.state().devices[0];
    model.history().entry(entry).expect("the entry").undone
}

#[test]
fn history_lists_the_changes_newest_first() {
    let mut harness = harness(vec![with_two_changes()], WIDE);
    open_history(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::HistoryTitle))
            .is_some()
    );
    let rows = history_rows(&harness, Language::English);
    assert_eq!(rows.len(), 2);
    let top = |text: &str| harness.get_by_label(text).rect().top();
    assert!(top(&rows[0].label) < top(&rows[1].label), "{rows:?}");
    for row in &rows {
        assert!(harness.query_by_label(&row.values).is_some(), "{row:?}");
        assert!(
            harness.query_all_by_label(&row.time).count() >= 1,
            "{row:?}"
        );
    }
    assert_eq!(undo_buttons(&harness), 2);
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::HistoryTitle))
            .is_none()
    );
}

#[test]
fn history_without_changes_says_so() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_history(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::HistoryEmpty))
            .is_some()
    );
}

#[test]
fn history_undo_sends_the_value_before() {
    let mut model = living_room();
    let entry = confirmed_change(&mut model, &main_volume(-20.0), 0.0);
    model.state.main.volume = Some(volume(-20.0));
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![main_volume(-30.0)])]
    );
    assert!(entry_undone(&harness, entry));
    assert_eq!(undo_buttons(&harness), 0, "taken back once");
    assert!(harness.state().actions.is_empty(), "no click of its own");
}

fn identified_state(mac: &str, decibels: f32) -> ReceiverState {
    let mut state = playing_state();
    state.identity = Some(Identity {
        model: "AVC-X3800H".to_owned(),
        mac: Some(mac.to_owned()),
        serial: None,
        firmware: BTreeMap::new(),
    });
    state.main.volume = Some(volume(decibels));
    state
}

/// The question about an undo stayed open after another receiver answered at the address and
/// the history was cleared; confirming it set the first receiver's value on the second.
#[test]
fn an_undo_question_closes_when_another_receiver_answers() {
    const RECEIVER_MAC: &str = "0005CD000001";
    const OTHER_MAC: &str = "0005CD000002";
    let mut model = device(LIVING_ROOM, 2, true, identified_state(RECEIVER_MAC, -30.0));
    confirmed_change(&mut model, &main_volume(-20.0), 0.0);
    model.state.main.volume = Some(volume(-25.0));
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    let asked = |harness: &Harness<'_, Fixture>| {
        harness
            .query_by_label_contains(english(Text::HistoryChangedSince))
            .is_some()
    };
    assert!(asked(&harness));

    let other_receiver = Snapshot {
        connection: ConnectionState::Online,
        state: identified_state(OTHER_MAC, -25.0),
        capabilities: Some(capabilities(2, true)),
        speaker_map_expected: false,
        details_expected: false,
        hdmi_read: Default::default(),
        dirac_slot_awaited: false,
    };
    harness.state_mut().devices[0].apply(&Event::StateReset, || other_receiver);
    harness.run_steps(SETTLE_FRAMES);

    assert!(!asked(&harness));
    assert!(sent_undos(&harness).is_empty());
}

#[test]
fn history_a_value_changed_since_asks_first() {
    let mut model = living_room();
    let entry = confirmed_change(&mut model, &main_volume(-20.0), 0.0);
    model.state.main.volume = Some(volume(-25.0));
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    let asked = |harness: &Harness<'_, Fixture>| {
        harness
            .query_by_label_contains(english(Text::HistoryChangedSince))
            .is_some()
    };

    click_undo(&mut harness, 0);
    assert!(asked(&harness));
    assert!(sent_undos(&harness).is_empty());
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!asked(&harness));
    assert!(sent_undos(&harness).is_empty(), "Cancel writes nothing");
    assert!(!entry_undone(&harness, entry));

    click_undo(&mut harness, 0);
    harness
        .get_by_label(english(Text::HistoryUndoAnyway))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!asked(&harness));
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![main_volume(-30.0)])]
    );
}

#[test]
fn history_ctrl_z_takes_back_the_newest() {
    let mut harness = harness(vec![with_two_changes()], WIDE);
    press_ctrl_z(&mut harness);
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![main_mute(false)])]
    );
    press_ctrl_z(&mut harness);
    assert_eq!(
        sent_undos(&harness),
        vec![
            (LIVING_ROOM.to_owned(), vec![main_mute(false)]),
            (LIVING_ROOM.to_owned(), vec![main_volume(-30.0)]),
        ],
        "a second Ctrl+Z goes further back"
    );
}

#[test]
fn history_ctrl_shift_z_and_ctrl_alt_z_do_not_undo() {
    for extra in [Modifiers::SHIFT, Modifiers::ALT] {
        let mut harness = harness(vec![with_two_changes()], WIDE);
        harness.key_press_modifiers(Modifiers::COMMAND | extra, Key::Z);
        harness.run_steps(SETTLE_FRAMES);
        assert!(sent_undos(&harness).is_empty(), "{extra:?}");
        press_ctrl_z(&mut harness);
        assert_eq!(sent_undos(&harness).len(), 1, "{extra:?}");
    }
}

/// Ctrl+Z takes back nothing while a text field has the focus, a question or dialog is open, or
/// the Inputs or speaker setup window holds a draft that would go stale under it.
#[test]
fn history_ctrl_z_is_ignored_while_typing_or_asking() {
    type Setup = fn(&mut Harness<'_, Fixture>);
    type Case = (&'static str, fn() -> DeviceModel, Setup);
    let with_preset = || {
        let mut model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
        confirmed_change(&mut model, &main_mute(true), 0.0);
        model.state.main.muted = Some(true);
        model
    };
    let with_library = || {
        let mut model = with_two_changes();
        model.sources = Some(read_level(tunein(), Vec::new(), 0));
        model
    };
    let with_inputs_and_change = || {
        let mut model = with_inputs(true);
        confirmed_change(&mut model, &main_mute(true), 0.0);
        model.state.main.muted = Some(true);
        model
    };
    let with_changed_volume = || {
        let mut model = with_two_changes();
        model.state.main.volume = Some(volume(-25.0));
        model
    };
    let with_equalizer = || {
        let mut model = equalizer_model(playing_state());
        confirmed_change(&mut model, &main_mute(true), 0.0);
        model.state.main.muted = Some(true);
        model
    };
    let with_hdmi_window = || {
        let mut model = with_hdmi_diagnostics();
        confirmed_change(&mut model, &main_mute(true), 0.0);
        model.state.main.muted = Some(true);
        model
    };
    let cases: [Case; 12] = [
        ("HDMI diagnostics", with_hdmi_window, |harness| {
            open_tab(harness, Text::TabSignal);
            let open = english(Text::HdmiDiagnosticsOpen);
            harness.get_by_label(open).scroll_to_me();
            harness.run_steps(SCROLL_FRAMES);
            click_button(harness, open);
        }),
        ("typing", with_two_changes, |harness| {
            start_customising(harness);
            harness.get_by_label(english(Text::Search)).click();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("power-off question", with_two_changes, |harness| {
            harness.get_by_label(english(Text::DeviceMenu)).click();
            harness.run_steps(SETTLE_FRAMES);
            harness
                .get_by_label(english(Text::SwitchReceiverOff))
                .click();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("held confirmation", with_preset, |harness| {
            open_tab(harness, Text::TabDevice);
            pick_in_row(
                harness,
                english(Text::SpeakerPreset),
                english(Text::OutputSecond),
            );
        }),
        ("undo question", with_changed_volume, |harness| {
            open_history(harness);
            click_undo(harness, 1);
        }),
        ("customise default question", with_two_changes, |harness| {
            start_customising(harness);
            harness
                .get_by_label(english(Text::CustomiseDefault))
                .click();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("settings dialog", with_two_changes, |harness| {
            harness.get_by_label(english(Text::Settings)).click();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("device dialog", with_two_changes, |harness| {
            harness.state_mut().dashboard.set_app_dialog_open(true);
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("the library's search field", with_library, |harness| {
            harness.get_by_label(english(Text::Library)).click();
            harness.run_steps(SETTLE_FRAMES);
            harness.get_by_role(Role::TextInput).click();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("inputs window", with_inputs_and_change, |harness| {
            open_inputs(harness);
        }),
        ("speaker setup window", with_two_changes, |harness| {
            open_speaker_setup(harness);
        }),
        ("graphic EQ window", with_equalizer, |harness| {
            open_tab(harness, Text::TabSound);
            open_graphic_eq(harness);
        }),
    ];
    for (case, model, setup) in cases {
        let mut harness = harness(vec![model()], WIDE);
        setup(&mut harness);
        press_ctrl_z(&mut harness);
        assert!(sent_undos(&harness).is_empty(), "{case}");
    }
    // The same key with nothing open does take back, and beside the library window.
    for library in [false, true] {
        let mut harness = harness(vec![with_library()], WIDE);
        if library {
            harness.get_by_label(english(Text::Library)).click();
            harness.run_steps(SETTLE_FRAMES);
        }
        press_ctrl_z(&mut harness);
        assert_eq!(sent_undos(&harness).len(), 1, "library open: {library}");
    }
}

#[test]
fn history_not_reversible_rows_have_no_button() {
    let mut model = living_room();
    confirmed_change(&mut model, &Action::QuickSelect(2), 0.0);
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    let rows = history_rows(&harness, Language::English);
    let Err(reason) = &rows[0].undo else {
        panic!("not reversible: {rows:?}");
    };
    assert!(harness.query_by_label(reason).is_some());
    assert_eq!(undo_buttons(&harness), 0);
    press_ctrl_z(&mut harness);
    assert!(sent_undos(&harness).is_empty(), "Ctrl+Z skips it");
}

/// Ctrl+Z after leaving the X3600H's `GAME` source, which no command can select again, took
/// back the older mute instead of saying why the source change stays.
#[test]
fn ctrl_z_after_leaving_a_read_only_source_explains_instead_of_undoing_the_mute() {
    let mut model = living_room();
    model.state.main.muted = Some(false);
    let mute = confirmed_change(&mut model, &main_mute(true), 0.0);
    model.state.main.muted = Some(true);
    model.state.main.source = Some(Source::from_token("GAME"));
    confirmed_change(&mut model, &Action::Source("BD".to_owned()), 5.0);
    model.state.main.source = Some(Source::from_token("BD"));
    let mut harness = harness(vec![model], WIDE);

    press_ctrl_z(&mut harness);

    assert!(
        sent_undos(&harness).is_empty(),
        "{:?}",
        sent_undos(&harness)
    );
    let blocked = Notice::UndoBlocked(Text::HistoryReasonReadOnlyValue);
    assert_eq!(
        harness.state_mut().dashboard.take_undo_notice(),
        Some((LIVING_ROOM.to_owned(), blocked))
    );
    assert!(
        !entry_undone(&harness, mute),
        "the mute stays in the history"
    );
}

#[test]
fn history_unknown_before_has_no_button() {
    let mut model = living_room();
    model.state.main.muted = None;
    confirmed_change(&mut model, &main_mute(true), 0.0);
    model.state.main.muted = Some(true);
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::HistoryReasonUnknown))
            .is_some()
    );
    assert_eq!(undo_buttons(&harness), 0);
}

/// The living room switched from speaker preset 1 to 2.
fn with_preset_switched() -> (DeviceModel, u64) {
    let one = DeviceDetail::SpeakerPreset(SpeakerPreset::One);
    let two = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
    let mut model = with_device_detail(one);
    let entry = confirmed_change(&mut model, &Action::SetDeviceDetail(two), 0.0);
    model.state.device.details.insert(two.kind(), two);
    (model, entry)
}

#[test]
fn history_undo_of_a_preset_asks_the_preset_question() {
    let (model, entry) = with_preset_switched();
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    let question = english(Text::ConfirmSpeakerPreset);
    assert!(harness.query_by_label(question).is_some());
    assert!(sent_undos(&harness).is_empty());
    harness.get_by_label(english(Text::LoadPreset)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(question).is_none());
    let back = Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![back])]
    );
    assert!(entry_undone(&harness, entry));
    assert!(harness.state().actions.is_empty());
}

/// Another control set Blu-ray's HDCP to a third value while the HDMI question was open: the
/// undo went out on "Change" without the compare every other undo gets before it is sent.
#[test]
fn history_undo_of_hdcp_changed_while_its_question_was_open_is_held() {
    let mut model = hdmi_device(hdmi_state(), hdmi_read_offered());
    let to_14 = Action::SetHdcp {
        source: KnownSource::BluRay,
        setting: HdcpSetting::Hdcp14,
    };
    confirmed_change(&mut model, &to_14, 0.0);
    let blu_ray = model.state.sources.get_mut("BD").expect("Blu-ray");
    blu_ray.hdcp = Some(HdcpSetting::Hdcp14);
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    let elsewhere = HdcpSetting::Other("2.3".to_owned());
    let model = &mut harness.state_mut().devices[0];
    model.state.sources.get_mut("BD").expect("Blu-ray").hdcp = Some(elsewhere);
    harness
        .get_by_role_and_label(Role::Button, english(Text::ChangeHdmiSetting))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let outcomes: Vec<_> = harness
        .state()
        .undos
        .iter()
        .map(|(_, _, outcome)| outcome.clone())
        .collect();
    assert_eq!(outcomes, vec![None], "held, nothing sent");
}

#[test]
fn history_undo_of_hdcp_asks_the_hdmi_question() {
    let mut model = hdmi_device(hdmi_state(), hdmi_read_offered());
    let to_14 = Action::SetHdcp {
        source: KnownSource::BluRay,
        setting: HdcpSetting::Hdcp14,
    };
    confirmed_change(&mut model, &to_14, 0.0);
    let blu_ray = model.state.sources.get_mut("BD").expect("Blu-ray");
    blu_ray.hdcp = Some(HdcpSetting::Hdcp14);
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    let question = "Change HDCP of Blu-ray to Auto? The picture can go black. To undo, pick the \
                    old value again.";
    assert!(harness.query_by_label(question).is_some());
    assert!(sent_undos(&harness).is_empty());
    harness
        .get_by_role_and_label(Role::Button, english(Text::ChangeHdmiSetting))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let back = Action::SetHdcp {
        source: KnownSource::BluRay,
        setting: HdcpSetting::Auto,
    };
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![back])]
    );
}

/// The receiver was in standby and the user switched it on.
fn with_receiver_switched_on() -> DeviceModel {
    let mut model = living_room();
    model.state.system_power = Some(false);
    confirmed_change(&mut model, &Action::SystemPower { on: true }, 0.0);
    model.state.system_power = Some(true);
    model
}

/// The header button asks before the receiver goes to standby; the history's undo of the
/// switch-on went to standby without that question.
#[test]
fn history_undo_of_a_switch_on_asks_before_standby() {
    let mut harness = harness(vec![with_receiver_switched_on()], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    let question = english(Text::ConfirmSwitchReceiverOff);
    assert!(harness.query_by_label(question).is_some());
    assert!(sent_undos(&harness).is_empty());
    harness.get_by_label(english(Text::SwitchOff)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(question).is_none());
    assert_eq!(
        sent_undos(&harness),
        vec![(
            LIVING_ROOM.to_owned(),
            vec![Action::SystemPower { on: false }]
        )]
    );
}

#[test]
fn history_cancelling_the_standby_question_keeps_the_entry_open() {
    let mut harness = harness(vec![with_receiver_switched_on()], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty());
    assert_eq!(undo_buttons(&harness), 1, "it can still be undone");
}

#[test]
fn history_cancelling_the_preset_question_keeps_the_entry_open() {
    let (model, entry) = with_preset_switched();
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::ConfirmSpeakerPreset))
            .is_none()
    );
    assert!(sent_undos(&harness).is_empty());
    assert!(!entry_undone(&harness, entry));
    assert_eq!(undo_buttons(&harness), 1, "it can still be undone");
}

#[test]
fn history_undo_to_a_loud_volume_is_refused_without_allow_loud() {
    let mut state = playing_state();
    state.main.volume = Some(volume(5.0));
    let mut model = device(LIVING_ROOM, 2, true, state);
    let entry = confirmed_change(&mut model, &main_volume(-10.0), 0.0);
    model.state.main.volume = Some(volume(-10.0));
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    let undos = &harness.state().undos;
    assert_eq!(undos.len(), 1);
    assert_eq!(undos[0].1, vec![main_volume(5.0)]);
    assert_eq!(undos[0].2, Some(Outcome::Refused));
    assert!(!entry_undone(&harness, entry));
    assert_eq!(undo_buttons(&harness), 1, "still open");
}

/// The window itself: while the Inputs or speaker setup window holds a draft, the undo buttons
/// of setup entries are off.
#[test]
fn history_undo_is_disabled_while_the_inputs_window_is_open() {
    let model = with_unread_source_change();
    let rows = model
        .history()
        .rows(Language::English, Default::default(), &model);
    for setup_window_open in [true, false] {
        let enabled = !setup_window_open;
        let rows = rows.clone();
        let mut window = Harness::builder().with_size(WIDE).build_ui_state(
            move |ui, answers: &mut Vec<HistoryAnswer>| {
                if !testing::ready(ui) {
                    return;
                }
                answers.push(history::show(
                    ui.ctx(),
                    Language::English,
                    &rows,
                    setup_window_open,
                ));
            },
            Vec::new(),
        );
        window.run_steps(SETTLE_FRAMES);
        let button = window.get_by_role_and_label(Role::Button, english(Text::Undo));
        assert_eq!(button.accesskit_node().is_disabled(), !enabled);
        if enabled {
            continue;
        }
        button.hover();
        window.run_steps(SETTLE_FRAMES);
        window
            .get_by_role_and_label(Role::Button, english(Text::Undo))
            .click();
        window.run_steps(SETTLE_FRAMES);
        assert!(
            window
                .state()
                .iter()
                .all(|answer| !matches!(answer, HistoryAnswer::Undo(_))),
            "a disabled button undoes nothing"
        );
    }
}

/// An open setup window holds a draft only the entries that read a setup would make stale; the
/// others stay open, and the blocked one says what to close.
#[test]
fn history_undo_of_a_setup_entry_says_to_close_the_setup_window() {
    let mut model = with_unread_source_change();
    confirmed_change(&mut model, &main_mute(true), 0.0);
    model.state.main.muted = Some(true);
    let rows = model
        .history()
        .rows(Language::English, Default::default(), &model);
    let setup_window_open = true;
    let mut window = Harness::builder().with_size(WIDE).build_ui_state(
        move |ui, answers: &mut Vec<HistoryAnswer>| {
            if !testing::ready(ui) {
                return;
            }
            let answer = history::show(ui.ctx(), Language::English, &rows, setup_window_open);
            answers.push(answer);
        },
        Vec::new(),
    );
    window.run_steps(SETTLE_FRAMES);
    let disabled: Vec<bool> = window
        .get_all_by_role_and_label(Role::Button, english(Text::Undo))
        .map(|button| button.accesskit_node().is_disabled())
        .collect();
    assert_eq!(disabled, vec![false, true], "mute stays open, source setup");
    window
        .get_all_by_role_and_label(Role::Button, english(Text::Undo))
        .nth(1)
        .expect("the source entry's button")
        .hover();
    window.run_steps(SETTLE_FRAMES);
    assert!(
        window
            .query_by_label("Close the Inputs or speaker setup window first")
            .is_some()
    );
}

#[test]
fn history_button_moves_into_the_menu_when_the_header_is_full() {
    for language in [Language::English, Language::German] {
        let mut harness = smallest_header(language, "text");
        let history = tr(language, Text::History);
        assert!(harness.query_by_label(history).is_none(), "{language:?}");
        harness.get_by_label(tr(language, Text::DeviceMenu)).click();
        harness.run_steps(SETTLE_FRAMES);
        harness.get_by_label(history).click();
        harness.run_steps(SETTLE_FRAMES);
        let title = tr(language, Text::HistoryTitle);
        assert!(harness.query_by_label(title).is_some(), "{language:?}");
    }
}

/// Twenty entries, some with a long reason, in the smallest window: the list scrolls and the
/// buttons stay on screen.
#[test]
fn history_fits_the_smallest_window() {
    for language in [Language::English, Language::German] {
        let mut model = living_room();
        for index in 0..20_u8 {
            let now = f64::from(index);
            match index % 4 {
                0 => {
                    let decibels = -40.0 + f32::from(index);
                    confirmed_change(&mut model, &main_volume(decibels), now);
                    model.state.main.volume = Some(volume(decibels));
                }
                1 | 3 => {
                    let muted = index % 4 == 1;
                    confirmed_change(&mut model, &main_mute(muted), now);
                    model.state.main.muted = Some(muted);
                }
                _ => {
                    confirmed_change(&mut model, &Action::QuickSelect(2), now);
                }
            }
        }
        assert_eq!(model.history().entries().count(), 20);
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(
            folder.path().join("denon-desktop.state.toml"),
            RECEIVER_TABS_STATE,
        )
        .expect("write");
        let mut harness = harness_in(vec![model], language, SMALLEST_WINDOW, folder.path());
        let history = tr(language, Text::History);
        let in_header = harness
            .query_by_role_and_label(Role::Button, history)
            .is_some();
        if !in_header {
            harness.get_by_label(tr(language, Text::DeviceMenu)).click();
            harness.run_steps(SETTLE_FRAMES);
        }
        harness.get_by_role_and_label(Role::Button, history).click();
        harness.run_steps(SETTLE_FRAMES);
        let inside = |rect: Rect| {
            rect.left() >= 0.0
                && rect.top() >= 0.0
                && rect.right() <= SMALLEST_WINDOW.x
                && rect.bottom() <= SMALLEST_WINDOW.y
        };
        for text in [Text::HistoryTitle, Text::Close] {
            let rect = harness.get_by_label(tr(language, text)).rect();
            assert!(inside(rect), "{language:?} {text:?} at {rect:?}");
        }
        let undo = harness
            .get_all_by_role_and_label(Role::Button, tr(language, Text::Undo))
            .next()
            .expect("an undo button")
            .rect();
        assert!(inside(undo), "{language:?}: undo at {undo:?}");
    }
}

/// One "Apply" in the Inputs window is one entry, once the app closed its batch.
#[test]
fn history_an_inputs_apply_is_one_entry() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_inputs(&mut harness);
    type_name(&mut harness, "AUX2", "Player");
    type_name(&mut harness, "CD", "Turntable");
    harness.state_mut().confirms = true;
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    let model = &harness.state().devices[0];
    let entries: Vec<_> = model.history().entries().collect();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].changes.len(), 2);
}

/// The living room with AUX2's level turned from 0 to 3 dB; the level is no longer known, as
/// after a reconnect, so taking it back reads the source setup first.
fn with_unread_source_change() -> DeviceModel {
    let mut model = with_inputs(true);
    let to_three = Action::SetSourceValue {
        source: KnownSource::Aux2,
        value: InputValue::Level(3),
    };
    confirmed_change(&mut model, &to_three, 0.0);
    model.state.sources.get_mut("AUX2").expect("AUX2").level = None;
    model
}

fn aux2_level(level: i8) -> Action {
    Action::SetSourceValue {
        source: KnownSource::Aux2,
        value: InputValue::Level(level),
    }
}

/// What the app does with the source setup read the dashboard asked for: starts it.
fn start_source_read(harness: &mut Harness<'_, Fixture>) -> u64 {
    let asked = harness
        .state_mut()
        .dashboard
        .take_input_setup_read_request();
    assert_eq!(asked, Some(LIVING_ROOM.to_owned()), "a read was asked for");
    harness.state_mut().devices[0].start_input_setup_read()
}

/// The receiver answers read `read` with AUX2 at `level`.
fn answer_source_read(harness: &mut Harness<'_, Fixture>, read: u64, level: i8) {
    let model = &mut harness.state_mut().devices[0];
    model.state.sources.get_mut("AUX2").expect("AUX2").level = Some(level);
    let answer = source_read(None);
    model.answer_input_setup_read(read, answer);
    harness.run_steps(SETTLE_FRAMES);
}

/// The undo waits for the read it asked for; a second Ctrl+Z meanwhile starts no second read,
/// and the entry goes back once.
#[test]
fn history_undo_of_a_source_value_reads_first() {
    let mut harness = harness(vec![with_unread_source_change()], WIDE);
    press_ctrl_z(&mut harness);
    let read = start_source_read(&mut harness);
    press_ctrl_z(&mut harness);
    let again = harness
        .state_mut()
        .dashboard
        .take_input_setup_read_request();
    assert_eq!(again, None, "no second read for the same undo");
    assert!(sent_undos(&harness).is_empty(), "nothing before the read");
    answer_source_read(&mut harness, read, 3);
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![aux2_level(0)])]
    );
}

/// While its read is under way the entry offers no second undo in the history.
#[test]
fn history_an_undo_waiting_for_its_read_has_no_button() {
    let mut harness = harness(vec![with_unread_source_change()], WIDE);
    open_history(&mut harness);
    assert_eq!(undo_buttons(&harness), 1);
    click_undo(&mut harness, 0);
    start_source_read(&mut harness);
    assert_eq!(undo_buttons(&harness), 0, "waiting for the read");
    assert!(
        harness
            .query_by_label(english(Text::HistoryUndoReading))
            .is_some()
    );
}

/// A restart of the connections replaces the models: an undo that waited for a read of the old
/// connection kept waiting, and its entry showed "Reading…" for good. Tested without the app,
/// where the unanswered read ends after real seconds and its question takes the next click.
#[test]
fn history_an_undo_waiting_for_its_read_ends_when_the_models_are_replaced() {
    let mut harness = harness(vec![with_unread_source_change()], WIDE);
    press_ctrl_z(&mut harness);
    start_source_read(&mut harness);

    let fixture = harness.state_mut();
    let history = fixture.devices[0].take_history();
    let mut replacement = with_inputs(true);
    replacement.continue_history(history);
    fixture.devices[0] = replacement;
    fixture.dashboard.forget_undos();

    open_history(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::HistoryUndoReading))
            .is_none()
    );
    assert_eq!(undo_buttons(&harness), 1);
}

/// The Inputs window opened while the undo's read was under way: the undo is dropped, also
/// once the window closed and a later read answered.
#[test]
fn history_undo_waiting_for_its_read_is_dropped_when_the_inputs_window_opens() {
    let mut harness = harness(vec![with_unread_source_change()], WIDE);
    press_ctrl_z(&mut harness);
    let undo_read = start_source_read(&mut harness);
    harness.get_by_label(english(Text::Inputs)).click();
    harness.step();
    let window_read = start_source_read(&mut harness);
    answer_source_read(&mut harness, undo_read, 3);
    answer_source_read(&mut harness, window_read, 3);
    assert!(sent_undos(&harness).is_empty(), "not under the open window");
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    let later = harness.state_mut().devices[0].start_input_setup_read();
    answer_source_read(&mut harness, later, 3);
    assert!(
        sent_undos(&harness).is_empty(),
        "dropped, not resumed later"
    );
}

/// A distance stepped in the speaker setup window keeps its unit in the history once the
/// window closed and its details were forgotten.
#[test]
fn history_keeps_the_distance_unit_after_the_speaker_setup_closed() {
    let mut harness = harness(vec![with_speaker_setup(Some(speaker_layout()))], WIDE);
    harness.state_mut().confirms = true;
    open_speaker_setup(&mut harness);
    click_in_row(
        &mut harness,
        &row_label(KnownChannel::FrontLeft, Text::SpeakerDistance),
        "+",
    );
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_speaker_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
    open_history(&mut harness);
    assert!(
        harness
            .query_by_label_contains("30.0 ms \u{2192} 30.1 ms")
            .is_some()
    );
}

/// The receiver confirms the action the last undo sent.
fn confirm_undo_sent(harness: &mut Harness<'_, Fixture>) {
    let (_, _, outcome) = harness.state().undos.last().expect("an undo");
    let request = outcome
        .as_ref()
        .and_then(Outcome::request)
        .expect("the undo went out");
    harness.state_mut().devices[0].on_result(request, Ok(()));
    harness.run_steps(SETTLE_FRAMES);
}

/// The undo's read was its own: once the undo ended nothing keeps the Inputs page read, or
/// every reconnect would read it again. Until then the undo compares its values against it.
#[test]
fn history_undo_of_a_source_value_does_not_leave_the_inputs_read_open() {
    let mut harness = harness(vec![with_unread_source_change()], WIDE);
    press_ctrl_z(&mut harness);
    let read = start_source_read(&mut harness);
    assert_eq!(take_input_setup_close(&mut harness), None);
    answer_source_read(&mut harness, read, 3);
    assert_eq!(sent_undos(&harness).len(), 1);
    assert_eq!(
        take_input_setup_close(&mut harness),
        None,
        "still under way"
    );
    confirm_undo_sent(&mut harness);
    assert_eq!(
        take_input_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
}

/// An Apply of two levels is one entry: after its read the undo sends the second level once the
/// first is confirmed, instead of holding it as changed since.
#[test]
fn history_undo_of_two_source_values_sends_both_after_one_read() {
    let mut model = with_inputs(true);
    for source in [KnownSource::Aux2, KnownSource::Cd] {
        let action = Action::SetSourceValue {
            source,
            value: InputValue::Level(3),
        };
        let request = model
            .submit(&action, Origin::Batch(1), 0.0, CLOCK, false)
            .request()
            .expect("sent");
        model
            .state
            .sources
            .get_mut(source.token())
            .expect("source")
            .level = Some(3);
        model.on_result(request, Ok(()));
    }
    model.close_history_batch(1);
    let mut harness = harness(vec![model], WIDE);
    press_ctrl_z(&mut harness);
    let read = start_source_read(&mut harness);
    answer_source_read(&mut harness, read, 3);
    let (_, actions, first) = harness.state_mut().undos.pop().expect("an undo");
    assert_eq!(actions.len(), 2);
    let first = first.and_then(|outcome| outcome.request()).expect("sent");
    let model = &mut harness.state_mut().devices[0];
    model.on_result(first, Ok(()));
    let next = model.next_undo(1.0, CLOCK, false);
    assert!(next.is_some(), "the second level goes back too");
    assert!(model.take_paused_undos().is_empty(), "nothing held");
}

/// The living room with the centre speaker's level turned from 0 to 1 dB; the speaker setup
/// is read only when its window opens, so taking it back reads it first.
fn with_unread_speaker_change() -> DeviceModel {
    let mut model = living_room();
    model.speaker_setup_details = Some(speaker_read(None));
    let centre = Channel::Known(KnownChannel::Center);
    let level = |decibels| ChannelLevel::from_decibels(decibels).expect("a level");
    let levels = &mut model.state.speaker_setup.levels;
    levels.insert(centre.clone(), level(0.0));
    let to_one = Action::SpeakerLevel {
        channel: KnownChannel::Center,
        decibels: 1.0,
    };
    confirmed_change(&mut model, &to_one, 0.0);
    model.speaker_setup_details = None;
    model.state.speaker_setup.levels.clear();
    model
}

/// What the app does with the speaker setup read the dashboard asked for: starts it.
fn start_speaker_read(harness: &mut Harness<'_, Fixture>) {
    let asked = harness
        .state_mut()
        .dashboard
        .take_speaker_setup_read_request();
    assert_eq!(asked, Some(LIVING_ROOM.to_owned()), "a read was asked for");
    harness.state_mut().devices[0].start_speaker_setup_read();
}

/// The receiver answers the speaker setup read with the centre at 1 dB.
fn answer_speaker_read(harness: &mut Harness<'_, Fixture>) {
    let model = &mut harness.state_mut().devices[0];
    let centre = Channel::Known(KnownChannel::Center);
    let level = ChannelLevel::from_decibels(1.0).expect("a level");
    model.state.speaker_setup.levels.insert(centre, level);
    model.speaker_setup_details = Some(speaker_read(None));
    harness.run_steps(SETTLE_FRAMES);
}

/// `with_speaker_setup` on preset 1 with the distances in milliseconds, the centre's distance
/// changed from 3.0 to 3.2 ms; its read was forgotten since, as once the window closed.
fn with_speaker_distance_change_on_preset_one() -> (DeviceModel, Action) {
    let mut model = with_speaker_setup(Some(speaker_layout()));
    let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::One);
    model.state.device.details.insert(preset.kind(), preset);
    let to_longer = Action::SpeakerDistance {
        channel: KnownChannel::Center,
        raw: 320,
    };
    confirmed_change(&mut model, &to_longer, 0.0);
    model
        .state
        .speaker_setup
        .distances
        .insert(Channel::Known(KnownChannel::Center), 320);
    model.speaker_setup_details = None;
    (model, to_longer)
}

/// The preset is known without a read: an undo on another preset reads nothing, sends nothing
/// and its row says why.
#[test]
fn history_undo_on_another_speaker_preset_reads_nothing() {
    let (mut model, _) = with_speaker_distance_change_on_preset_one();
    let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
    model.state.device.details.insert(preset.kind(), preset);
    let mut harness = harness(vec![model], WIDE);
    press_ctrl_z(&mut harness);
    assert_eq!(
        harness
            .state_mut()
            .dashboard
            .take_speaker_setup_read_request(),
        None
    );
    assert!(sent_undos(&harness).is_empty());
    open_history(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::HistoryReasonOtherSpeakerSetup))
            .is_some()
    );
}

/// Only the read tells the distance unit. An undo it refuses ended without a sign before: the
/// read ended, the unit was unknown again, and each click read once more.
#[test]
fn history_undo_refused_after_its_read_shows_why() {
    let (model, _) = with_speaker_distance_change_on_preset_one();
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    start_speaker_read(&mut harness);
    let in_metres = SpeakerLayout {
        unit: DistanceUnit::Metres,
        ..speaker_layout()
    };
    harness.state_mut().devices[0].speaker_setup_details = Some(speaker_read(Some(in_metres)));
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "nothing sent");
    assert_eq!(
        take_speaker_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned()),
        "the undo's read ended"
    );
    assert!(
        harness
            .query_by_label(english(Text::HistoryReasonOtherSpeakerSetup))
            .is_some(),
        "the row says why"
    );
    assert_eq!(undo_buttons(&harness), 0, "no second read on a click");
}

#[test]
fn history_undo_of_a_speaker_value_reads_first() {
    let mut harness = harness(vec![with_unread_speaker_change()], WIDE);
    press_ctrl_z(&mut harness);
    start_speaker_read(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "nothing before the read");
    answer_speaker_read(&mut harness);
    let back = Action::SpeakerLevel {
        channel: KnownChannel::Center,
        decibels: 0.0,
    };
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![back])]
    );
}

/// Same for the speaker setup: its read ends once the undo ended.
#[test]
fn history_undo_of_a_speaker_value_does_not_leave_the_speaker_read_open() {
    let mut harness = harness(vec![with_unread_speaker_change()], WIDE);
    press_ctrl_z(&mut harness);
    start_speaker_read(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    answer_speaker_read(&mut harness);
    assert_eq!(sent_undos(&harness).len(), 1);
    assert_eq!(
        take_speaker_setup_close(&mut harness),
        None,
        "still under way"
    );
    confirm_undo_sent(&mut harness);
    assert_eq!(
        take_speaker_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
}

#[test]
fn history_undo_waiting_for_its_read_is_dropped_when_the_speaker_setup_opens() {
    let mut harness = harness(vec![with_unread_speaker_change()], WIDE);
    press_ctrl_z(&mut harness);
    start_speaker_read(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::SpeakerSetup)).click();
    harness.step();
    start_speaker_read(&mut harness);
    answer_speaker_read(&mut harness);
    assert!(sent_undos(&harness).is_empty(), "not under the open window");
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.state_mut().devices[0].start_speaker_setup_read();
    answer_speaker_read(&mut harness);
    assert!(
        sent_undos(&harness).is_empty(),
        "dropped, not resumed later"
    );
}

/// A failed read is no answer: the cached +3 dB equals the value after the change, yet the
/// undo asks with the value unknown, and Cancel writes nothing.
#[test]
fn failed_read_never_silently_undoes_cached_value() {
    let mut model = with_unread_source_change();
    model.state.sources.get_mut("AUX2").expect("AUX2").level = Some(3);
    let mut harness = harness(vec![model], WIDE);
    press_ctrl_z(&mut harness);
    let read = start_source_read(&mut harness);
    harness.state_mut().devices[0].answer_input_setup_read(read, InputSetupDetails::Failed);
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "not without an answer");
    assert!(
        harness
            .query_by_label_contains(english(Text::HistoryValueNotKnown))
            .is_some(),
        "the question says the value is unknown"
    );
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "Cancel writes nothing");
}

/// The same for the speaker setup; "Undo anyway" still takes the change back.
#[test]
fn failed_speaker_read_never_silently_undoes_cached_value() {
    let mut model = with_unread_speaker_change();
    let centre = Channel::Known(KnownChannel::Center);
    let one = ChannelLevel::from_decibels(1.0).expect("a level");
    model.state.speaker_setup.levels.insert(centre, one);
    let mut harness = harness(vec![model], WIDE);
    press_ctrl_z(&mut harness);
    start_speaker_read(&mut harness);
    harness.state_mut().devices[0].speaker_setup_details = Some(SpeakerSetupDetails::Failed);
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "not without an answer");
    harness
        .get_by_label(english(Text::HistoryUndoAnyway))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let back = Action::SpeakerLevel {
        channel: KnownChannel::Center,
        decibels: 0.0,
    };
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![back])]
    );
}

fn setup_set(kind: SetupValueKind, value: &str) -> Action {
    let value = value.to_owned();
    Action::SetSetupValue { kind, value }
}

fn tell_setup_value(model: &mut DeviceModel, kind: SetupValueKind, value: &str) {
    let value = SetupValue::Single(value.to_owned());
    model.state.setup_values.insert(kind, value);
}

/// The living room with `kind` changed from `before` to `after`.
fn with_setup_value_change(kind: SetupValueKind, before: &str, after: &str) -> DeviceModel {
    let mut model = device(LIVING_ROOM, 2, true, playing_state());
    tell_setup_value(&mut model, kind, before);
    confirmed_change(&mut model, &setup_set(kind, after), 0.0);
    tell_setup_value(&mut model, kind, after);
    model
}

/// The receiver answers the oldest setup value read with `value`, or not at all.
fn answer_setup_value(
    harness: &mut Harness<'_, Fixture>,
    kind: SetupValueKind,
    value: Option<&str>,
) {
    let (asked, read) = harness.state_mut().setup_value_reads.remove(0);
    assert_eq!(asked, kind);
    let sent_before = sent_undos(harness).len();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(sent_undos(harness).len(), sent_before, "not yet answered");
    let model = &mut harness.state_mut().devices[0];
    if let Some(value) = value {
        tell_setup_value(model, kind, value);
    }
    model.answer_setup_value_read(read, value.is_some());
    harness.run_steps(SETTLE_FRAMES);
}

fn asks_about_the_undo(harness: &Harness<'_, Fixture>) -> bool {
    harness
        .query_by_label_contains(english(Text::HistoryChangedSince))
        .is_some()
}

/// The receiver does not tell a change made in its own menu, so both ways to undo read first.
#[test]
fn history_an_undo_of_a_setup_value_reads_first_and_asks_about_a_change_at_the_receiver() {
    let kind = SetupValueKind::PowerOnVolume;
    let by_button = |harness: &mut Harness<'_, Fixture>| {
        open_history(harness);
        click_undo(harness, 0);
        let reading = harness.query_by_label(english(Text::HistoryUndoReading));
        assert!(reading.is_some());
    };
    for undo in [press_ctrl_z as fn(&mut Harness<'_, Fixture>), by_button] {
        for (answer, asks) in [(Some("45"), false), (Some("10"), true), (None, true)] {
            let mut harness = harness(vec![with_setup_value_change(kind, "60", "45")], WIDE);
            undo(&mut harness);
            answer_setup_value(&mut harness, kind, answer);
            assert_eq!(asks_about_the_undo(&harness), asks, "{answer:?}");
            let sent = sent_undos(&harness);
            let back = vec![(LIVING_ROOM.to_owned(), vec![setup_set(kind, "60")])];
            assert_eq!(sent, if asks { Vec::new() } else { back }, "{answer:?}");
        }
    }
}

/// Three settings of the receiver's menu, each with its value before and after a change.
const THREE_SETUP_CHANGES: [(SetupValueKind, &str, &str); 3] = [
    (SetupValueKind::ScreenSaver, "OFF", "ON"),
    (SetupValueKind::MenuLanguage, "DEU", "ENG"),
    (SetupValueKind::OnScreenInformation, "ON", "OFF"),
];

fn with_three_setup_changes() -> DeviceModel {
    let mut model = device(LIVING_ROOM, 2, true, playing_state());
    for (kind, before, after) in THREE_SETUP_CHANGES {
        tell_setup_value(&mut model, kind, before);
        confirmed_change(&mut model, &setup_set(kind, after), 0.0);
        tell_setup_value(&mut model, kind, after);
    }
    model
}

fn shows_a_read(harness: &Harness<'_, Fixture>) -> bool {
    let reading = harness.query_by_label(english(Text::HistoryUndoReading));
    reading.is_some()
}

/// A later undo takes the place of one still reading. The end of the earlier read dropped the
/// later one's answer, and its row stayed on "Reading…".
#[test]
fn history_undos_of_other_setup_values_meanwhile_leave_the_last_one_its_read() {
    let mut harness = harness(vec![with_three_setup_changes()], WIDE);
    open_history(&mut harness);
    // Newest first; the row that reads has no button.
    for position in [0, 0, 1] {
        click_undo(&mut harness, position);
    }
    let [oldest, middle, newest] = THREE_SETUP_CHANGES;
    for (kind, _, value) in [newest, middle] {
        answer_setup_value(&mut harness, kind, Some(value));
        assert!(shows_a_read(&harness), "the last one waits for its own");
    }
    assert!(sent_undos(&harness).is_empty());
    let (kind, before, after) = oldest;
    answer_setup_value(&mut harness, kind, Some(after));
    let back = vec![(LIVING_ROOM.to_owned(), vec![setup_set(kind, before)])];
    assert_eq!(sent_undos(&harness), back);
    assert!(!shows_a_read(&harness));
}

/// Ctrl+Z pressed on: the next undo reads while the one before is still on its way to the
/// receiver. Its confirmation dropped the next one's answer.
#[test]
fn history_an_undo_confirmed_meanwhile_leaves_the_next_one_its_read() {
    let mut harness = harness(vec![with_three_setup_changes()], WIDE);
    press_ctrl_z(&mut harness);
    let newest_first = THREE_SETUP_CHANGES.into_iter().rev();
    for (kind, before, after) in newest_first {
        answer_setup_value(&mut harness, kind, Some(after));
        let (_, actions, outcome) = harness.state_mut().undos.pop().expect("an undo");
        assert_eq!(actions, [setup_set(kind, before)]);
        press_ctrl_z(&mut harness);
        let request = outcome.and_then(|outcome| outcome.request());
        let model = &mut harness.state_mut().devices[0];
        tell_setup_value(model, kind, before);
        model.on_result(request.expect("sent"), Ok(()));
        harness.run_steps(SETTLE_FRAMES);
    }
    assert!(harness.state().setup_value_reads.is_empty());
    assert_eq!(harness.state().devices[0].newest_to_undo(), None);
}

/// The new model counts its reads from the start again.
#[test]
fn history_an_undo_reads_again_after_the_models_were_replaced() {
    let mut harness = harness(vec![with_three_setup_changes()], WIDE);
    let [_, (kind, before, after), (newest, _, newest_after)] = THREE_SETUP_CHANGES;
    press_ctrl_z(&mut harness);
    answer_setup_value(&mut harness, newest, Some(newest_after));
    press_ctrl_z(&mut harness);
    let fixture = harness.state_mut();
    assert_eq!(fixture.setup_value_reads.pop().expect("a read").0, kind);
    fixture.undos.clear();

    let history = fixture.devices[0].take_history();
    let state = fixture.devices[0].state.clone();
    let mut replacement = device(LIVING_ROOM, 2, true, state);
    replacement.continue_history(history);
    fixture.devices[0] = replacement;
    fixture.dashboard.forget_undos();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().setup_value_reads.is_empty());

    open_history(&mut harness);
    assert!(!shows_a_read(&harness));
    let offered = undo_buttons(&harness);
    click_undo(&mut harness, offered - 2);
    answer_setup_value(&mut harness, kind, Some(after));
    let back = vec![(LIVING_ROOM.to_owned(), vec![setup_set(kind, before)])];
    assert_eq!(sent_undos(&harness), back);
}

/// HDMI Control asks before it is switched on, in a second question: the unanswered read the undo
/// was decided on ended before that, and the undo asked the first one again.
#[test]
fn history_an_undo_with_its_own_question_keeps_its_read_until_it_is_sent() {
    let kind = SetupValueKind::HdmiControl;
    let mut harness = harness(vec![with_setup_value_change(kind, "ON", "OFF")], WIDE);
    press_ctrl_z(&mut harness);
    answer_setup_value(&mut harness, kind, None);
    for button in [Text::HistoryUndoAnyway, Text::SwitchOn] {
        harness.get_by_label(english(button)).click();
        harness.run_steps(SETTLE_FRAMES);
    }
    let (_, actions, outcome) = harness.state_mut().undos.pop().expect("an undo");
    assert_eq!(actions, [setup_set(kind, "ON")]);
    assert!(outcome.and_then(|outcome| outcome.request()).is_some());
    assert!(!asks_about_the_undo(&harness));
}

/// Applies new names for AUX2 and CD and hands the first change to the model; returns it with
/// its request.
fn apply_two_names(harness: &mut Harness<'_, Fixture>) -> (Action, RequestId) {
    open_inputs(harness);
    type_name(harness, "AUX2", "Player");
    type_name(harness, "CD", "Disc");
    harness.get_by_label(english(Text::Apply)).click();
    harness.step();
    let action = harness.state_mut().actions.remove(0).1;
    let device = &mut harness.state_mut().devices[0];
    let Outcome::Send(_, request) = device.submit(&action, Origin::Click, 0.0, CLOCK, false) else {
        panic!("{action:?} is sent");
    };
    harness.run_steps(SETTLE_FRAMES);
    (action, request)
}

/// The receiver confirms the first change of `apply_two_names`, CD named "Disc".
fn confirm_first_name(harness: &mut Harness<'_, Fixture>, action: &Action, request: RequestId) {
    assert!(matches!(
        action,
        Action::SetSourceValue {
            source: KnownSource::Cd,
            ..
        }
    ));
    let device = &mut harness.state_mut().devices[0];
    device.state.sources.get_mut("CD").expect("CD").name = Some("Disc".into());
    device.on_result(request, Ok(()));
}

/// The first change was answered just before Stop was clicked: the frame that closes the window
/// hands out nothing more.
#[test]
fn no_next_write_in_the_stop_confirmation_frame() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    let (action, request) = apply_two_names(&mut harness);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::InputsStop)).click();
    confirm_first_name(&mut harness, &action, request);
    harness.step();
    let closed = take_input_setup_close(&mut harness);
    assert!(closed.is_some(), "closed");
    assert!(harness.state().actions.is_empty(), "nothing more sent");
}

/// The connection dropped between two changes of Apply: the next change went to a model that
/// dropped it, and the name reverted with "Not taken" although it was never sent.
#[test]
fn an_unsent_name_is_kept_when_the_connection_drops_during_apply() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    let (action, request) = apply_two_names(&mut harness);
    confirm_first_name(&mut harness, &action, request);
    let lost = || -> Snapshot { unreachable!("connection events carry no state") };
    harness.state_mut().devices[0].apply(&Event::Connection(ConnectionState::Disconnected), lost);
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        take_actions(&mut harness).is_empty(),
        "nothing sent offline"
    );
    let name = harness.get_by_label("AUX2 Name").accesskit_node().value();
    assert_eq!(name.as_deref(), Some("Player"), "the edit stays");
    assert!(
        harness
            .query_by_label(english(Text::InputsNotTaken))
            .is_none(),
        "an unsent change is not reported as refused"
    );
}

/// The read after a reconnect had no Web Control page: the connector edit was dropped without a
/// word, the name edit stayed.
#[test]
fn a_connector_edit_is_held_with_a_note_when_a_read_has_no_page() {
    use denon_desktop::model::inputs::{InputDraft, InputNote, input_rows};
    let model = with_inputs(true);
    let Some(InputSetupDetails::Read(read)) = model.input_setup() else {
        panic!("the inputs are read");
    };
    let mut draft = InputDraft::new(input_rows(&model.state, read.page.as_ref()));
    let connector = InputValue::Connector(ConnectorKind::Hdmi, Connector::Off);
    draft.set(KnownSource::Aux2, connector).unwrap();
    draft
        .set(KnownSource::Aux2, InputValue::Name("Player".into()))
        .unwrap();
    let without_page = input_rows(&model.state, None);
    let (carried, notes) = draft.carried_onto(&without_page);
    let connector_field = InputField::Connector(ConnectorKind::Hdmi);
    assert!(carried.is_edited(KnownSource::Aux2, connector_field));
    assert_eq!(
        notes.get(&(KnownSource::Aux2, connector_field)),
        Some(&InputNote::CannotBeChecked)
    );
    let plan = carried.plan(&without_page);
    assert_eq!(plan.actions.len(), 1, "only the name can be sent");
    assert_eq!(plan.unchecked, vec![(KnownSource::Aux2, connector_field)]);
}

/// However long the Stop question stays open, nothing new leaves; "Wait" sends the rest.
#[test]
fn no_change_leaves_while_the_stop_question_is_open() {
    const LONG_PAUSE_FRAMES: usize = 60;
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    let (action, request) = apply_two_names(&mut harness);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    confirm_first_name(&mut harness, &action, request);
    harness.run_steps(LONG_PAUSE_FRAMES);
    assert!(
        harness.state().actions.is_empty(),
        "nothing while the question is open"
    );
    harness.get_by_label(english(Text::InputsWait)).click();
    harness.run_steps(SETTLE_FRAMES);
    let sent: Vec<Action> = harness
        .state()
        .actions
        .iter()
        .map(|(_, action)| action.clone())
        .collect();
    assert_eq!(
        sent,
        vec![Action::SetSourceValue {
            source: KnownSource::Aux2,
            value: InputValue::Name("Player".to_owned()),
        }],
        "Wait sends the rest"
    );
}

/// How the Inputs window is left before Ctrl+Z is pressed on the dashboard.
#[derive(Debug, Clone, Copy)]
enum InputsLeft {
    Closed,
    Discarded,
    Stopped,
    /// The Discard question is still open over the window.
    Asking,
}

/// The number of undos one Ctrl+Z starts after the Inputs window was left as `left`.
fn undos_after_leaving_inputs(left: InputsLeft) -> usize {
    let mut model = with_inputs(true);
    confirmed_change(&mut model, &main_mute(true), 0.0);
    model.state.main.muted = Some(true);
    let mut harness = harness(vec![model], WIDE);
    open_inputs(&mut harness);
    if !matches!(left, InputsLeft::Closed) {
        type_name(&mut harness, "CD", "Disc");
    }
    if matches!(left, InputsLeft::Stopped) {
        type_name(&mut harness, "AUX2", "Player");
        harness.get_by_label(english(Text::Apply)).click();
        harness.step();
        submit_sent(&mut harness);
        harness.run_steps(SETTLE_FRAMES);
    }
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    let confirm = match left {
        InputsLeft::Discarded => Some(Text::InputsDiscard),
        InputsLeft::Stopped => Some(Text::InputsStop),
        InputsLeft::Closed | InputsLeft::Asking => None,
    };
    if let Some(confirm) = confirm {
        harness.get_by_label(english(confirm)).click();
        harness.run_steps(SETTLE_FRAMES);
    }
    let shown = harness
        .query_by_label(&field("CD", Text::InputsName))
        .is_some();
    assert_eq!(shown, matches!(left, InputsLeft::Asking), "{left:?}");
    // The change a stopped apply left on its way ends first: Ctrl+Z waits for it.
    harness.state_mut().devices[0].tick(PENDING_TIMEOUT_SECONDS, false);
    press_ctrl_z(&mut harness);
    sent_undos(&harness).len()
}

/// A confirmed Discard or Stop leaves no hidden question behind that would keep Ctrl+Z from
/// the dashboard; a question still on screen does.
#[test]
fn ctrl_z_works_after_inputs_closed_by_discard_or_stop() {
    assert_eq!(undos_after_leaving_inputs(InputsLeft::Closed), 1, "closed");
    assert_eq!(
        undos_after_leaving_inputs(InputsLeft::Discarded),
        1,
        "discarded"
    );
    assert_eq!(
        undos_after_leaving_inputs(InputsLeft::Stopped),
        1,
        "stopped"
    );
    assert_eq!(undos_after_leaving_inputs(InputsLeft::Asking), 0, "asking");
}

/// The living room with one batch of 35 changes: five fields of seven sources, none of them
/// known any more, as after a reconnect.
fn with_35_source_changes() -> DeviceModel {
    const BATCH: u64 = 9;
    let mut model = living_room();
    let read = model.start_input_setup_read();
    model.answer_input_setup_read(read, source_read(None));
    let sources = &KnownSource::ALL[..7];
    for source in sources {
        model.state.sources.insert(
            source.token().to_owned(),
            SourceInfo {
                name: Some(source.token().to_owned()),
                used: Some(true),
                connectors: BTreeMap::from([(ConnectorKind::Hdmi, Connector::Off)]),
                input_mode: Some(SourceInputMode::Auto),
                level: Some(0),
                ..SourceInfo::default()
            },
        );
    }
    for source in sources {
        let values = [
            InputValue::Name(format!("New {}", source.token())),
            InputValue::Used(false),
            InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(1)),
            InputValue::InputMode(SourceInputMode::Hdmi),
            InputValue::Level(3),
        ];
        for value in values {
            let action = Action::SetSourceValue {
                source: *source,
                value: value.clone(),
            };
            let outcome = model.submit(&action, Origin::Batch(BATCH), 0.0, CLOCK, false);
            let Outcome::Send(_, request) = outcome else {
                panic!("{action:?} is sent, not {outcome:?}");
            };
            let info = model.state.sources.get_mut(source.token()).expect("source");
            match value {
                InputValue::Name(name) => info.name = Some(name),
                InputValue::Used(used) => info.used = Some(used),
                InputValue::Connector(kind, connector) => {
                    info.connectors.insert(kind, connector);
                }
                InputValue::InputMode(mode) => info.input_mode = Some(mode),
                InputValue::Level(level) => info.level = Some(level),
            }
            model.on_result(request, Ok(()));
        }
    }
    model.close_history_batch(BATCH);
    let changes = model
        .history()
        .entries()
        .next()
        .expect("an entry")
        .changes
        .len();
    assert_eq!(changes, 35);
    for info in model.state.sources.values_mut() {
        *info = SourceInfo::default();
    }
    model
}

/// A question about many values scrolls; both of its buttons stay inside the smallest window.
#[test]
fn a_long_undo_question_keeps_its_buttons_in_the_smallest_window() {
    for language in [Language::English, Language::German] {
        let folder = tempfile::tempdir().expect("temporary folder");
        std::fs::write(
            folder.path().join("denon-desktop.state.toml"),
            RECEIVER_TABS_STATE,
        )
        .expect("write");
        let model = with_35_source_changes();
        let mut harness = harness_in(vec![model], language, SMALLEST_WINDOW, folder.path());
        press_ctrl_z(&mut harness);
        let read = start_source_read(&mut harness);
        harness.state_mut().devices[0].answer_input_setup_read(read, InputSetupDetails::Failed);
        harness.run_steps(SETTLE_FRAMES);
        for text in [Text::HistoryUndoAnyway, Text::Cancel] {
            let rect = harness.get_by_label(tr(language, text)).rect();
            let inside = rect.top() >= 0.0 && rect.bottom() <= SMALLEST_WINDOW.y;
            assert!(inside, "{language:?} {text:?} at {rect:?}");
        }
    }
}

/// Closing the speaker setup window ends its reads, as closing Inputs does: otherwise every
/// reconnect and preset switch would read the whole setup again.
#[test]
fn closing_the_speaker_setup_window_ends_its_reads() {
    let mut harness = harness(vec![with_speaker_setup(None)], WIDE);
    open_speaker_setup(&mut harness);
    assert_eq!(take_speaker_setup_close(&mut harness), None);
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness.query_by_label(english(Text::Close)).is_none(),
        "closed"
    );
    assert_eq!(
        take_speaker_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
}

/// A second Ctrl+Z while the first undo of the same control waits for its answer: the older
/// entry is not "changed since", it is being taken back, so nothing is asked or sent until the
/// receiver answered.
#[test]
fn a_second_ctrl_z_on_a_control_being_undone_waits() {
    let mut model = living_room();
    confirmed_change(&mut model, &main_mute(true), 0.0);
    model.state.main.muted = Some(true);
    // Far enough apart to be two entries.
    model.tick(10.0, false);
    confirmed_change(&mut model, &main_mute(false), 10.0);
    model.state.main.muted = Some(false);
    assert_eq!(model.history().entries().count(), 2);
    let mut harness = harness(vec![model], WIDE);
    press_ctrl_z(&mut harness);
    press_ctrl_z(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::HistoryUndoAnyway))
            .is_none(),
        "no question"
    );
    assert_eq!(
        harness.state().undos.len(),
        1,
        "{:?}",
        harness.state().undos
    );
    let (_, _, outcome) = harness.state().undos[0].clone();
    let request = outcome
        .clone()
        .and_then(|outcome| outcome.request())
        .unwrap_or_else(|| panic!("sent: {outcome:?}"));
    let device = &mut harness.state_mut().devices[0];
    device.state.main.muted = Some(true);
    device.on_result(request, Ok(()));
    press_ctrl_z(&mut harness);
    assert_eq!(
        sent_undos(&harness).last(),
        Some(&(LIVING_ROOM.to_owned(), vec![main_mute(false)])),
        "the older entry goes back without a question"
    );
}

/// Ctrl+Z while a dragged volume is still on its way: the entry is taken back once the
/// receiver answered, not before, so the drag's last value does not arrive as a new change
/// after the undo.
#[test]
fn ctrl_z_during_a_drag_waits_for_its_answer() {
    let mut model = living_room();
    confirmed_change(&mut model, &main_volume(-25.0), 0.0);
    model.state.main.volume = Some(volume(-25.0));
    let outcome = model.submit(&main_volume(-22.0), Origin::Click, 10.0, CLOCK, false);
    let request = outcome.request().expect("the drag's value is sent");
    let mut harness = harness(vec![model], WIDE);
    press_ctrl_z(&mut harness);
    assert!(
        sent_undos(&harness).is_empty(),
        "nothing while the drag is on its way"
    );
    let device = &mut harness.state_mut().devices[0];
    device.state.main.volume = Some(volume(-22.0));
    device.on_result(request, Ok(()));
    press_ctrl_z(&mut harness);
    assert!(
        harness
            .query_by_label(english(Text::HistoryUndoAnyway))
            .is_none(),
        "no question"
    );
    assert_eq!(
        sent_undos(&harness),
        vec![(LIVING_ROOM.to_owned(), vec![main_volume(-30.0)])]
    );
}

/// A reconnect read the Inputs page again while an undo waited for its own read: the later read
/// replaced it and the undo is dropped, so nothing else ends the read the undo started.
#[test]
fn history_a_dropped_undo_read_replaced_by_a_later_one_is_closed() {
    let mut harness = harness(vec![with_unread_source_change()], WIDE);
    press_ctrl_z(&mut harness);
    let _undo_read = start_source_read(&mut harness);
    let later = harness.state_mut().devices[0].start_input_setup_read();
    harness.run_steps(SETTLE_FRAMES);
    answer_source_read(&mut harness, later, 3);
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "the undo was dropped");
    assert_eq!(
        take_input_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
    assert!(harness.state().devices[0].input_setup().is_none());
}

/// The speaker setup window opened under a waiting source undo: the undo is dropped, and the
/// Inputs read it started is no window's, so it ends.
#[test]
fn history_a_source_undo_dropped_by_the_speaker_window_closes_its_read() {
    let mut harness = harness(vec![with_unread_source_change()], WIDE);
    press_ctrl_z(&mut harness);
    let _undo_read = start_source_read(&mut harness);
    harness.get_by_label(english(Text::SpeakerSetup)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "the undo was dropped");
    assert_eq!(
        take_input_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
    assert!(harness.state().devices[0].input_setup().is_none());
}

/// The same for a speaker undo dropped by the Inputs window.
#[test]
fn history_a_speaker_undo_dropped_by_the_inputs_window_closes_its_read() {
    let mut harness = harness(vec![with_unread_speaker_change()], WIDE);
    press_ctrl_z(&mut harness);
    start_speaker_read(&mut harness);
    harness.get_by_label(english(Text::Inputs)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "the undo was dropped");
    assert_eq!(
        take_speaker_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
}

/// An undo of one receiver ends in the frame in which another receiver's Inputs window closes:
/// both reads end, neither close overwrites the other.
#[test]
fn history_two_inputs_reads_ending_in_one_frame_are_both_closed() {
    let mut studio = with_inputs(true);
    studio.name = STUDIO.to_owned();
    let mut harness = harness(vec![with_unread_source_change(), studio], WIDE);
    press_ctrl_z(&mut harness);
    let read = start_source_read(&mut harness);
    answer_source_read(&mut harness, read, 3);
    assert_eq!(sent_undos(&harness).len(), 1);
    harness.get_by_label(STUDIO).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Inputs)).click();
    harness.step();
    let studio_read = harness.state_mut().devices[1].start_input_setup_read();
    let answer = harness.state().devices[1]
        .input_setup()
        .cloned()
        .expect("a test model with a read");
    harness.state_mut().devices[1].answer_input_setup_read(studio_read, answer);
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.state().input_setups_closed.is_empty(), "both open");
    let (_, _, outcome) = harness.state().undos.last().expect("an undo");
    let request = outcome.as_ref().and_then(Outcome::request).expect("sent");
    harness.state_mut().devices[0].on_result(request, Ok(()));
    // One frame sees the Close click and the undo's end together.
    harness.get_by_label(english(Text::Close)).click_accesskit();
    harness.step();
    let mut closed = std::mem::take(&mut harness.state_mut().input_setups_closed);
    closed.sort();
    assert_eq!(closed, vec![LIVING_ROOM.to_owned(), STUDIO.to_owned()]);
}

/// An undo of another kind started from the history while one waited for its read: the new one
/// takes the wait, and the read the first started ends with nothing left to use it.
#[test]
fn history_an_undo_replaced_by_another_one_closes_its_read() {
    let mut model = with_unread_source_change();
    let centre = Channel::Known(KnownChannel::Center);
    let level = |decibels| ChannelLevel::from_decibels(decibels).expect("a level");
    model.state.speaker_setup.levels.insert(centre, level(0.0));
    let to_one = Action::SpeakerLevel {
        channel: KnownChannel::Center,
        decibels: 1.0,
    };
    model.speaker_setup_details = Some(speaker_read(None));
    confirmed_change(&mut model, &to_one, 1.0);
    model.speaker_setup_details = None;
    model.state.speaker_setup.levels.clear();
    let mut harness = harness(vec![model], WIDE);
    open_history(&mut harness);
    click_undo(&mut harness, 0);
    start_speaker_read(&mut harness);
    click_undo(&mut harness, 0);
    start_source_read(&mut harness);
    harness.run_steps(SETTLE_FRAMES);
    assert!(sent_undos(&harness).is_empty(), "both wait");
    assert_eq!(
        take_speaker_setup_close(&mut harness),
        Some(LIVING_ROOM.to_owned())
    );
}

/// Every key of the remote window, by the text it is named with.
const REMOTE_KEYS: [Text; 13] = [
    Text::RemoteSetup,
    Text::RemoteChannelLevel,
    Text::RemoteInfo,
    Text::RemoteUp,
    Text::RemoteDown,
    Text::RemoteLeft,
    Text::RemoteRight,
    Text::RemoteEnter,
    Text::RemoteBack,
    Text::RemoteOptions,
    Text::RemoteVolumeDown,
    Text::Mute,
    Text::RemoteVolumeUp,
];

fn open_remote(harness: &mut Harness<'_, Fixture>) {
    let language = harness.state().dashboard.view.language;
    harness
        .get_by_role_and_label(Role::Button, tr(language, Text::RemoteTitle))
        .click();
    harness.run_steps(SETTLE_FRAMES);
}

fn remote_shown(harness: &Harness<'_, Fixture>) -> bool {
    let language = harness.state().dashboard.view.language;
    harness
        .query_by_role_and_label(Role::Window, tr(language, Text::RemoteTitle))
        .is_some()
}

/// A widget inside the remote window: "Mute" and "Close" also exist outside it.
fn remote_key<'tree>(
    harness: &'tree Harness<'_, Fixture>,
    text: Text,
) -> egui_kittest::Node<'tree> {
    let language = harness.state().dashboard.view.language;
    harness
        .get_by_role_and_label(Role::Window, tr(language, Text::RemoteTitle))
        .get_by_label(tr(language, text))
}

/// A click on the hint gives the remote the keyboard.
fn give_remote_the_keyboard(harness: &mut Harness<'_, Fixture>) {
    remote_key(harness, Text::RemoteClickToUse).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        remote_key(harness, Text::RemoteKeyboardActive)
            .rect()
            .is_positive()
    );
}

fn press_key(harness: &mut Harness<'_, Fixture>, key: Key) {
    harness.key_press(key);
    harness.run_steps(SETTLE_FRAMES);
}

fn take_actions(harness: &mut Harness<'_, Fixture>) -> Vec<(String, Action)> {
    std::mem::take(&mut harness.state_mut().actions)
}

fn living_room_connected(connection: ConnectionState, main_power: Option<bool>) -> DeviceModel {
    let mut state = playing_state();
    state.main.power = main_power;
    DeviceModel::from_snapshot(
        LIVING_ROOM,
        Snapshot {
            connection,
            state,
            capabilities: Some(capabilities(2, true)),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    )
}

#[test]
fn remote_opens_from_the_header_and_closes_with_its_cross() {
    let mut harness = harness(vec![living_room()], WIDE);
    assert!(!remote_shown(&harness));
    open_remote(&mut harness);
    for text in REMOTE_KEYS {
        assert!(remote_key(&harness, text).rect().is_positive(), "{text:?}");
    }
    remote_key(&harness, Text::Close).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(!remote_shown(&harness));
    open_remote(&mut harness);
    assert!(remote_shown(&harness));
    open_remote(&mut harness);
    assert!(!remote_shown(&harness));
}

#[test]
fn remote_stays_open_when_the_language_changes() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_remote(&mut harness);
    let before = harness
        .get_by_role_and_label(Role::Window, english(Text::RemoteTitle))
        .rect();
    harness
        .state_mut()
        .dashboard
        .change_language(Language::German);
    harness.run_steps(SETTLE_FRAMES);
    let after = harness
        .get_by_role_and_label(Role::Window, tr(Language::German, Text::RemoteTitle))
        .rect();
    assert!(
        (after.min - before.min).length() < SAME_LINE,
        "{before:?} {after:?}"
    );
}

#[test]
fn remote_key_clicks_hand_out_their_actions() {
    let cases = [
        (Text::RemoteUp, Action::MenuKey(MenuKey::CursorUp)),
        (
            Text::RemoteChannelLevel,
            Action::MenuKey(MenuKey::ChannelLevel),
        ),
        (Text::RemoteSetup, Action::OnScreenMenu { open: true }),
        (
            Text::RemoteVolumeDown,
            Action::StepVolume {
                zone: Zone::Main,
                up: false,
            },
        ),
        (Text::Mute, main_mute(true)),
    ];
    let mut harness = harness(vec![living_room()], WIDE);
    open_remote(&mut harness);
    for (text, action) in cases {
        take_actions(&mut harness);
        remote_key(&harness, text).click();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(
            take_actions(&mut harness),
            vec![(LIVING_ROOM.to_owned(), action)],
            "{text:?}"
        );
    }
}

#[test]
fn remote_setup_key_looks_toggled_while_the_menu_is_open() {
    for (menu, toggled) in [(Some(true), Toggled::True), (None, Toggled::False)] {
        let mut model = living_room();
        model.state.on_screen_menu = menu;
        let mut harness = harness(vec![model], WIDE);
        open_remote(&mut harness);
        let setup = remote_key(&harness, Text::RemoteSetup);
        assert_eq!(setup.accesskit_node().toggled(), Some(toggled), "{menu:?}");
    }
}

/// Every key is greyed and a key press sends nothing; the window stays open.
fn assert_remote_greyed(harness: &mut Harness<'_, Fixture>, hint: Text) {
    for text in REMOTE_KEYS {
        let key = remote_key(harness, text);
        assert!(key.accesskit_node().is_disabled(), "{text:?}");
    }
    remote_key(harness, hint).click();
    harness.run_steps(SETTLE_FRAMES);
    take_actions(harness);
    press_key(harness, Key::ArrowUp);
    assert!(take_actions(harness).is_empty());
    assert!(remote_shown(harness));
}

#[test]
fn remote_keys_are_greyed_while_not_connected() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_remote(&mut harness);
    give_remote_the_keyboard(&mut harness);
    let retry_at = tokio::time::Instant::now();
    harness.state_mut().devices[0] =
        living_room_connected(ConnectionState::Waiting { retry_at }, Some(true));
    harness.run_steps(SETTLE_FRAMES);
    let button = harness.get_by_role_and_label(Role::Button, english(Text::RemoteTitle));
    assert!(button.accesskit_node().is_disabled());
    assert_remote_greyed(&mut harness, Text::RemoteNotConnected);
}

#[test]
fn remote_keys_are_greyed_while_the_receiver_is_off() {
    let model = living_room_connected(ConnectionState::Online, Some(false));
    let mut harness = harness(vec![model], WIDE);
    open_remote(&mut harness);
    let button = harness.get_by_role_and_label(Role::Button, english(Text::RemoteTitle));
    assert!(!button.accesskit_node().is_disabled());
    assert_remote_greyed(&mut harness, Text::RemoteReceiverOff);
}

#[test]
fn remote_keyboard_works_only_after_a_click_in_the_window() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_remote(&mut harness);
    take_actions(&mut harness);
    press_key(&mut harness, Key::ArrowUp);
    assert!(take_actions(&mut harness).is_empty());
    give_remote_the_keyboard(&mut harness);
    let keys = [
        (Key::ArrowDown, MenuKey::CursorDown),
        (Key::Enter, MenuKey::Enter),
        (Key::Backspace, MenuKey::Back),
    ];
    for (key, menu_key) in keys {
        press_key(&mut harness, key);
        assert_eq!(
            take_actions(&mut harness),
            vec![(LIVING_ROOM.to_owned(), Action::MenuKey(menu_key))],
            "{key:?}"
        );
    }
    press_key(&mut harness, Key::Escape);
    assert!(take_actions(&mut harness).is_empty());
    assert!(remote_shown(&harness));
    harness
        .get_all_by_label(english(Text::MainZone))
        .next()
        .expect("the main zone card")
        .click();
    harness.run_steps(SETTLE_FRAMES);
    take_actions(&mut harness);
    press_key(&mut harness, Key::ArrowUp);
    assert!(take_actions(&mut harness).is_empty());
    assert!(
        remote_key(&harness, Text::RemoteClickToUse)
            .rect()
            .is_positive()
    );
}

/// The remote keeps the keyboard while a text field gets the focus or a question or window
/// opens over the dashboard (opened without a pointer click, which would take it back), yet no
/// key reaches the receiver.
#[test]
fn remote_keyboard_is_ignored_while_typing_or_asking() {
    type Setup = fn(&mut Harness<'_, Fixture>);
    let cases: [(&str, Setup); 6] = [
        ("typing", |harness| {
            harness.get_by_label(english(Text::Search)).focus();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("power-off question", |harness| {
            harness
                .get_by_label(english(Text::DeviceMenu))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
            harness
                .get_by_label(english(Text::SwitchReceiverOff))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
            assert!(
                harness
                    .query_by_label(english(Text::ConfirmSwitchReceiverOff))
                    .is_some()
            );
        }),
        ("settings dialog", |harness| {
            harness
                .get_by_label(english(Text::Settings))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("history window", |harness| {
            harness
                .get_by_role_and_label(Role::Button, english(Text::History))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("overview, typing", |harness| {
            harness
                .get_by_role_and_label(Role::Button, english(Text::OverviewOpen))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
        }),
        ("overview, an area chosen", |harness| {
            harness
                .get_by_role_and_label(Role::Button, english(Text::OverviewOpen))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
            harness
                .get_by_role_and_label(Role::Tab, "Audio, reading")
                .focus();
            harness.run_steps(SETTLE_FRAMES);
        }),
    ];
    for (case, setup) in cases {
        let mut harness = harness(vec![living_room()], WIDE);
        start_customising(&mut harness);
        open_remote(&mut harness);
        give_remote_the_keyboard(&mut harness);
        setup(&mut harness);
        assert!(
            harness
                .query_by_label(english(Text::RemoteKeyboardActive))
                .is_none(),
            "{case}: claims the keyboard"
        );
        take_actions(&mut harness);
        press_key(&mut harness, Key::ArrowUp);
        assert!(take_actions(&mut harness).is_empty(), "{case}");
    }
}

/// The Inputs window is no modal question but still owns the keyboard.
#[test]
fn remote_menu_key_is_not_sent_while_the_inputs_window_is_open() {
    let mut harness = harness(vec![with_inputs(true)], WIDE);
    open_remote(&mut harness);
    give_remote_the_keyboard(&mut harness);
    // A pointer click would take the keyboard back from the remote.
    harness
        .get_by_label(english(Text::Inputs))
        .click_accesskit();
    answer_inputs_again(&mut harness);
    assert!(
        harness
            .query_by_label(&field("SAT/CBL", Text::InputsName))
            .is_some()
    );
    take_actions(&mut harness);
    press_key(&mut harness, Key::ArrowUp);
    let sent = take_actions(&mut harness);
    assert!(sent.is_empty(), "{sent:?}");
}

/// Shift or Alt turn an arrow into another shortcut; only the plain key is the remote's.
#[test]
fn remote_keyboard_ignores_keys_pressed_with_a_modifier() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_remote(&mut harness);
    give_remote_the_keyboard(&mut harness);
    take_actions(&mut harness);
    for modifiers in [Modifiers::SHIFT, Modifiers::ALT] {
        for key in [Key::ArrowUp, Key::Enter, Key::Backspace] {
            harness.key_press_modifiers(modifiers, key);
            harness.run_steps(SETTLE_FRAMES);
            assert!(
                take_actions(&mut harness).is_empty(),
                "{modifiers:?} {key:?}"
            );
        }
    }
    press_key(&mut harness, Key::ArrowUp);
    assert_eq!(take_actions(&mut harness).len(), 1);
}

#[test]
fn remote_follows_the_receiver_shown_in_the_header() {
    let mut studio = device(STUDIO, 1, false, playing_state());
    studio.state.on_screen_menu = Some(true);
    let mut harness = harness(vec![living_room(), studio], WIDE);
    open_remote(&mut harness);
    let setup = remote_key(&harness, Text::RemoteSetup);
    assert_eq!(setup.accesskit_node().toggled(), Some(Toggled::False));
    harness.get_by_label(STUDIO).click();
    harness.run_steps(SETTLE_FRAMES);
    let setup = remote_key(&harness, Text::RemoteSetup);
    assert_eq!(setup.accesskit_node().toggled(), Some(Toggled::True));
    take_actions(&mut harness);
    remote_key(&harness, Text::RemoteUp).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_actions(&mut harness),
        vec![(STUDIO.to_owned(), Action::MenuKey(MenuKey::CursorUp))]
    );
}

#[test]
fn remote_does_not_block_the_dashboard() {
    let mut harness = harness(vec![living_room()], WIDE);
    open_remote(&mut harness);
    take_actions(&mut harness);
    mute_button(&harness).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(
        take_actions(&mut harness),
        vec![(LIVING_ROOM.to_owned(), main_mute(true))]
    );
    assert!(remote_shown(&harness));
}

#[test]
fn remote_fits_the_smallest_window() {
    let content = Rect::from_min_size(Pos2::ZERO, SMALLEST_WINDOW);
    let font = FontId::new(
        remote::KEY_TEXT_SIZE,
        FontFamily::Name(FAMILY_MEDIUM.into()),
    );
    for language in [Language::English, Language::German] {
        for labels in ["symbols_and_text", "text"] {
            let mut harness = smallest_header(language, labels);
            open_remote(&mut harness);
            let case = format!("{language:?} {labels}");
            let window = harness
                .get_by_role_and_label(Role::Window, tr(language, Text::RemoteTitle))
                .rect();
            assert!(content.contains_rect(window), "{case}: {window:?}");
            for text in [Text::RemoteEnter, Text::RemoteVolumeUp] {
                let rect = remote_key(&harness, text).rect();
                assert!(content.contains_rect(rect), "{case} {text:?}: {rect:?}");
            }
            for text in REMOTE_KEYS {
                let rect = remote_key(&harness, text).rect();
                let large = rect.width() >= remote::REMOTE_KEY_WIDTH - SAME_LINE
                    && rect.height() >= remote::REMOTE_KEY_HEIGHT - SAME_LINE;
                assert!(large, "{case} {text:?}: {rect:?}");
            }
            for text in [Text::RemoteChannelLevel, Text::RemoteOptions] {
                let word = tr(language, text).to_owned();
                let width = harness.ctx.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(word, font.clone(), Color32::WHITE)
                        .size()
                        .x
                });
                let rect = remote_key(&harness, text).rect();
                let room = width + 2.0 * remote::KEY_PADDING;
                assert!(
                    rect.width() >= room - SAME_LINE,
                    "{case} {text:?}: {rect:?}"
                );
            }
        }
    }
}

#[test]
fn remote_button_stays_in_the_header_when_the_setup_buttons_move_to_the_menu() {
    for language in [Language::English, Language::German] {
        let harness = smallest_header(language, "text");
        assert!(
            harness
                .query_by_label(tr(language, Text::History))
                .is_none(),
            "{language:?}: the setup windows sit in the device menu"
        );
        let tab = harness.get_by_label(LIVING_ROOM).rect();
        let rect = harness
            .get_by_role_and_label(Role::Button, tr(language, Text::RemoteTitle))
            .rect();
        let inside = rect.left() >= tab.right() && rect.right() <= SMALLEST_WINDOW.x;
        assert!(inside, "{language:?} at {rect:?}");
    }
}

/// Spelled out, "Fernbedienung" does not fit beside the tab at the smallest window even with the
/// setup windows in the menu: the button falls back to its symbol and keeps its name.
#[test]
fn remote_button_shows_its_symbol_when_its_word_does_not_fit() {
    let language = Language::German;
    let harness = smallest_header(language, "text");
    let name = tr(language, Text::RemoteTitle);
    let tab = harness.get_by_label(LIVING_ROOM).rect();
    let button = harness.get_by_role_and_label(Role::Button, name).rect();
    let font = TextStyle::Button.resolve(&harness.ctx.global_style());
    let word = harness.ctx.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(name.to_owned(), font, Color32::WHITE)
            .size()
            .x
    });
    assert!(
        button.width() < word,
        "{button:?} narrower than the word ({word})"
    );
    assert!(
        button.left() >= tab.right(),
        "{button:?} right of the tab {tab:?}"
    );
}

/// The app zoom the owner reported the Inputs window at.
const OWNERS_ZOOM_PERCENT: u32 = 130;

fn inputs_harness(language: Language, size: Vec2, zoom_percent: u32) -> Harness<'static, Fixture> {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(
        folder.path().join("denon-desktop.state.toml"),
        format!(
            "start_tab = \"last_used\"\n\n[appearance]\nzoom_percent = {zoom_percent}\n\n[customisations.Test]\ncollected = []\n"
        ),
    )
    .expect("write");
    let mut harness = harness_in(vec![with_three_columns()], language, size, folder.path());
    harness.state_mut()._state_folder = Some(folder);
    harness.get_by_label(tr(language, Text::Inputs)).click();
    answer_inputs_again(&mut harness);
    harness
}

/// The Inputs window's frame, where the app drew it.
fn inputs_window(harness: &Harness<'_, Fixture>) -> Rect {
    let id = eframe::egui::Id::unique("inputs");
    harness
        .ctx
        .memory(|memory| memory.area_rect(id))
        .expect("the Inputs window is open")
}

/// The window was a fixed 720 points: at the owner's zoom in German the last column lay past its
/// right edge and the table scrolled sideways although the screen had room.
#[test]
fn the_inputs_table_needs_no_sideways_scrolling_in_a_wide_window() {
    let language = Language::German;
    let harness = inputs_harness(language, WIDE, OWNERS_ZOOM_PERCENT);
    let window = inputs_window(&harness);
    let screen = harness.ctx.content_rect();
    let level = format!("AUX2 {}", tr(language, Text::InputsLevel));
    let last = harness.get_by_label(&level).rect();
    let margin = harness.ctx.global_style().spacing.menu_margin.rightf();
    assert!(
        last.right() + margin <= window.right(),
        "the last column ends at {last:?}, the window at {window:?}"
    );
    assert!(window.right() <= screen.right(), "{window:?} in {screen:?}");
}

/// Where the screen is too small for the table the window takes the whole room and the table
/// scrolls: every column stays reachable.
#[test]
fn the_inputs_window_stays_on_a_small_screen_at_the_owners_zoom() {
    let language = Language::German;
    // The menu that opens the window does not fit at this zoom: zoom in with the window open.
    let mut harness = inputs_harness(language, SMALLEST_WINDOW, 100);
    for _ in 0..3 {
        harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::Plus);
        harness.run_steps(SETTLE_FRAMES);
    }
    assert!((harness.ctx.zoom_factor() - 1.3).abs() < 0.001);
    let screen = harness.ctx.content_rect();
    let window = inputs_window(&harness);
    assert!(
        window.right() <= screen.right() + 0.5,
        "{window:?} in {screen:?}"
    );
    let level = format!("AUX2 {}", tr(language, Text::InputsLevel));
    harness.get_by_label(&level).scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    let level = harness.get_by_label(&level).rect();
    assert!(
        level.right() <= window.right() && level.left() >= window.left(),
        "the level is at {level:?}, the window at {window:?}"
    );
}

/// What the app does with the volume actions of the frame just drawn, at `now`: the values the
/// throttle let through go out first, then the frame's actions. Each volume sent is added to
/// `wire` with its request, in the order it went out.
fn send_frame_volumes(
    harness: &mut Harness<'_, Fixture>,
    now: f64,
    wire: &mut Vec<(RequestId, f32)>,
) {
    let actions = take_actions(harness);
    let model = &mut harness.state_mut().devices[0];
    let mut sent = model.tick(now, false);
    for (_, action) in actions {
        if let Outcome::Send(command, request) =
            model.submit(&action, Origin::Click, now, CLOCK, false)
        {
            sent.push((request, command));
        }
    }
    for (request, command) in sent {
        if let denon_core::Command::SetVolume { volume, .. } = command {
            wire.push((request, volume.decibels()));
        }
    }
}

/// The receiver confirms `request` and reports `decibels` for `zone`.
fn echo_volume(harness: &mut Harness<'_, Fixture>, zone: Zone, request: RequestId, decibels: f32) {
    let model = &mut harness.state_mut().devices[0];
    model.on_result(request, Ok(()));
    let reported = match zone {
        Zone::Main => &mut model.state.main.volume,
        Zone::Zone2 => &mut model.state.zone2.volume,
    };
    *reported = Some(volume(decibels));
}

/// The volume the receiver ends on: the last value sent once the throttle let everything out.
fn final_volume(
    harness: &mut Harness<'_, Fixture>,
    now: f64,
    wire: &mut Vec<(RequestId, f32)>,
) -> f32 {
    send_frame_volumes(harness, now, wire);
    wire.last().expect("a volume was sent").1
}

/// Sets the first volume slider of the tab shown as a screen reader does, in one frame.
fn set_slider(harness: &mut Harness<'_, Fixture>, decibels: f32) {
    harness
        .get_all_by_role(Role::Slider)
        .next()
        .expect("a volume slider")
        .set_value_accesskit(f64::from(decibels));
    harness.step();
}

/// The slider started each frame at the reported volume: back on it before the waiting value
/// went out, the waiting value went out instead of the one the slider was left on.
#[test]
fn volume_returned_to_the_reported_step_before_the_next_send_ends_there() {
    let mut ends = Vec::new();
    for zone in [Zone::Main, Zone::Zone2] {
        let mut state = playing_state();
        state.main.volume = Some(volume(-40.0));
        state.zone2.volume = Some(volume(-40.0));
        let mut harness = harness(vec![device(LIVING_ROOM, 2, true, state)], WIDE);
        if zone == Zone::Zone2 {
            open_tab(&mut harness, Text::TabZone2);
        }
        let mut wire = Vec::new();
        set_slider(&mut harness, -30.0);
        send_frame_volumes(&mut harness, 0.0, &mut wire);
        let (first, _) = wire[0];
        echo_volume(&mut harness, zone, first, -30.0);
        set_slider(&mut harness, -28.0);
        send_frame_volumes(&mut harness, 0.016, &mut wire);
        set_slider(&mut harness, -30.0);
        send_frame_volumes(&mut harness, 0.032, &mut wire);
        ends.push((zone, final_volume(&mut harness, 0.11, &mut wire)));
    }
    assert_eq!(ends, [(Zone::Main, -30.0), (Zone::Zone2, -30.0)]);
}

/// The value sent last never answered: back on the reported step, the receiver stayed on it.
#[test]
fn volume_returned_to_the_reported_step_while_the_last_send_is_unanswered_ends_there() {
    let mut state = playing_state();
    state.main.volume = Some(volume(-40.0));
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, state)], WIDE);
    let mut wire = Vec::new();
    set_slider(&mut harness, -30.0);
    send_frame_volumes(&mut harness, 0.0, &mut wire);
    let (first, _) = wire[0];
    echo_volume(&mut harness, Zone::Main, first, -30.0);
    set_slider(&mut harness, -28.0);
    send_frame_volumes(&mut harness, 0.12, &mut wire);
    assert_eq!(wire.len(), 2, "{wire:?}");
    set_slider(&mut harness, -30.0);
    send_frame_volumes(&mut harness, 0.14, &mut wire);
    assert_eq!(
        final_volume(&mut harness, 0.25, &mut wire),
        -30.0,
        "{wire:?}"
    );
}

/// A screen reader sets the volume away and back to the reported value within one send
/// interval: the value in between went out last.
#[test]
fn volume_set_back_to_the_reported_value_by_a_screen_reader_ends_there() {
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, playing_state())], WIDE);
    let mut wire = Vec::new();
    for (now, decibels) in [(0.0, -25.0), (0.016, -5.0), (0.032, -30.0)] {
        set_slider(&mut harness, decibels);
        send_frame_volumes(&mut harness, now, &mut wire);
    }
    assert_eq!(
        final_volume(&mut harness, 0.11, &mut wire),
        -30.0,
        "{wire:?}"
    );
}

/// A key step started from the reported volume, not from the step before it that had no echo
/// yet: right then left ended half a decibel below the start.
#[test]
fn volume_keys_right_then_left_before_the_echo_end_at_the_start() {
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, playing_state())], WIDE);
    harness.get_by_role(Role::Slider).focus();
    // egui keeps the arrows for the slider only from the second frame with focus on.
    harness.run_steps(2);
    let mut wire = Vec::new();
    for (now, key) in [(0.0, Key::ArrowRight), (0.016, Key::ArrowLeft)] {
        harness.key_press(key);
        harness.step();
        send_frame_volumes(&mut harness, now, &mut wire);
    }
    assert_eq!(
        final_volume(&mut harness, 0.11, &mut wire),
        -30.0,
        "{wire:?}"
    );
}

/// A fast flick far up and back to the reported volume while the first value had no answer:
/// the flick's top went out and the receiver ended over 30 dB louder than released.
#[test]
fn volume_dragged_back_to_the_reported_step_after_an_unanswered_flick_ends_there() {
    let mut state = playing_state();
    state.main.volume = Some(volume(-40.0));
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, state)], WIDE);
    let rect = harness.get_by_role(Role::Slider).rect();
    let centre = rect.center();
    let start = Pos2::new(centre.x + 0.12 * rect.width(), centre.y);
    let loud = Pos2::new(centre.x + 0.38 * rect.width(), centre.y);
    let mut wire = Vec::new();
    harness.hover_at(start);
    harness.run_steps(2);
    harness.drag_at(start);
    harness.step();
    send_frame_volumes(&mut harness, 0.0, &mut wire);
    harness.hover_at(loud);
    harness.step();
    send_frame_volumes(&mut harness, 0.016, &mut wire);
    harness.hover_at(centre);
    harness.step();
    send_frame_volumes(&mut harness, 0.032, &mut wire);
    harness.drop_at(centre);
    harness.step();
    send_frame_volumes(&mut harness, 0.048, &mut wire);
    assert_eq!(
        final_volume(&mut harness, 0.11, &mut wire),
        -40.0,
        "{wire:?}"
    );
}

/// The receiver reports speaker preset `preset`, as its confirmation of a switch does.
fn report_speaker_preset(model: &mut DeviceModel, preset: SpeakerPreset) {
    let detail = DeviceDetail::SpeakerPreset(preset);
    let mut state = model.state.clone();
    state.device.details.insert(detail.kind(), detail);
    model.apply(
        &Event::Changed(denon_core::Changed::DeviceDetail(detail)),
        || Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(capabilities(2, true)),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    );
}

/// A speaker setup read of every list, started and answered now.
fn read_speaker_setup(model: &mut DeviceModel) {
    let read = model.start_speaker_setup_read();
    model.answer_speaker_setup_read(read, speaker_read(Some(speaker_layout())));
}

/// On preset 1 the front left level went from -1 to 0 dB, with the speaker setup read.
fn with_front_left_level_change() -> (DeviceModel, u64) {
    let mut model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    let key = Channel::Known(KnownChannel::FrontLeft);
    let level = |decibels| ChannelLevel::from_decibels(decibels).expect("a level");
    model
        .state
        .speaker_setup
        .levels
        .insert(key.clone(), level(-1.0));
    read_speaker_setup(&mut model);
    let change = Action::SpeakerLevel {
        channel: KnownChannel::FrontLeft,
        decibels: 0.0,
    };
    let entry = confirmed_change(&mut model, &change, 0.0);
    model.state.speaker_setup.levels.insert(key, level(0.0));
    (model, entry)
}

fn front_left_level(decibels: f32) -> Action {
    Action::SpeakerLevel {
        channel: KnownChannel::FrontLeft,
        decibels,
    }
}

/// Sends the switch to preset 2; its confirmation is still to come.
fn switch_to_preset_two(model: &mut DeviceModel, now: f64) -> RequestId {
    let switch = Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two));
    let Outcome::Send(_, request) = model.submit(&switch, Origin::Click, now, CLOCK, false) else {
        panic!("the preset switch is sent");
    };
    request
}

/// The preset switch was still on its way: the undo read and wrote the speaker setup of
/// whichever preset the receiver had loaded by then.
#[test]
fn speaker_undo_waits_while_a_preset_switch_is_pending() {
    use denon_desktop::appearance::VolumeScale;
    use denon_desktop::model::history::UndoPlan;
    let (mut model, entry) = with_front_left_level_change();
    switch_to_preset_two(&mut model, 3.0);
    let waiting = UndoPlan::Blocked(Text::HistoryUndoWaiting);
    for read_done in [false, true] {
        let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, read_done);
        assert_eq!(plan, waiting, "read done: {read_done}");
    }
}

/// An undo decided before the preset switch went out still sent its speaker value into the
/// switch.
#[test]
fn speaker_undo_started_during_a_preset_switch_sends_nothing() {
    use denon_desktop::appearance::VolumeScale;
    use denon_desktop::model::history::UndoPlan;
    let (mut model, entry) = with_front_left_level_change();
    let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, true);
    assert_eq!(plan, UndoPlan::Send(vec![front_left_level(-1.0)]));
    let decided = model.undo_decided(entry);
    switch_to_preset_two(&mut model, 3.0);
    let outcome = model.start_undo(
        entry,
        vec![front_left_level(-1.0)],
        decided,
        3.1,
        CLOCK,
        false,
    );
    assert!(!matches!(outcome, Some(Outcome::Send(..))), "{outcome:?}");
}

/// Only the first action of a speaker value was checked: the next one of an undo under way
/// went out while the preset switch was on its way.
#[test]
fn speaker_undo_under_way_sends_no_next_action_during_a_preset_switch() {
    let (mut model, entry) = with_front_left_level_change();
    let decided = model.undo_decided(entry);
    let actions = vec![front_left_level(-0.5), front_left_level(-1.0)];
    let outcome = model.start_undo(entry, actions, decided, 3.0, CLOCK, false);
    let Some(Outcome::Send(_, first)) = outcome else {
        panic!("the first action is sent, not {outcome:?}");
    };
    switch_to_preset_two(&mut model, 3.1);
    model.on_result(first, Ok(()));
    let next = model.next_undo(3.2, CLOCK, false);
    assert_eq!(next, None);
}

/// A read answered before the receiver confirmed the preset counted as the values of that
/// preset, though it may hold the preset before.
#[test]
fn speaker_undo_after_a_preset_switch_reads_again() {
    use denon_desktop::appearance::VolumeScale;
    use denon_desktop::model::history::{UndoPlan, UndoRead};
    let mut model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two));
    let key = Channel::Known(KnownChannel::FrontLeft);
    let level = |decibels| ChannelLevel::from_decibels(decibels).expect("a level");
    model
        .state
        .speaker_setup
        .levels
        .insert(key.clone(), level(-1.0));
    read_speaker_setup(&mut model);
    let entry = confirmed_change(&mut model, &front_left_level(0.0), 0.0);
    model.state.speaker_setup.levels.insert(key, level(0.0));
    report_speaker_preset(&mut model, SpeakerPreset::One);
    let switch = switch_to_preset_two(&mut model, 5.0);
    read_speaker_setup(&mut model);
    model.on_result(switch, Ok(()));
    report_speaker_preset(&mut model, SpeakerPreset::Two);
    let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, true);
    assert_eq!(plan, UndoPlan::Read(UndoRead::SpeakerSetup));
}

/// Two edits of one speaker value within the grouping time merged into one entry although the
/// preset changed between them; that entry could not be taken back.
#[test]
fn speaker_edits_on_two_presets_are_two_entries() {
    let mut model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    let key = Channel::Known(KnownChannel::FrontLeft);
    let level = |decibels| ChannelLevel::from_decibels(decibels).expect("a level");
    let mut entries = Vec::new();
    for (now, preset, after) in [
        (0.0, SpeakerPreset::One, 0.0),
        (1.5, SpeakerPreset::Two, 0.5),
    ] {
        report_speaker_preset(&mut model, preset);
        read_speaker_setup(&mut model);
        model
            .state
            .speaker_setup
            .levels
            .insert(key.clone(), level(-1.0));
        entries.push(confirmed_change(&mut model, &front_left_level(after), now));
        model
            .state
            .speaker_setup
            .levels
            .insert(key.clone(), level(after));
    }
    assert_ne!(entries[0], entries[1]);
}

/// The same for two distance edits made while the receiver used two distance units.
#[test]
fn speaker_distance_edits_in_two_units_are_two_entries() {
    let mut model = with_speaker_setup(Some(speaker_layout()));
    let mut entries = Vec::new();
    for (now, unit, raw) in [
        (0.0, DistanceUnit::Milliseconds, 320),
        (1.5, DistanceUnit::Metres, 330),
    ] {
        let layout = SpeakerLayout {
            unit,
            ..speaker_layout()
        };
        model.speaker_setup_details = Some(speaker_read(Some(layout)));
        let change = Action::SpeakerDistance {
            channel: KnownChannel::Center,
            raw,
        };
        entries.push(confirmed_change(&mut model, &change, now));
        model
            .state
            .speaker_setup
            .distances
            .insert(Channel::Known(KnownChannel::Center), raw);
    }
    assert_ne!(entries[0], entries[1]);
}

fn unconfirmed(command: &str) -> denon_core::Error {
    denon_core::Error::Unconfirmed {
        command: command.to_owned(),
    }
}

/// The number the volume slider holds.
fn slider_value(harness: &Harness<'_, Fixture>) -> Option<f64> {
    harness
        .get_all_by_role(Role::Slider)
        .next()
        .expect("a volume slider")
        .accesskit_node()
        .numeric_value()
}

/// A read answered before the switch went out holds the preset before it.
#[test]
fn speaker_undo_after_a_switch_sent_after_its_read_reads_again() {
    use denon_desktop::appearance::VolumeScale;
    use denon_desktop::model::history::{UndoPlan, UndoRead};
    let mut model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two));
    let key = Channel::Known(KnownChannel::FrontLeft);
    let level = |decibels| ChannelLevel::from_decibels(decibels).expect("a level");
    model
        .state
        .speaker_setup
        .levels
        .insert(key.clone(), level(-1.0));
    read_speaker_setup(&mut model);
    let entry = confirmed_change(&mut model, &front_left_level(0.0), 0.0);
    model.state.speaker_setup.levels.insert(key, level(0.0));
    report_speaker_preset(&mut model, SpeakerPreset::One);
    read_speaker_setup(&mut model);
    let switch = switch_to_preset_two(&mut model, 5.0);
    report_speaker_preset(&mut model, SpeakerPreset::Two);
    model.on_result(switch, Ok(()));
    let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, true);
    assert_eq!(plan, UndoPlan::Read(UndoRead::SpeakerSetup));
}

/// A read made while a switch was on its way may hold either preset, also when the switch
/// then failed without a report.
#[test]
fn speaker_undo_after_a_read_during_a_failed_switch_reads_again() {
    use denon_desktop::appearance::VolumeScale;
    use denon_desktop::model::history::{UndoPlan, UndoRead};
    let (mut model, entry) = with_front_left_level_change();
    let switch = switch_to_preset_two(&mut model, 3.0);
    read_speaker_setup(&mut model);
    model.on_result(switch, Err(unconfirmed("SPPR 2")));
    let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, true);
    assert_eq!(plan, UndoPlan::Read(UndoRead::SpeakerSetup));
}

/// The core hands a result over before the event that reports the new preset can arrive: a
/// confirmed switch without its report is still on its way.
#[test]
fn speaker_undo_waits_for_the_preset_report_after_the_switch_is_confirmed() {
    use denon_desktop::appearance::VolumeScale;
    use denon_desktop::model::history::UndoPlan;
    let (mut model, entry) = with_front_left_level_change();
    let switch = switch_to_preset_two(&mut model, 3.0);
    model.on_result(switch, Ok(()));
    let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, false);
    assert_eq!(plan, UndoPlan::Blocked(Text::HistoryUndoWaiting));
    report_speaker_preset(&mut model, SpeakerPreset::Two);
    let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, false);
    assert_eq!(
        plan,
        UndoPlan::Blocked(Text::HistoryReasonOtherSpeakerSetup)
    );
}

/// A speaker setup edit went out while a preset switch was on its way, into whichever preset
/// the receiver had loaded by then.
#[test]
fn speaker_setup_edit_during_a_preset_switch_is_held() {
    let (mut model, _) = with_front_left_level_change();
    switch_to_preset_two(&mut model, 3.0);
    let edit = model.submit(&front_left_level(0.5), Origin::Click, 3.1, CLOCK, false);
    assert_eq!(edit, Outcome::Dropped);
}

/// A failed or given-up volume and a volume step end the slider's own value: it shows the
/// receiver's again.
#[test]
fn volume_slider_shows_the_report_once_its_value_failed_or_a_step_went_out() {
    let mut state = playing_state();
    state.main.volume = Some(volume(-40.0));
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, state)], WIDE);
    let mut wire = Vec::new();
    set_slider(&mut harness, -28.0);
    send_frame_volumes(&mut harness, 0.0, &mut wire);
    let (failed, _) = wire[0];
    harness.state_mut().devices[0].on_result(failed, Err(unconfirmed("MV52")));
    harness.step();
    assert_eq!(harness.state().devices[0].volume_intent(Zone::Main), None);
    assert_eq!(slider_value(&harness), Some(-40.0), "after a failure");

    set_slider(&mut harness, -28.0);
    send_frame_volumes(&mut harness, 1.0, &mut wire);
    let given_up = 1.0 + PENDING_TIMEOUT_SECONDS;
    send_frame_volumes(&mut harness, given_up, &mut wire);
    harness.step();
    assert_eq!(harness.state().devices[0].volume_intent(Zone::Main), None);
    assert_eq!(slider_value(&harness), Some(-40.0), "after giving up");

    let now = given_up + 1.0;
    set_slider(&mut harness, -28.0);
    send_frame_volumes(&mut harness, now, &mut wire);
    let (confirmed, _) = *wire.last().expect("the third value");
    let step = Action::StepVolume {
        zone: Zone::Main,
        up: true,
    };
    let model = &mut harness.state_mut().devices[0];
    // Confirmed without its report yet; a step waits for the confirmation.
    model.on_result(confirmed, Ok(()));
    assert!(matches!(
        model.submit(&step, Origin::Click, now + 0.2, CLOCK, false),
        Outcome::Send(..)
    ));
    harness.step();
    assert_eq!(harness.state().devices[0].volume_intent(Zone::Main), None);
    assert_eq!(slider_value(&harness), Some(-40.0), "after a step");
}

/// The core hands a result over before the event with the receiver's value can arrive: the
/// slider fell back to the old report and a move back to it sent nothing.
#[test]
fn volume_slider_stays_on_a_confirmed_value_until_it_is_reported() {
    let mut state = playing_state();
    state.main.volume = Some(volume(-40.0));
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, state)], WIDE);
    let mut wire = Vec::new();
    set_slider(&mut harness, -30.0);
    send_frame_volumes(&mut harness, 0.0, &mut wire);
    let (first, _) = wire[0];
    harness.state_mut().devices[0].on_result(first, Ok(()));
    harness.step();
    assert_eq!(slider_value(&harness), Some(-30.0));
    set_slider(&mut harness, -40.0);
    send_frame_volumes(&mut harness, 0.016, &mut wire);
    assert_eq!(
        final_volume(&mut harness, 0.11, &mut wire),
        -40.0,
        "{wire:?}"
    );
}

/// A screen reader heard the reported volume as text beside the slider's own number.
#[test]
fn volume_slider_reads_the_value_on_its_way_as_text() {
    let mut state = playing_state();
    state.main.volume = Some(volume(-40.0));
    let mut harness = harness(vec![device(LIVING_ROOM, 1, true, state)], WIDE);
    let mut wire = Vec::new();
    set_slider(&mut harness, -30.0);
    send_frame_volumes(&mut harness, 0.0, &mut wire);
    harness.step();
    let slider = harness
        .get_all_by_role(Role::Slider)
        .next()
        .expect("slider");
    let node = slider.accesskit_node();
    assert_eq!(node.numeric_value(), Some(-30.0));
    assert_eq!(node.value().as_deref(), Some("-30.0 dB"));
}

/// A volume drag that crossed a speaker preset switch became two entries.
#[test]
fn volume_changes_across_a_preset_switch_are_one_entry() {
    let mut model = with_device_detail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
    let first = confirmed_change(&mut model, &main_volume(-28.0), 0.0);
    model.state.main.volume = Some(volume(-28.0));
    report_speaker_preset(&mut model, SpeakerPreset::Two);
    let second = confirmed_change(&mut model, &main_volume(-26.0), 1.0);
    assert_eq!(first, second);
}

/// The receiver connection dropped while the dialog was open.
fn lose_connection(harness: &mut Harness<'_, Fixture>) {
    let lost = || -> Snapshot { unreachable!("connection events carry no state") };
    harness.state_mut().devices[0].apply(&Event::Connection(ConnectionState::Disconnected), lost);
    harness.run_steps(SETTLE_FRAMES);
}

/// The dialog showed live controls whose clicks `decide` dropped without a word.
#[test]
fn speaker_setup_controls_are_greyed_and_explained_while_unreachable() {
    let mut harness = harness(vec![with_speaker_setup(Some(speaker_layout()))], WIDE);
    open_speaker_setup(&mut harness);
    let level = row_label(KnownChannel::FrontLeft, Text::SpeakerLevel);
    assert_eq!(buttons_in_row(&harness, &level), vec![false, false]);
    lose_connection(&mut harness);
    assert_eq!(buttons_in_row(&harness, &level), vec![true, true]);
    let reasons = harness
        .get_all_by_label(english(Text::Reconnecting))
        .count();
    assert_eq!(reasons, 2, "on the dashboard and in the window");
}

/// A speaker setup change during a preset switch was dropped by `decide` without a word.
#[test]
fn speaker_setup_controls_are_greyed_and_explained_during_a_preset_switch() {
    let mut harness = harness(vec![with_speaker_setup(Some(speaker_layout()))], WIDE);
    open_speaker_setup(&mut harness);
    switch_to_preset_two(&mut harness.state_mut().devices[0], 3.0);
    harness.run_steps(SETTLE_FRAMES);
    let level = row_label(KnownChannel::FrontLeft, Text::SpeakerLevel);
    assert_eq!(buttons_in_row(&harness, &level), vec![true, true]);
    assert!(
        harness
            .query_by_label(english(Text::SpeakerSetupSwitching))
            .is_some()
    );
}

#[test]
fn library_controls_are_greyed_and_explained_while_unreachable() {
    let mut harness = library_harness(playing_state(), read_favourites(&["Morning"]));
    let disabled = |harness: &Harness<'_, Fixture>, label: &str| {
        harness.get_by_label(label).accesskit_node().is_disabled()
    };
    assert!(!disabled(&harness, "Morning"));
    lose_connection(&mut harness);
    assert!(disabled(&harness, "Morning"), "the favourite");
    assert!(disabled(&harness, english(Text::LibraryRefresh)), "Refresh");
    assert!(disabled(&harness, english(Text::LibraryPlaylists)), "a tab");
    assert!(!disabled(&harness, english(Text::Close)), "Close stays");
    let reasons = harness
        .get_all_by_label(english(Text::Reconnecting))
        .count();
    assert_eq!(reasons, 2, "on the dashboard and in the window");
}

#[test]
fn the_sources_tab_is_greyed_while_unreachable() {
    let view = SourcesView::Sources {
        sources: vec![music_source(
            TUNEIN_SOURCE,
            "TuneIn",
            MusicSourceKind::Service,
        )],
        state: ReadState::Read,
    };
    let mut harness = sources_harness(playing_state(), view);
    lose_connection(&mut harness);
    assert!(
        harness
            .get_by_label("TuneIn")
            .accesskit_node()
            .is_disabled()
    );
}

/// HEOS has more after a first page whose entries could not be used; "no entries" hid them.
#[test]
fn a_level_whose_first_page_had_no_usable_entry_offers_the_next_page() {
    let mut view = read_level(trending(), Vec::new(), 1);
    if let SourcesView::Level { next, .. } = &mut view {
        *next = 2;
    }
    let mut harness = sources_harness(playing_state(), view);
    let empty = harness.query_by_label(english(Text::SourcesNoEntries));
    assert!(empty.is_none());
    harness.get_by_label(english(Text::SourcesLoadMore)).click();
    harness.run_steps(SETTLE_FRAMES);
    let next_page = SourcesRead::Level {
        location: trending(),
        start: 2,
    };
    assert_eq!(take_sources_read(&mut harness), Some(next_page));
}

#[test]
fn a_queue_whose_first_page_had_no_usable_row_is_read_on() {
    let harness = queue_harness(0, 60);
    assert!(harness.query_by_label(english(Text::QueueEmpty)).is_none());
    assert!(asked_to_read_the_queue(&harness));
}

#[test]
fn a_library_page_without_usable_entries_counts_those_left() {
    let view = LibraryView::Read(LibrarySection::Favourites, favourites_page(&[], 20));
    let harness = library_harness(playing_state(), view);
    assert!(
        harness
            .query_by_label(english(Text::LibraryEmpty))
            .is_none()
    );
    let left = format!("+ 20 {}", english(Text::QueueMore));
    assert!(harness.query_by_label(&left).is_some());
}

fn overview_group(title: &str, entries: &[(&str, &str)]) -> OverviewGroup {
    OverviewGroup {
        title: title.to_owned(),
        value_headings: Vec::new(),
        entries: entries
            .iter()
            .map(|(label, value)| OverviewEntry {
                label: (*label).to_owned(),
                indentation: 0,
                values: vec![(*value).to_owned()],
            })
            .collect(),
        groups: Vec::new(),
    }
}

/// A page like the receiver's: the speakers with a table per preset, wider than a small
/// window; every other area with one card.
fn overview_page(area: OverviewArea) -> OverviewPage {
    let groups = match area {
        OverviewArea::Speakers => (1..=4)
            .map(|preset| {
                let levels = [
                    ("Front left speaker", "0.0 dB"),
                    ("Front right speaker", "0.0 dB"),
                    ("Centre", "0.0 dB"),
                    ("Subwoofer", "+3.0 dB"),
                ];
                overview_group(&format!("Speaker preset {preset}"), &levels)
            })
            .collect(),
        OverviewArea::Audio => vec![overview_group(
            "Volume",
            &[("Limit", "Off"), ("Power On Level", "Last")],
        )],
        _ => vec![overview_group("Values", &[("First", "1"), ("Second", "2")])],
    };
    let area = OverviewGroup {
        groups: vec![
            OverviewGroup {
                groups,
                ..overview_group("Levels", &[])
            },
            overview_group("Other", &[("Third", "3"), ("Fourth", "4")]),
        ],
        ..overview_group("Area", &[])
    };
    OverviewPage { groups: vec![area] }
}

/// `living_room` with the overview's pages answered up to and without `until`, which is read;
/// all of them with `None`.
fn with_overview(until: Option<OverviewArea>) -> DeviceModel {
    let mut model = living_room();
    read_overview(&mut model, until);
    model
}

fn read_overview(model: &mut DeviceModel, until: Option<OverviewArea>) {
    let mut next = model.setup_overview.start(true);
    while let Some(read) = next.filter(|read| Some(read.area) != until) {
        let page = overview_page(read.area);
        next = model.setup_overview.answer(read, Ok(page), true);
    }
}

fn offline_overview(until: OverviewArea) -> DeviceModel {
    let mut model = with_overview(Some(until));
    let read = OverviewRead {
        round: 1,
        area: until,
    };
    let lost = Err(Error::Connection("lost".to_owned()));
    model.setup_overview.answer(read, lost, false);
    model.connection = ConnectionState::Disconnected;
    model
}

/// Opens the overview; its read is the app's to start, the model was read before.
fn open_overview(harness: &mut Harness<'_, Fixture>) {
    harness
        .get_by_role_and_label(Role::Button, english(Text::OverviewOpen))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness.state_mut().dashboard.take_overview_read_request();
}

fn overview_harness(model: DeviceModel) -> Harness<'static, Fixture> {
    let mut harness = harness(vec![model], WIDE);
    open_overview(&mut harness);
    harness
}

fn overview_shown(harness: &Harness<'_, Fixture>) -> bool {
    harness
        .query_by_label(english(Text::OverviewTitle))
        .is_some()
}

fn choose_section(harness: &mut Harness<'_, Fixture>, name: &str) {
    harness.get_by_role_and_label(Role::Tab, name).click();
    harness.run_steps(SETTLE_FRAMES);
}

fn type_into_search(harness: &mut Harness<'_, Fixture>, text: &str) {
    harness.event(eframe::egui::Event::Text(text.to_owned()));
    harness.run_steps(SETTLE_FRAMES);
}

/// The receiver's web interface has no pages for it (X3600H).
#[test]
fn the_overview_is_left_out_where_the_receiver_has_no_pages_for_it() {
    let mut model = living_room();
    model.state.device.offers_setup_overview = Some(false);
    let harness = harness(vec![model], WIDE);
    let open = english(Text::OverviewOpen);
    assert!(harness.query_by_label(open).is_none());
}

#[test]
fn overview_opens_from_the_header_and_asks_for_a_read() {
    let mut harness = harness(vec![living_room()], WIDE);
    harness
        .get_by_role_and_label(Role::Button, english(Text::OverviewOpen))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(overview_shown(&harness));
    let dashboard = &mut harness.state_mut().dashboard;
    assert_eq!(
        dashboard.take_overview_read_request(),
        Some((LIVING_ROOM.to_owned(), OverviewScope::All))
    );
    assert_eq!(dashboard.take_overview_close(), None);
}

#[test]
fn overview_shows_the_read_areas_while_the_others_are_read() {
    let mut harness = overview_harness(with_overview(Some(OverviewArea::Network)));
    let progress = format!("{} 3/7", english(Text::OverviewReading));
    assert!(harness.query_by_label(&progress).is_some());
    choose_section(&mut harness, "Network, reading");
    let reading = harness.query_by_label(english(Text::OverviewReading));
    assert!(reading.is_some());
    choose_section(&mut harness, "Audio");
    for shown in [
        "Levels",
        "Limit",
        "Off",
        "Audio",
        "Inputs",
        "Speakers, reading",
    ] {
        let found = harness.query_all_by_label(shown).next();
        assert!(found.is_some(), "{shown}");
    }
    choose_section(&mut harness, "Speakers, reading");
    let takes_long = harness.query_by_label(english(Text::OverviewReadingSpeakers));
    assert!(takes_long.is_some());
    assert!(harness.query_by_label("Limit").is_none());
}

#[test]
fn overview_areas_are_chosen_with_the_keyboard() {
    let mut harness = overview_harness(with_overview(None));
    let entry = harness.get_by_role_and_label(Role::Tab, "Speakers");
    assert_eq!(entry.accesskit_node().toggled(), Some(Toggled::False));
    entry.focus();
    harness.run_steps(SETTLE_FRAMES);
    harness.key_press(Key::Enter);
    harness.run_steps(SETTLE_FRAMES);
    let entry = harness.get_by_role_and_label(Role::Tab, "Speakers");
    assert_eq!(entry.accesskit_node().toggled(), Some(Toggled::True));
    assert!(harness.query_by_label("Speaker preset 4").is_some());
}

#[test]
fn overview_names_what_could_not_be_read() {
    let mut model = with_overview(Some(OverviewArea::Account));
    let mut answer = |area, error| {
        let read = OverviewRead { round: 1, area };
        model.setup_overview.answer(read, Err(error), true)
    };
    answer(OverviewArea::Account, Error::Unsupported("gone".to_owned()));
    answer(OverviewArea::General, Error::Malformed("odd".to_owned()));
    let mut harness = overview_harness(model);
    choose_section(&mut harness, "General, not read");
    let failed = english(Text::OverviewFailed);
    assert!(harness.query_by_label_contains(failed).is_some());
    // The network itself was read; only the account is missing.
    choose_section(&mut harness, "Network, not read");
    let partly = english(Text::OverviewPartlyFailed);
    assert!(harness.query_by_label_contains(partly).is_some());
    assert!(harness.query_by_label("First").is_some());
}

#[test]
fn overview_says_that_values_it_could_not_read_again_are_old() {
    let mut model = with_overview(None);
    let first = model.setup_overview.start(true).expect("the first page");
    let gone = Err(Error::Unsupported("gone".to_owned()));
    model.setup_overview.answer(first, gone, true);
    let mut harness = overview_harness(model);
    choose_section(&mut harness, "Audio, not read");
    assert!(harness.query_by_label("Limit").is_some());
    let old = "This area could not be fully read again. Some values may be from before.";
    assert!(harness.query_by_label_contains(old).is_some());
}

/// The field has the keyboard at once; the list counts the hits of every area read.
#[test]
fn overview_search_shows_the_hits_and_marks_the_areas() {
    let mut harness = overview_harness(with_overview(None));
    let field = harness.get_by_role_and_label(Role::TextInput, english(Text::OverviewSearch));
    assert!(field.is_focused());
    type_into_search(&mut harness, "LIMIT");
    assert!(harness.query_by_label("Limit").is_some());
    assert!(harness.query_by_label("Power On Level").is_none());
    for entry in ["Audio, 1 match", "Video, 0 matches"] {
        let found = harness.query_by_role_and_label(Role::Tab, entry);
        assert!(found.is_some(), "{entry}");
    }
    choose_section(&mut harness, "Video, 0 matches");
    assert!(
        harness
            .query_by_label(english(Text::OverviewNothingFound))
            .is_some()
    );
}

/// `living_room` with Account unread, General unread, and Video read before but not again.
fn with_failed_areas() -> DeviceModel {
    let mut model = living_room();
    read_overview(&mut model, Some(OverviewArea::Account));
    let gone = || Err(Error::Unsupported("gone".to_owned()));
    for area in [OverviewArea::Account, OverviewArea::General] {
        let read = OverviewRead { round: 1, area };
        model.setup_overview.answer(read, gone(), true);
    }
    let mut next = model.setup_overview.start(true);
    while let Some(read) = next {
        let result = match read.area {
            OverviewArea::Video | OverviewArea::Account | OverviewArea::General => gone(),
            area => Ok(overview_page(area)),
        };
        next = model.setup_overview.answer(read, result, true);
    }
    model
}

/// The count of hits took the place of the failure: an area nobody could read looked searched,
/// with nothing found.
#[test]
fn overview_search_keeps_the_mark_of_areas_that_could_not_be_read() {
    let mut harness = overview_harness(with_failed_areas());
    type_into_search(&mut harness, "first");
    for entry in [
        "Audio, 0 matches",
        "Video, not read, 1 match",
        "Network, not read, 1 match",
        "General, not read",
    ] {
        let found = harness.query_by_role_and_label(Role::Tab, entry);
        assert!(found.is_some(), "{entry}");
    }
    let painted = painted_texts(&harness);
    assert!(painted.contains("! 1"), "{painted}");
}

/// Where a part could not be read, nothing found there does not mean nothing is there.
#[test]
fn overview_search_says_not_read_instead_of_no_match() {
    let mut harness = overview_harness(with_failed_areas());
    type_into_search(&mut harness, "nowhere");
    for (entry, reason) in [
        ("Video, not read, 0 matches", Text::OverviewEarlierValues),
        ("Network, not read, 0 matches", Text::OverviewPartlyFailed),
        ("General, not read", Text::OverviewFailed),
    ] {
        choose_section(&mut harness, entry);
        let shown = harness.query_by_label_contains(english(reason));
        assert!(shown.is_some(), "{entry}");
        let no_match = harness.query_by_label(english(Text::OverviewNothingFound));
        assert!(no_match.is_none(), "{entry}");
    }
}

/// A screen reader reads one cell at a time, without the headings beside and above it.
#[test]
fn overview_cells_name_their_row_and_column() {
    let preset = |title: &str, connection: &str| OverviewGroup {
        title: title.to_owned(),
        value_headings: vec!["Setup".to_owned(), "Connection".to_owned()],
        entries: vec![OverviewEntry {
            label: "Front".to_owned(),
            indentation: 0,
            values: vec!["Yes".to_owned(), connection.to_owned()],
        }],
        groups: Vec::new(),
    };
    let layout = OverviewGroup {
        groups: vec![preset("Preset 1", "Pre-out"), preset("Preset 2", "---")],
        ..overview_group("Layout", &[])
    };
    let mut model = living_room();
    let first = model.setup_overview.start(true).expect("the first page");
    let area = OverviewGroup {
        groups: vec![layout],
        ..overview_group("Area", &[])
    };
    let page = OverviewPage { groups: vec![area] };
    let second = model.setup_overview.answer(first, Ok(page), true);
    let levels = overview_page(OverviewArea::Speakers);
    model
        .setup_overview
        .answer(second.expect("the second page"), Ok(levels), true);
    let mut harness = overview_harness(model);
    for cell in [
        "Front, Preset 1, Connection: Pre-out",
        "Front, Preset 2, Setup: Yes",
        "Front, Preset 2, Connection: –",
    ] {
        assert!(harness.query_by_label(cell).is_some(), "{cell}");
    }
    choose_section(&mut harness, "Video");
    let level = "Subwoofer, Speaker preset 3: +3.0 dB";
    assert!(harness.query_by_label(level).is_some());
}

/// The receiver's long titles broke into two lines over one slot and into three over the next,
/// so the headings of one table stood at different heights.
#[test]
fn overview_headings_of_dirac_slots_have_two_lines_and_one_top() {
    let slots = [
        "Dirac Live : Aus",
        "Dirac Live : Sub_Support (Slot1) - Active Room Treatment",
        "Dirac Live : Sub_Support (Slot2) - Active Room Treatment",
    ];
    let distances = [("Front L", "0.0 ms"), ("Front R", "0.1 ms")];
    let distances = [distances.as_slice(), &[("Surround", "4.0 ms")]].concat();
    let groups = slots.map(|title| overview_group(title, &distances));
    let area = OverviewGroup {
        groups: vec![OverviewGroup {
            groups: groups.into(),
            ..overview_group("Distances", &[])
        }],
        ..overview_group("Area", &[])
    };
    let mut model = living_room();
    let first = model.setup_overview.start(true).expect("the first page");
    let page = OverviewPage { groups: vec![area] };
    model.setup_overview.answer(first, Ok(page), true);
    let harness = overview_harness(model);
    let heading = |text: &str| harness.get_by_label(text).rect();
    let off = heading(english(Text::DiracOff));
    let [one, two] = [1, 2].map(|slot| heading(&format!("Slot {slot}\nSub_Support (ART)")));
    assert_eq!([off.top(), one.top()], [two.top(); 2]);
    assert_eq!(one.height(), two.height());
    let cell = format!("Front R, {}: 0.1 ms", slots[2]);
    assert!(harness.query_by_label(&cell).is_some(), "{cell}");
}

#[test]
fn overview_closes_with_escape_and_with_its_button() {
    let close: [fn(&mut Harness<'_, Fixture>); 2] = [
        |harness| harness.key_press(Key::Escape),
        |harness| harness.get_by_label(english(Text::Close)).click(),
    ];
    for close in close {
        let mut harness = overview_harness(with_overview(None));
        type_into_search(&mut harness, "limit");
        close(&mut harness);
        harness.run_steps(SETTLE_FRAMES);
        assert!(!overview_shown(&harness));
        assert_eq!(
            harness.state_mut().dashboard.take_overview_close(),
            Some(LIVING_ROOM.to_owned())
        );
        open_overview(&mut harness);
        assert!(
            harness.query_by_label("Power On Level").is_some(),
            "opened again without the old search"
        );
    }
}

fn can_click(harness: &Harness<'_, Fixture>, button: Text) -> bool {
    let button = harness.get_by_role_and_label(Role::Button, english(button));
    !button.accesskit_node().is_disabled()
}

#[test]
fn overview_reads_again_only_when_it_can() {
    for button in [Text::OverviewReadAll, Text::OverviewReadSection] {
        let reading = overview_harness(with_overview(Some(OverviewArea::Speakers)));
        assert!(!can_click(&reading, button), "{button:?} while reading");
        let offline = overview_harness(offline_overview(OverviewArea::Speakers));
        assert!(
            !can_click(&offline, button),
            "{button:?} while not connected"
        );
        let idle = overview_harness(with_overview(None));
        assert!(can_click(&idle, button), "{button:?}");
    }
}

#[test]
fn overview_reads_everything_or_the_chosen_area_again() {
    let mut harness = overview_harness(with_overview(None));
    assert!(
        harness
            .query_by_label(english(Text::InputsReadAgain))
            .is_none()
    );
    choose_section(&mut harness, "Network");
    let network = OverviewScope::Section(OverviewSection::Network);
    for (button, scope) in [
        (Text::OverviewReadSection, network),
        (Text::OverviewReadAll, OverviewScope::All),
    ] {
        harness.get_by_label(english(button)).click();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(
            harness.state_mut().dashboard.take_overview_read_request(),
            Some((LIVING_ROOM.to_owned(), scope))
        );
    }
}

/// "0/7" would say that everything is read.
#[test]
fn overview_counts_no_areas_while_one_is_read_again() {
    let mut model = with_overview(None);
    model
        .setup_overview
        .start_section(OverviewSection::Audio, true);
    let harness = overview_harness(model);
    let reading = harness.query_by_role_and_label(Role::Tab, "Audio, reading");
    assert!(reading.is_some());
    assert!(harness.query_by_label_contains("/7").is_none());
    assert!(harness.query_by_label("Limit").is_some(), "old values stay");
}

#[test]
fn overview_keeps_what_was_read_when_the_connection_is_lost() {
    let mut harness = overview_harness(offline_overview(OverviewArea::Speakers));
    let lost = english(Text::OverviewDisconnected);
    assert!(harness.query_by_label_contains(lost).is_some());
    assert!(harness.query_by_label("Limit").is_some());
    choose_section(&mut harness, "Speakers");
    assert!(
        harness
            .query_by_label(english(Text::OverviewNotRead))
            .is_some()
    );
}

#[test]
fn overview_says_when_web_control_cannot_be_reached() {
    let mut model = living_room();
    let first = model.setup_overview.start(true).expect("the first page");
    let refused = Err(Error::Connection("refused".to_owned()));
    model.setup_overview.answer(first, refused, true);
    let harness = overview_harness(model);
    let unreachable = english(Text::OverviewUnreachable);
    assert!(harness.query_by_label_contains(unreachable).is_some());
    assert!(can_click(&harness, Text::OverviewReadAll));
    assert!(can_click(&harness, Text::OverviewReadSection));
}

#[test]
fn overview_closes_when_its_receiver_is_gone() {
    let mut harness = overview_harness(with_overview(None));
    harness.state_mut().devices = vec![device(STUDIO, 1, false, playing_state())];
    harness.run_steps(SETTLE_FRAMES);
    assert!(!overview_shown(&harness));
}

/// As with the other windows that hold no draft (device info, history): only the search field
/// keeps Ctrl+Z for itself.
#[test]
fn overview_keeps_ctrl_z_only_while_typing() {
    let mut model = with_two_changes();
    read_overview(&mut model, None);
    let mut harness = overview_harness(model);
    press_ctrl_z(&mut harness);
    assert!(sent_undos(&harness).is_empty(), "in the search field");
    harness.get_by_role_and_label(Role::Tab, "Audio").focus();
    harness.run_steps(SETTLE_FRAMES);
    press_ctrl_z(&mut harness);
    assert_eq!(sent_undos(&harness).len(), 1);
}

/// The question of an undo asked for while the overview is open lies over it.
#[test]
fn overview_lets_the_undo_question_open_over_it() {
    let mut model = living_room();
    confirmed_change(&mut model, &main_volume(-20.0), 0.0);
    model.state.main.volume = Some(volume(-25.0));
    read_overview(&mut model, None);
    let mut harness = overview_harness(model);
    harness.get_by_role_and_label(Role::Tab, "Audio").focus();
    harness.run_steps(SETTLE_FRAMES);
    press_ctrl_z(&mut harness);
    assert!(sent_undos(&harness).is_empty(), "asked first");
    harness
        .get_by_label(english(Text::HistoryUndoAnyway))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(sent_undos(&harness).len(), 1);
    assert!(overview_shown(&harness));
}

/// Nothing of the window lies outside the smallest app window, also while it reads and with a
/// long receiver name; the wide table scrolls in its card.
#[test]
fn overview_fits_the_smallest_window() {
    const LONG_NAME: &str = "Living room on the first floor beside the kitchen";
    let content = Rect::from_min_size(Pos2::ZERO, SMALLEST_WINDOW);
    for language in [Language::English, Language::German] {
        for reads_again in [false, true] {
            let mut model = device(LONG_NAME, 2, true, playing_state());
            read_overview(&mut model, None);
            if reads_again {
                model.setup_overview.start(true);
            }
            let folder = tempfile::tempdir().expect("temporary folder");
            let mut harness = harness_in(vec![model], language, SMALLEST_WINDOW, folder.path());
            let open = tr(language, Text::OverviewOpen);
            if harness.query_by_label(open).is_none() {
                harness.get_by_label(tr(language, Text::DeviceMenu)).click();
                harness.run_steps(SETTLE_FRAMES);
            }
            harness.get_by_label(open).click();
            harness.run_steps(SETTLE_FRAMES);
            let mut speakers = tr(language, Text::OverviewSpeakers).to_owned();
            if reads_again {
                speakers = format!("{speakers}, {}", tr(language, Text::OverviewMarkReading));
            }
            let speakers = speakers.as_str();
            choose_section(&mut harness, speakers);
            let case = format!("{language:?} {reads_again}");
            let controls = [
                (Role::Button, tr(language, Text::Close)),
                (Role::TextInput, tr(language, Text::OverviewSearch)),
                (Role::Tab, speakers),
                (Role::Button, tr(language, Text::OverviewReadAll)),
                (Role::Button, tr(language, Text::OverviewReadSection)),
            ];
            let mut seen: Vec<Rect> = Vec::new();
            for (role, name) in controls {
                let rect = harness.get_by_role_and_label(role, name).rect();
                assert!(content.contains_rect(rect), "{case} {name}: {rect:?}");
                assert!(
                    seen.iter()
                        .all(|other| !other.shrink(SAME_LINE).intersects(rect)),
                    "{case} {name} overlaps: {rect:?}"
                );
                seen.push(rect);
            }
            let title = harness
                .get_by_label(tr(language, Text::OverviewTitle))
                .rect();
            assert!(title.right() <= seen[1].left(), "{case}: {title:?}");
            let heading = harness.get_by_label("Speaker preset 1").rect();
            let cards = seen[2].right();
            assert!(heading.left() >= cards, "{case}: {heading:?}");
            assert!(content.contains_rect(heading), "{case}: {heading:?}");
            let last = harness.get_by_label("Speaker preset 4").rect();
            assert!(last.left() > SMALLEST_WINDOW.x / 2.0, "{case}: {last:?}");
        }
    }
}

/// Zoomed in, the German title ran under the search field; the buttons have to fit too, and the
/// name of the area beside its button.
#[test]
fn overview_fits_the_smallest_window_zoomed_in() {
    for language in Language::ALL {
        let mut model = living_room();
        read_overview(&mut model, None);
        let folder = tempfile::tempdir().expect("temporary folder");
        let size = SMALLEST_WINDOW_ZOOMED;
        let mut harness = harness_in(vec![model], language, size, folder.path());
        harness.get_by_label(tr(language, Text::DeviceMenu)).click();
        harness.run_steps(SETTLE_FRAMES);
        let open = tr(language, Text::OverviewOpen);
        harness.get_by_label(open).click();
        harness.run_steps(SETTLE_FRAMES);
        let title = harness
            .get_by_label(tr(language, Text::OverviewTitle))
            .rect();
        let name = tr(language, Text::OverviewSearch);
        let search = harness.get_by_role_and_label(Role::TextInput, name).rect();
        assert!(
            title.right() <= search.left(),
            "{language:?} {title} {search}"
        );
        for section in OverviewSection::ALL {
            let name = tr(language, section.title());
            harness
                .get_by_role_and_label(Role::Tab, name)
                .scroll_to_me();
            harness.run_steps(SETTLE_FRAMES);
            choose_section(&mut harness, name);
            let content = Rect::from_min_size(Pos2::ZERO, SMALLEST_WINDOW_ZOOMED);
            let button = |text: Text| {
                let name = tr(language, text);
                harness.get_by_role_and_label(Role::Button, name).rect()
            };
            let section_button = button(Text::OverviewReadSection);
            let heading = harness.get_by_role_and_label(Role::Label, name).rect();
            for rect in [button(Text::OverviewReadAll), section_button, heading] {
                assert!(content.contains_rect(rect), "{language:?} {name}: {rect:?}");
            }
            assert!(heading.right() <= section_button.left(), "{name}");
        }
    }
}

/// Names of growing length beside the header's buttons: the one that does not fit moves into
/// the device menu, and the overview goes first.
#[test]
fn only_the_overview_moves_into_the_menu_when_one_button_does_not_fit() {
    const LONGEST_NAME: usize = 80;
    const NAME_STEP: usize = 2;
    let mut counts = BTreeSet::new();
    for length in (1..LONGEST_NAME).step_by(NAME_STEP) {
        let name = "i".repeat(length);
        let mut harness = harness(
            vec![device(&name, 2, true, playing_state())],
            SMALLEST_WINDOW,
        );
        let shown = |harness: &Harness<'_, Fixture>| -> Vec<bool> {
            let shows = |text: &Text| harness.query_by_label(english(*text)).is_some();
            SETUP_WINDOWS.iter().map(shows).collect()
        };
        let in_header = shown(&harness);
        let count = in_header.iter().filter(|shown| **shown).count();
        assert!(
            in_header[..count].iter().all(|shown| *shown),
            "{in_header:?}"
        );
        counts.insert(count);
        harness.get_by_label(english(Text::DeviceMenu)).click();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(shown(&harness), [true; SETUP_WINDOWS.len()], "{length}");
    }
    assert!(counts.contains(&SETUP_WINDOWS.len()), "{counts:?}");
    assert!(counts.contains(&(SETUP_WINDOWS.len() - 1)), "{counts:?}");
}

fn setup_single(token: &str) -> SetupValue {
    SetupValue::Single(token.to_owned())
}

fn setup_list(entries: &[(&str, &str)]) -> SetupValue {
    let entry = |(name, value): &(&str, &str)| SetupEntry {
        name: (*name).to_owned(),
        value: (*value).to_owned(),
    };
    SetupValue::List(entries.iter().map(entry).collect())
}

/// These settings of the receiver's setup menu are only shown: a name and a value, nothing to
/// press.
#[test]
fn setup_values_are_shown_on_the_cards_they_belong_to() {
    let mut state = playing_state();
    state.setup_values = BTreeMap::from([
        (SetupValueKind::VolumeLimit, setup_single("070")),
        (SetupValueKind::TelevisionFormat, setup_single("PAL")),
        (SetupValueKind::NetworkControl, setup_single("XYZ")),
        (SetupValueKind::HdmiPassThroughSource, setup_single("HD6")),
    ]);
    for (tab, shown) in [
        (
            Text::TabDevice,
            vec![
                (Text::VolumeLimitSetting, "70"),
                (Text::TelevisionFormat, "PAL"),
                (Text::NetworkControl, "XYZ"),
            ],
        ),
        (
            Text::TabSignal,
            vec![(Text::HdmiPassThroughSource, "HDMI 6")],
        ),
    ] {
        let harness = harness_for_on(tab, state.clone());
        for (label, value) in shown {
            let row = harness.get_by_label(english(label)).rect();
            let beside = harness
                .query_all_by_label(value)
                .any(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE);
            assert!(beside, "{label:?} {value}");
            assert!(buttons_in_row(&harness, english(label)).is_empty());
            let combo = harness.query_by_role_and_label(Role::ComboBox, english(label));
            assert!(combo.is_none(), "{label:?}");
        }
    }
}

/// The app reads again only what is drawn: shown-only values and drop-downs, on their own card or
/// copied to Home, and nothing of a hidden row or another tab.
#[test]
fn drawn_setup_values_are_reported() {
    use SetupValueKind as Kind;
    let mut state = playing_state();
    state.setup_values = BTreeMap::from([
        (Kind::VolumeLimit, setup_single("070")),
        (Kind::ScreenSaver, setup_single("ON")),
        (Kind::EqualizerSpeakers, setup_single("LRS")),
        (Kind::Zone2MuteLevel, setup_single("MUT")),
        (Kind::HdmiControl, setup_single("OFF")),
    ]);
    let drawn = |harness: &mut Harness<'_, Fixture>| {
        harness.state_mut().dashboard.take_setup_values_drawn();
        harness.run_steps(SETTLE_FRAMES);
        let taken = harness.state_mut().dashboard.take_setup_values_drawn();
        taken.map(|(device, kinds)| {
            assert_eq!(device, LIVING_ROOM);
            kinds.into_iter().collect::<Vec<_>>()
        })
    };
    for (tab, expected) in [
        (Text::TabDevice, vec![Kind::VolumeLimit, Kind::ScreenSaver]),
        (Text::TabZone2, vec![Kind::Zone2MuteLevel]),
        (Text::TabSignal, vec![Kind::HdmiControl]),
        (Text::TabSound, vec![Kind::EqualizerSpeakers]),
    ] {
        let mut harness = harness_for_on(tab, state.clone());
        assert_eq!(drawn(&mut harness), Some(expected), "{tab:?}");
        assert!(harness.state().requests.is_empty(), "no command");
    }
    let mut listening = harness_for_on(Text::TabListen, state.clone());
    assert_eq!(drawn(&mut listening), None);

    let mut harness = harness_for_on(Text::TabDevice, state.clone());
    hide(
        &mut harness,
        &CustomKey::Item(ItemId::SetupValue(Kind::ScreenSaver)),
    );
    assert_eq!(drawn(&mut harness), Some(vec![Kind::VolumeLimit]));

    let home = "start_tab = \"home\"\n\n[customisations.Test]\ncollected = [\"section.volume_settings\"]\n";
    let devices = vec![device(LIVING_ROOM, 2, true, state)];
    let mut on_home = harness_with_state_for(devices, home);
    assert_eq!(drawn(&mut on_home), Some(vec![Kind::VolumeLimit]));
}

#[test]
fn a_settable_setup_value_is_a_drop_down_that_sends_its_token() {
    use SetupValueKind as Kind;
    let cases = [
        (Text::TabZone2, Kind::Zone2MuteLevel, "MUT", "-40 dB", "040"),
        (Text::TabDevice, Kind::PowerOnVolume, "LAS", "5", "05"),
        (Text::TabDevice, Kind::ScreenSaver, "OFF", "On", "ON"),
        (Text::TabDevice, Kind::MenuLanguage, "DEU", "English", "ENG"),
        (Text::TabSound, Kind::AutoLipSync, "ON", "Off", "OFF"),
        (Text::TabDevice, Kind::VolumeLimit, "OFF", "70", "70"),
        (Text::TabZone2, Kind::Zone2VolumeLevel, "VAR", "40", "40"),
        (Text::TabZone2, Kind::AllZoneStereo, "ON", "Off", "OFF"),
        (Text::TabSignal, Kind::HdmiControl, "ON", "Off", "OFF"),
        (
            Text::TabSignal,
            Kind::HdmiPowerOffControl,
            "ALL",
            "Video",
            "VDO",
        ),
    ];
    for (tab, kind, current, choice, sent) in cases {
        let label = english(denon_desktop::model::setup_values::label(kind));
        let mut state = playing_state();
        let control_on = (Kind::HdmiControl, setup_single("ON"));
        let told = [control_on, (kind, setup_single(current))];
        state.setup_values.extend(told);
        let mut harness = harness_for_on(tab, state);
        pick_in_named_combo(&mut harness, label, choice);
        let action = Action::SetSetupValue {
            kind,
            value: sent.to_owned(),
        };
        assert_eq!(
            harness.state().actions,
            vec![(LIVING_ROOM.to_owned(), action)],
            "{kind:?}"
        );
    }
}

#[test]
fn pass_through_arc_and_the_trigger_output_are_drop_downs_on_the_model_that_takes_them() {
    use SetupValueKind as Kind;
    for (tab, kind, current, choice, sent) in [
        (Text::TabSignal, Kind::HdmiArc, "ON", "Off", "OFF"),
        (Text::TabSignal, Kind::HdmiPassThrough, "OFF", "On", "ON"),
        (
            Text::TabSignal,
            Kind::HdmiPassThroughSource,
            "LAS",
            "HDMI 2",
            "HD2",
        ),
        (Text::TabDevice, Kind::TriggerOutput, "ON", "Off", "OFF"),
    ] {
        let label = english(denon_desktop::model::setup_values::label(kind));
        let mut state = playing_state();
        let control_on = (Kind::HdmiControl, setup_single("ON"));
        let told = [control_on, (kind, setup_single(current))];
        state.setup_values.extend(told);
        let mut model = device(LIVING_ROOM, 2, true, state);
        let receiver = model.capabilities.as_mut().expect("capabilities");
        receiver.model = "AVC-X3800H".to_owned();
        let mut harness = harness_on(tab, vec![model], WIDE);
        pick_in_named_combo(&mut harness, label, choice);
        let action = Action::SetSetupValue {
            kind,
            value: sent.to_owned(),
        };
        let expected = vec![(LIVING_ROOM.to_owned(), action)];
        assert_eq!(harness.state().actions, expected, "{kind:?}");
    }
}

/// By the user's name for the source; with a source that does not offer it, it is only shown.
#[test]
fn video_select_is_a_drop_down_only_while_the_receiver_offers_it() {
    use SetupValueKind as Kind;
    let name = english(Text::VideoSelect);
    for offer in ["ON", "OFF"] {
        let mut state = playing_state();
        state.sources.insert(
            "MPLAY".to_owned(),
            SourceInfo {
                name: Some("Cinema box".to_owned()),
                ..SourceInfo::default()
            },
        );
        state.setup_values.extend([
            (Kind::VideoSelect, setup_single("OFF")),
            (Kind::VideoSelectInputs, setup_list(&[("MPLAY", "ON")])),
            (Kind::VideoSelectOffer, setup_single(offer)),
        ]);
        let mut model = device(LIVING_ROOM, 2, true, state);
        let receiver = model.capabilities.as_mut().expect("capabilities");
        receiver.model = "AVC-X3800H".to_owned();
        let mut harness = harness_on(Text::TabSignal, vec![model], WIDE);
        let combo = harness.query_by_role_and_label(Role::ComboBox, name);
        assert_eq!(combo.is_some(), offer == "ON");
        if combo.is_none() {
            assert!(harness.query_by_label_contains(name).is_some());
            continue;
        }
        pick_in_named_combo(&mut harness, name, "Cinema box");
        let action = Action::SetSetupValue {
            kind: Kind::VideoSelect,
            value: "MPLAY".to_owned(),
        };
        let sent = vec![(LIVING_ROOM.to_owned(), action)];
        assert_eq!(harness.state().actions, sent);
    }
}

/// Zone 2 starts playing, and the TV can switch or change its source.
const ASKED_ABOUT: [(Text, SetupValueKind, Text, Text); 2] = [
    (
        Text::TabZone2,
        SetupValueKind::AllZoneStereo,
        Text::ConfirmAllZoneStereo,
        Text::StartAllZoneStereo,
    ),
    (
        Text::TabSignal,
        SetupValueKind::HdmiControl,
        Text::ConfirmHdmiControl,
        Text::SwitchOn,
    ),
];

fn setup_on(kind: SetupValueKind) -> Action {
    Action::SetSetupValue {
        kind,
        value: "ON".to_owned(),
    }
}

#[test]
fn all_zone_stereo_and_hdmi_control_ask_before_they_are_switched_on() {
    for (tab, kind, question, confirm) in ASKED_ABOUT {
        let mut state = playing_state();
        state.setup_values.insert(kind, setup_single("OFF"));
        let mut harness = harness_for_on(tab, state);
        let label = english(denon_desktop::model::setup_values::label(kind));
        for (answer, expected) in [
            (Text::Cancel, vec![]),
            (confirm, vec![(LIVING_ROOM.to_owned(), setup_on(kind))]),
        ] {
            pick_in_named_combo(&mut harness, label, english(Text::On));
            assert!(harness.query_by_label(english(question)).is_some());
            assert!(harness.state().actions.is_empty(), "{kind:?}");
            let button = harness.get_by_role_and_label(Role::Button, english(answer));
            button.click();
            harness.run_steps(SETTLE_FRAMES);
            assert!(harness.query_by_label(english(question)).is_none());
            assert_eq!(harness.state().actions, expected, "{kind:?} {answer:?}");
        }
    }
}

/// Taking back a stop is a start.
#[test]
fn history_undo_of_a_switch_off_asks_the_same_question() {
    for (_, kind, question, confirm) in ASKED_ABOUT {
        let mut model = living_room();
        model.state.setup_values.insert(kind, setup_single("ON"));
        let off = Action::SetSetupValue {
            kind,
            value: "OFF".to_owned(),
        };
        confirmed_change(&mut model, &off, 0.0);
        model.state.setup_values.insert(kind, setup_single("OFF"));
        let mut harness = harness(vec![model], WIDE);
        open_history(&mut harness);
        click_undo(&mut harness, 0);
        if kind != SetupValueKind::AllZoneStereo {
            answer_setup_value(&mut harness, kind, Some("OFF"));
        }
        assert!(harness.query_by_label(english(question)).is_some());
        assert!(sent_undos(&harness).is_empty(), "{kind:?}");
        let button = harness.get_by_role_and_label(Role::Button, english(confirm));
        button.click();
        harness.run_steps(SETTLE_FRAMES);
        let sent = vec![(LIVING_ROOM.to_owned(), vec![setup_on(kind)])];
        assert_eq!(sent_undos(&harness), sent);
    }
}

/// Nothing is sent by picking the value the receiver has, offered or not.
#[test]
fn the_drop_down_of_a_setup_value_shows_the_current_one() {
    let mut state = playing_state();
    let kind = SetupValueKind::PowerOnVolume;
    state.setup_values.insert(kind, setup_single("47"));
    let mut harness = harness_for_on(Text::TabDevice, state);
    let label = english(Text::PowerOnVolume);
    let combo = harness.get_by_role_and_label(Role::ComboBox, label);
    assert_eq!(combo.accesskit_node().value().as_deref(), Some("47"));
    pick_in_named_combo(&mut harness, label, "47");
    assert!(harness.state().actions.is_empty());
}

/// The volumes do not all fit into the window. The list opened at its start, far from the volume
/// to change.
#[test]
fn a_long_drop_down_opens_at_the_current_value() {
    for (current, neighbour) in [("55", "56"), ("30", "31"), ("LAS", "10")] {
        let mut state = playing_state();
        let kind = SetupValueKind::PowerOnVolume;
        state.setup_values.insert(kind, setup_single(current));
        let mut harness = harness_for_on(Text::TabDevice, state);
        let label = english(Text::PowerOnVolume);
        harness.get_by_role_and_label(Role::ComboBox, label).click();
        harness.run_steps(SETTLE_FRAMES);
        let window = harness.ctx.content_rect();
        let place = harness.get_by_label(neighbour).rect();
        assert!(window.contains_rect(place), "{current}: {place:?}");
    }
}

/// Scrolled to the current value on every frame, the list could not be scrolled by hand.
#[test]
fn an_open_drop_down_stays_where_it_was_scrolled() {
    let mut state = playing_state();
    let kind = SetupValueKind::PowerOnVolume;
    state.setup_values.insert(kind, setup_single("55"));
    let mut harness = harness_for_on(Text::TabDevice, state);
    let label = english(Text::PowerOnVolume);
    harness.get_by_role_and_label(Role::ComboBox, label).click();
    harness.run_steps(SETTLE_FRAMES);
    let current = harness.get_by_label("56").rect();
    harness.hover_at(current.center());
    harness.event(eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 300.0),
        phase: eframe::egui::TouchPhase::Move,
        modifiers: eframe::egui::Modifiers::NONE,
        source: eframe::egui::MouseWheelSource::Unknown,
    });
    harness.run_steps(SCROLL_FRAMES);
    let scrolled = harness.get_by_label("56").rect();
    assert!(scrolled.top() > current.top() + 100.0, "{scrolled:?}");
}

#[test]
fn a_setup_value_awaiting_its_echo_cannot_be_changed() {
    let mut state = playing_state();
    let kind = SetupValueKind::ScreenSaver;
    state.setup_values.insert(kind, setup_single("OFF"));
    let mut model = device(LIVING_ROOM, 2, true, state);
    let set = Action::SetSetupValue {
        kind,
        value: "ON".to_owned(),
    };
    let outcome = model.submit(&set, Origin::Click, 0.0, CLOCK, false);
    assert!(outcome.request().is_some(), "{outcome:?}");
    let harness = harness_on(Text::TabDevice, vec![model], WIDE);
    let combo = harness.get_by_role_and_label(Role::ComboBox, english(Text::ScreenSaver));
    assert!(combo.accesskit_node().is_disabled());
    assert_eq!(
        combo.accesskit_node().value().as_deref(),
        Some(english(Text::Off)),
        "the value reported last"
    );
}

/// Whether `label` shows the tooltip `hint` only while hovered. The hint also names the row for
/// screen readers, so its text is there without the pointer, too.
fn shows_on_hover(harness: &mut Harness<'_, Fixture>, label: &str, hint: &str) -> bool {
    let count = |harness: &Harness<'_, Fixture>| harness.query_all_by_label(hint).count();
    let before = count(harness);
    harness.get_by_label(label).hover();
    harness.run_steps(SETTLE_FRAMES);
    count(harness) > before
}

#[test]
fn the_trigger_row_names_what_switches_it_on_hover() {
    let mut state = playing_state();
    state.setup_values.insert(
        SetupValueKind::TriggerAssignments,
        setup_list(&[("ZMA", "ON"), ("BD", "OFF")]),
    );
    let mut harness = harness_for_on(Text::TabDevice, state);
    let hint = "Main zone: On\nBlu-ray: Off";
    assert!(shows_on_hover(&mut harness, "1 of 2 on", hint));
}

/// The open list stays open for the next tick. Elsewhere the values are only shown: no other model
/// was seen to take a set.
#[test]
fn the_trigger_entries_can_be_switched_on_the_model_that_takes_them() {
    let name = english(Text::TriggerAssignments);
    for model_name in ["AVC-X3800H", "AVR-X3600H"] {
        let mut state = playing_state();
        state.setup_values.insert(
            SetupValueKind::TriggerAssignments,
            setup_list(&[("ZMA", "ON"), ("BD", "OFF")]),
        );
        let mut model = device(LIVING_ROOM, 2, true, state);
        let receiver = model.capabilities.as_mut().expect("capabilities");
        receiver.model = model_name.to_owned();
        let mut harness = harness_on(Text::TabDevice, vec![model], WIDE);
        let combo = harness.query_by_role_and_label(Role::ComboBox, name);
        assert_eq!(combo.is_some(), model_name == "AVC-X3800H");
        let Some(combo) = combo else {
            continue;
        };
        combo.click();
        harness.run_steps(SETTLE_FRAMES);
        harness
            .get_by_role_and_label(Role::CheckBox, "Blu-ray")
            .click();
        harness.run_steps(SETTLE_FRAMES);
        let action = Action::SetTriggerEntry {
            entry: denon_core::TriggerEntry::Source(KnownSource::BluRay),
            is_on: true,
        };
        let sent = vec![(LIVING_ROOM.to_owned(), action)];
        assert_eq!(harness.state().actions, sent);
        let still_open = harness.query_by_role_and_label(Role::CheckBox, "Main zone");
        assert!(still_open.is_some());
    }
}

/// egui limits a new popup to 400 points: the last of the fifteen entries was cut off although the
/// window had room.
#[test]
fn a_long_drop_down_shows_its_last_entry_whole() {
    let entries = [
        "ZMA", "Z2S", "MO1", "MO2", "TUNER", "PHONO", "CD", "BD", "TV", "SAT/CBL", "GAME1",
        "MPLAY", "AUX2", "AUX1", "NET",
    ];
    let mut state = playing_state();
    state.setup_values.insert(
        SetupValueKind::TriggerAssignments,
        setup_list(&entries.map(|name| (name, "ON"))),
    );
    let mut model = device(LIVING_ROOM, 2, true, state);
    let receiver = model.capabilities.as_mut().expect("capabilities");
    receiver.model = "AVC-X3800H".to_owned();
    let mut harness = harness_on(Text::TabDevice, vec![model], WIDE);
    let name = english(Text::TriggerAssignments);
    harness.get_by_role_and_label(Role::ComboBox, name).click();
    harness.run_steps(SETTLE_FRAMES);
    let boxes: Vec<Rect> = harness
        .query_all_by_role(Role::CheckBox)
        .map(|node| node.rect())
        .collect();
    assert_eq!(boxes.len(), entries.len());
    let layer = harness
        .ctx
        .layer_id_at(boxes[0].center())
        .expect("the list's layer");
    let list = harness.ctx.memory(|memory| memory.area_rect(layer.id));
    let margin = harness.ctx.global_style().spacing.menu_margin;
    let list = list.expect("the open list") - margin;
    let last = boxes.last().expect("entries");
    assert!(list.contains_rect(*last), "{list:?} {last:?}");
}

/// Adds `queries` to what the model's speaker setup read answered.
fn answer_speaker_queries(model: &mut DeviceModel, queries: &[SetupQuery]) {
    let Some(SpeakerSetupDetails::Read(read)) = &mut model.speaker_setup_details else {
        panic!("a test model with a read");
    };
    let queries = queries.iter().copied().map(QueryTarget::SetupValues);
    read.answered.extend(queries);
}

#[test]
fn the_speaker_setup_window_shows_the_setup_values_of_the_speakers() {
    let mut model = with_speaker_setup(Some(speaker_layout()));
    model.state.setup_values = BTreeMap::from([
        (SetupValueKind::LfeLowPass, setup_single("120")),
        (SetupValueKind::AmplifierAssignment, setup_single("PRE")),
        (
            SetupValueKind::EqualizerCurves,
            setup_list(&[
                ("FRO", "515:500:500:500:500:500:500:500:464"),
                ("CEN", "400:500:500:500:500:500:500:500:500"),
            ]),
        ),
    ]);
    let answered = [SetupQuery::LfeLowPass, SetupQuery::EqualizerCurves];
    answer_speaker_queries(&mut model, &answered);
    let mut harness = harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    for shown in [
        english(Text::LfeLowPass),
        "120 Hz",
        english(Text::AmplifierAssignment),
        english(Text::SetupNotRead),
        english(Text::EqualizerCurves),
        "63 Hz",
        "16 kHz",
        "+1.5",
        "-3.6",
    ] {
        assert!(
            harness.query_all_by_label(shown).next().is_some(),
            "{shown}"
        );
    }
    assert!(harness.query_by_label("Preamplifier").is_none(), "not read");
    assert!(harness.query_by_label("-10.0").is_none(), "no center");
    assert!(
        harness
            .query_by_label(english(Text::LfeDistribution))
            .is_none(),
        "never told"
    );
}

/// The receiver tells the first speaker's curve for a pair, also after a curve for all.
#[test]
fn the_speaker_setup_window_takes_a_pairs_curve_from_its_speakers() {
    let shown = |of_each: &[(&str, &str)]| {
        let mut model = with_speaker_setup(Some(speaker_layout()));
        let raised = [("FRO", "515:500:500:500:500:500:500:500:500")];
        model.state.setup_values = BTreeMap::from([
            (SetupValueKind::EqualizerCurves, setup_list(&raised)),
            (SetupValueKind::EqualizerCurvesOfEach, setup_list(of_each)),
        ]);
        answer_speaker_queries(&mut model, &[SetupQuery::EqualizerCurves]);
        let mut harness = harness(vec![model], WIDE);
        open_speaker_setup(&mut harness);
        [
            "+1.5",
            english(Text::MultEqFlat),
            english(Text::EqualizerCurvesDiffer),
        ]
        .map(|label| harness.query_by_label(label).is_some())
    };
    let raised = "515:500:500:500:500:500:500:500:500";
    type Told<'a> = &'a [(&'a str, &'a str)];
    let cases: [(Told<'_>, [bool; 3]); 4] = [
        (
            &[("FL", FLAT_CURVE), ("FR", FLAT_CURVE)],
            [false, true, false],
        ),
        (&[("FL", raised), ("FR", raised)], [true, false, false]),
        (&[("FL", raised), ("FR", FLAT_CURVE)], [false, false, true]),
        (&[("CEN", FLAT_CURVE)], [true, false, false]),
    ];
    for (of_each, expected) in cases {
        assert_eq!(shown(of_each), expected, "{of_each:?}");
    }
}

/// The receiver's answer to a setup value query alone is a speaker setup worth showing.
#[test]
fn a_receiver_that_tells_only_setup_values_of_the_speakers_shows_them() {
    let mut model = living_room();
    model.speaker_setup_details = Some(SpeakerSetupDetails::Read(SpeakerSetupRead {
        layout: None,
        answered: vec![QueryTarget::SetupValues(SetupQuery::LfeLowPass)],
    }));
    model
        .state
        .setup_values
        .insert(SetupValueKind::LfeLowPass, setup_single("250"));
    let mut harness = harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    assert!(harness.query_by_label("250 Hz").is_some());
    let nothing = english(Text::SpeakerSetupEmpty);
    assert!(harness.query_by_label(nothing).is_none());
}

#[test]
fn the_inputs_window_shows_the_analog_video_connectors() {
    let mut model = with_inputs(true);
    let heading = english(Text::InputsAnalogVideo);
    let mut without = harness(vec![model.clone()], WIDE);
    open_inputs(&mut without);
    assert!(without.query_by_label(heading).is_none(), "never told");

    let kind = SetupValueKind::AnalogVideoInputs;
    let told = setup_list(&[("SAT/CBL", "CO1"), ("CD", "OFF")]);
    model.state.setup_values.insert(kind, told);
    let mut read = harness(vec![model.clone()], WIDE);
    open_inputs(&mut read);
    assert!(read.query_by_label(heading).is_some());
    let sources = read.get_by_label("Component 1").rect();
    let name = read
        .get_by_label(&field("SAT/CBL", Text::InputsName))
        .rect();
    assert!((sources.center().y - name.center().y).abs() < SAME_LINE);

    let unread = [QueryTarget::SetupValues(SetupQuery::AnalogVideoInputs)];
    answer_inputs_without(&mut read, &unread);
    assert!(read.query_by_label("Component 1").is_none());
    let cell = field("SAT/CBL", Text::InputsAnalogVideo);
    assert!(read.query_by_label(&cell).is_some(), "not read");
}

/// The stored values of a switched-off HDMI control read as if the receiver applied them.
#[test]
fn a_setting_without_effect_says_why_on_hover() {
    let mut state = playing_state();
    state.setup_values = BTreeMap::from([
        (SetupValueKind::HdmiControl, setup_single("OFF")),
        (SetupValueKind::HdmiPowerOffControl, setup_single("VDO")),
    ]);
    let reason = english(Text::NoEffectHdmiControlOff);
    let mut harness = harness_for_on(Text::TabSignal, state);
    let setting = english(Text::HdmiPowerOffControl);
    assert!(shows_on_hover(&mut harness, setting, reason));

    let mut model = with_speaker_setup(Some(speaker_layout()));
    model.state.setup_values = BTreeMap::from([
        (SetupValueKind::SubwooferOutput, setup_single("LFE")),
        (
            SetupValueKind::BassExtraction,
            setup_list(&[("FRO", "110")]),
        ),
    ]);
    let answered = [SetupQuery::SubwooferOutput, SetupQuery::BassExtraction];
    answer_speaker_queries(&mut model, &answered);
    let mut harness = self::harness(vec![model], WIDE);
    open_speaker_setup(&mut harness);
    harness.get_by_label("110 Hz").scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
    let reason = english(Text::NoEffectSubwooferOutputLfe);
    assert!(shows_on_hover(&mut harness, "110 Hz", reason));
}

/// The names of the graphic EQ's sliders.
const BANDS: [&str; 9] = [
    "63 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz",
];
const FLAT_CURVE: &str = "500:500:500:500:500:500:500:500:500";
/// +1.5 dB at 1 kHz.
const BENT_CURVE: &str = "500:500:500:500:515:500:500:500:500";
const EQUALIZER_WINDOW: Vec2 = Vec2::new(520.0, 480.0);

/// `front` for both fronts and a flat curve for the surrounds.
fn speaker_curves(front: &str) -> SetupValue {
    setup_list(&[
        ("FL", front),
        ("FR", front),
        ("SL", FLAT_CURVE),
        ("SR", FLAT_CURVE),
    ])
}

/// The receiver whose curves can be set, on `state`: a bent curve for the fronts, a flat one for
/// the surrounds, and Dirac off unless the test switches it on.
fn equalizer_model(mut state: ReceiverState) -> DeviceModel {
    use SetupValueKind as Kind;
    state.audio.dirac_active_slot = Some(None);
    state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Off));
    let on = SoundDetail::GraphicEq(true);
    state.audio.sound_details.insert(on.kind(), on);
    let cells = ["FL", "FR", "SL", "SR"].into_iter().zip(0..);
    let cell = |(label, column)| ChannelCell {
        label,
        index: column,
        row: 0,
        column,
        presence: ChannelPresence::Active,
    };
    state.speaker_map = Some(SpeakerMap {
        input_signal: Vec::new(),
        active_speakers: cells.map(cell).collect(),
        skipped_entries: 0,
    });
    state.setup_values.extend([
        (Kind::EqualizerSpeakers, setup_single("LRS")),
        (Kind::EqualizerCurvesOfEach, speaker_curves(BENT_CURVE)),
    ]);
    let mut model = device(LIVING_ROOM, 2, true, state);
    let receiver = model.capabilities.as_mut().expect("capabilities");
    receiver.model = "AVC-X3800H".to_owned();
    model
}

fn open_graphic_eq(harness: &mut Harness<'_, Fixture>) {
    let language = harness.state().dashboard.view.language;
    harness
        .get_by_role_and_label(Role::Button, tr(language, Text::EqualizerAdjust))
        .click_accesskit();
    harness.run_steps(SETTLE_FRAMES);
}

fn with_graphic_eq(model: DeviceModel, size: Vec2) -> Harness<'static, Fixture> {
    let mut harness = harness_on(Text::TabSound, vec![model], size);
    open_graphic_eq(&mut harness);
    take_actions(&mut harness);
    harness
}

fn band<'a>(harness: &'a Harness<'_, Fixture>, name: &'a str) -> egui_kittest::Node<'a> {
    harness.get_by_role_and_label(Role::Slider, name)
}

fn band_value(harness: &Harness<'_, Fixture>, name: &str) -> String {
    band(harness, name).value().expect("a value")
}

/// The middle of the knob at `decibels` on the slider `name`, which reaches past its rail by half
/// a knob at both ends.
fn knob(harness: &Harness<'_, Fixture>, name: &str, decibels: f32) -> Pos2 {
    const HALF_A_KNOB: f32 = 8.0;
    let rail = band(harness, name).rect().shrink(HALF_A_KNOB);
    let share = (6.0 - decibels) / 26.0;
    Pos2::new(rail.center().x, rail.top() + share * rail.height())
}

/// The curve of the fronts with `tenths` at 1 kHz.
fn front_curve(tenths: i16) -> (String, Action) {
    let curve = [0, 0, 0, 0, tenths, 0, 0, 0, 0];
    let fronts = [KnownChannel::FrontLeft, KnownChannel::FrontRight];
    let curves = SpeakerCurves {
        target: EqualizerTarget::Group(CrossoverGroup::Front),
        curves: fronts.map(|channel| (channel, curve)).to_vec(),
    };
    (LIVING_ROOM.to_owned(), Action::SetEqualizerCurves(curves))
}

/// The actions without the due reads of the values drawn.
fn curves_sent(harness: &mut Harness<'_, Fixture>) -> Vec<(String, Action)> {
    let mut actions = take_actions(harness);
    actions.retain(|(_, action)| matches!(action, Action::SetEqualizerCurves(_)));
    actions
}

fn turn_wheel(harness: &mut Harness<'_, Fixture>, notches: f32) {
    harness.event(eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Line,
        delta: Vec2::new(0.0, notches),
        phase: eframe::egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: eframe::egui::MouseWheelSource::Unknown,
    });
    harness.run_steps(SETTLE_FRAMES);
}

#[test]
fn the_graphic_eq_opens_from_the_sound_tab_and_closes() {
    let model = equalizer_model(playing_state());
    let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
    assert!(harness.query_by_label(english(Text::LeftRight)).is_some());
    open_graphic_eq(&mut harness);
    for name in BANDS {
        let expected = if name == "1 kHz" { "+1.5 dB" } else { "0.0 dB" };
        assert_eq!(band_value(&harness, name), expected, "{name}");
        assert!(!band(&harness, name).accesskit_node().is_disabled());
    }
    harness.check_accessibility();
    assert_eq!(harness.state().graphic_eq_reads, 1);
    harness.get_by_label(english(Text::Close)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("1 kHz").is_none());
    assert!(harness.state().devices[0].graphic_eq_read().is_none());
}

/// Never tried on the others: they keep the row that only tells the setting.
#[test]
fn other_models_only_show_the_graphic_eqs_speakers() {
    let mut model = equalizer_model(playing_state());
    model.capabilities.as_mut().expect("known").model = "Test".to_owned();
    let harness = harness_on(Text::TabSound, vec![model], WIDE);
    assert!(harness.query_by_label(english(Text::LeftRight)).is_some());
    let button = harness.query_by_label(english(Text::EqualizerAdjust));
    assert!(button.is_none());
}

/// Graphic EQ itself is not offered then; the window says what is in the way.
#[test]
fn with_dirac_on_the_graphic_eq_opens_greyed() {
    let mut model = equalizer_model(playing_state());
    model.state.audio.dirac_active_slot = Some(Some(1));
    let offer = (SoundDetailKind::GraphicEq, Availability::NotAvailable);
    model.state.audio.sound_detail_availability.extend([offer]);
    let harness = with_graphic_eq(model, WIDE);
    let reason = english(Text::ReasonEqualizerDirac);
    assert!(harness.query_by_label(reason).is_some());
    for name in BANDS {
        assert!(
            band(&harness, name).accesskit_node().is_disabled(),
            "{name}"
        );
    }
    for (role, label) in [
        (Role::Switch, Text::GraphicEq),
        (Role::ComboBox, Text::EqualizerAppliesTo),
        (Role::ComboBox, Text::EqualizerGroup),
        (Role::Button, Text::EqualizerReset),
    ] {
        let control = harness.get_by_role_and_label(role, english(label));
        assert!(control.accesskit_node().is_disabled(), "{label:?}");
    }
    let close = harness.get_by_label(english(Text::Close));
    assert!(!close.accesskit_node().is_disabled());
}

#[test]
fn the_sliders_are_locked_while_the_curves_are_read() {
    let model = equalizer_model(playing_state());
    let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
    harness.state_mut().answers_graphic_eq = false;
    open_graphic_eq(&mut harness);
    let reading = english(Text::EqualizerReading);
    assert!(harness.query_by_label(reading).is_some());
    let from = knob(&harness, "1 kHz", 1.5);
    let to = knob(&harness, "1 kHz", -10.0);
    drag(&mut harness, from, to);
    assert!(curves_sent(&mut harness).is_empty());
    harness.state_mut().answers_graphic_eq = true;
    harness.state_mut().devices[0].open_graphic_eq();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label(reading).is_none());
    assert!(!band(&harness, "1 kHz").accesskit_node().is_disabled());
}

#[test]
fn dragging_a_band_sends_its_curve_once() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    let from = knob(&harness, "1 kHz", 1.5);
    let to = knob(&harness, "1 kHz", -10.0);
    harness.hover_at(from);
    harness.run_steps(2);
    harness.drag_at(from);
    harness.run_steps(2);
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_steps(2);
    }
    assert_eq!(band_value(&harness, "1 kHz"), "-10.0 dB");
    assert!(curves_sent(&mut harness).is_empty(), "still held");
    harness.drop_at(to);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(curves_sent(&mut harness), [front_curve(-100)]);
}

/// Taken beside its middle, the knob does not jump to the pointer.
#[test]
fn a_knob_moves_by_as_much_as_the_pointer() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    let beside = Vec2::new(0.0, 6.0);
    let from = knob(&harness, "1 kHz", 1.5) + beside;
    let to = knob(&harness, "1 kHz", -10.0) + beside;
    drag(&mut harness, from, to);
    assert_eq!(curves_sent(&mut harness), [front_curve(-100)]);
}

#[test]
fn a_click_on_the_rail_steps_towards_it_and_two_set_zero() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    let [knob_at, above, below] = [1.5, 5.0, -15.0].map(|at| knob(&harness, "1 kHz", at));
    for (at, tenths) in [(above, 20), (below, 10)] {
        click_at(&mut harness, at);
        assert_eq!(curves_sent(&mut harness), [front_curve(tenths)]);
    }
    click_quickly(&mut harness);
    click_at(&mut harness, knob_at);
    assert!(curves_sent(&mut harness).is_empty(), "on the knob");
    click_at(&mut harness, knob_at);
    assert_eq!(curves_sent(&mut harness), [front_curve(0)]);
}

#[test]
fn wheel_and_arrow_keys_step_a_band() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    harness.hover_at(knob(&harness, "1 kHz", -10.0));
    harness.run_steps(2);
    turn_wheel(&mut harness, 1.0);
    assert_eq!(curves_sent(&mut harness), [front_curve(20)]);
    turn_wheel(&mut harness, -1.0);
    assert_eq!(curves_sent(&mut harness), [front_curve(10)]);

    band(&harness, "1 kHz").focus();
    harness.run_steps(SETTLE_FRAMES);
    for (key, tenths) in [(Key::ArrowUp, 20), (Key::ArrowDown, 10)] {
        press_key(&mut harness, key);
        assert_eq!(curves_sent(&mut harness), [front_curve(tenths)], "{key:?}");
        assert!(band(&harness, "1 kHz").is_focused());
    }
    press_key(&mut harness, Key::Tab);
    assert!(band(&harness, "2 kHz").is_focused());
}

#[test]
fn a_screen_reader_steps_and_sets_a_band() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    band(&harness, "1 kHz").increment_accesskit();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(curves_sent(&mut harness), [front_curve(20)]);
    band(&harness, "1 kHz").decrement_accesskit();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(curves_sent(&mut harness), [front_curve(10)]);
    band(&harness, "1 kHz").set_value_accesskit(-3.6);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(curves_sent(&mut harness), [front_curve(-35)]);
}

#[test]
fn all_to_zero_is_greyed_for_a_flat_curve() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    let reset = english(Text::EqualizerReset);
    harness.get_by_label(reset).click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(curves_sent(&mut harness), [front_curve(0)]);
    pick_in_named_combo(&mut harness, english(Text::EqualizerGroup), "Surround");
    assert_eq!(band_value(&harness, "1 kHz"), "0.0 dB");
    assert!(curves_sent(&mut harness).is_empty(), "only shown");
    let button = harness.get_by_label(reset);
    assert!(button.accesskit_node().is_disabled());
}

#[test]
fn the_graphic_eq_window_switches_the_eq_and_its_speakers() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    harness
        .get_by_role_and_label(Role::Switch, english(Text::GraphicEq))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    let each = english(Text::EachSpeaker);
    pick_in_named_combo(&mut harness, english(Text::EqualizerAppliesTo), each);
    let off = Action::SetSoundDetail(SoundDetail::GraphicEq(false));
    let speakers = Action::SetSetupValue {
        kind: SetupValueKind::EqualizerSpeakers,
        value: "EAC".to_owned(),
    };
    let sent = [off, speakers].map(|action| (LIVING_ROOM.to_owned(), action));
    assert_eq!(take_actions(&mut harness), sent);
}

#[test]
fn one_curve_for_all_speakers_needs_no_choice() {
    let mut model = equalizer_model(playing_state());
    let all = (SetupValueKind::EqualizerSpeakers, setup_single("ALL"));
    model.state.setup_values.extend([all]);
    let harness = with_graphic_eq(model, WIDE);
    let combos = harness.query_all_by_role(Role::ComboBox).map(|combo| {
        let label = combo.accesskit_node().label();
        label.unwrap_or_default()
    });
    let combos: Vec<String> = combos.collect();
    assert!(combos.contains(&english(Text::EqualizerAppliesTo).to_owned()));
    for text in [Text::EqualizerGroup, Text::EqualizerSpeaker] {
        assert!(!combos.contains(&english(text).to_owned()), "{text:?}");
    }
}

/// Front left bent, front right flat.
fn tell_different_fronts(model: &mut DeviceModel) {
    let fronts = [("FL", BENT_CURVE), ("FR", FLAT_CURVE)];
    let curves = (SetupValueKind::EqualizerCurvesOfEach, setup_list(&fronts));
    model.state.setup_values.extend([curves]);
}

#[test]
fn the_window_tells_that_speakers_have_different_curves() {
    for (mode, note) in [
        ("ALL", Text::EqualizerAllDiffer),
        ("LRS", Text::EqualizerPairDiffers),
    ] {
        let mut model = equalizer_model(playing_state());
        tell_different_fronts(&mut model);
        let mode = (SetupValueKind::EqualizerSpeakers, setup_single(mode));
        model.state.setup_values.extend([mode]);
        let mut harness = with_graphic_eq(model, WIDE);
        assert!(harness.query_by_label(english(note)).is_some());
        assert_eq!(band_value(&harness, "1 kHz"), "+1.5 dB", "front left's");
        // Asked for one curve for all of them, the window has nothing to note any more.
        harness.state_mut().confirms = true;
        harness.get_by_label(english(Text::EqualizerReset)).click();
        harness.run_steps(SETTLE_FRAMES);
        assert!(harness.query_by_label(english(note)).is_none());
        assert_eq!(band_value(&harness, "1 kHz"), "0.0 dB");
    }
}

#[test]
fn the_graphic_eq_fits_a_small_window() {
    for size in [EQUALIZER_WINDOW, SMALLEST_WINDOW_ZOOMED] {
        for (language, note) in
            [Language::English, Language::German]
                .into_iter()
                .flat_map(|language| {
                    [Text::EqualizerScale, Text::EqualizerPairDiffers].map(|note| (language, note))
                })
        {
            let folder = tempfile::tempdir().expect("temporary folder");
            let state = folder.path().join("denon-desktop.state.toml");
            std::fs::write(state, RECEIVER_TABS_STATE).expect("write");
            let mut model = equalizer_model(playing_state());
            if note == Text::EqualizerPairDiffers {
                tell_different_fronts(&mut model);
            }
            let mut harness = harness_in(vec![model], language, size, folder.path());
            harness
                .get_by_role_and_label(Role::Tab, tr(language, Text::TabSound))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
            open_graphic_eq(&mut harness);
            let window = Rect::from_min_size(Pos2::ZERO, size);
            let noted = harness.get_by_label(tr(language, note)).rect();
            assert!(window.contains_rect(noted), "{noted:?} in {size:?}");
            let slider = |name: &&str| (Role::Slider, (*name).to_owned());
            let named = [
                (Role::Switch, Text::GraphicEq),
                (Role::ComboBox, Text::EqualizerAppliesTo),
                (Role::ComboBox, Text::EqualizerGroup),
                (Role::Button, Text::EqualizerReset),
                (Role::Button, Text::Close),
            ]
            .map(|(role, text)| (role, tr(language, text).to_owned()));
            for (role, label) in BANDS.iter().map(slider).chain(named) {
                let drawn = harness.get_by_role_and_label(role, &label).rect();
                assert!(
                    window.contains_rect(drawn),
                    "{label} at {drawn:?} in {size:?}"
                );
            }
        }
    }
}

#[test]
fn remote_keys_stay_with_the_graphic_eq_window() {
    let model = equalizer_model(playing_state());
    let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
    open_remote(&mut harness);
    give_remote_the_keyboard(&mut harness);
    open_graphic_eq(&mut harness);
    take_actions(&mut harness);
    press_key(&mut harness, Key::ArrowUp);
    assert!(take_actions(&mut harness).is_empty());
}

#[test]
fn customise_still_hides_the_graphic_eqs_speakers() {
    let model = equalizer_model(playing_state());
    let mut harness = harness_on(Text::TabSound, vec![model], WIDE);
    let key = CustomKey::Item(ItemId::SetupValue(SetupValueKind::EqualizerSpeakers));
    start_customising(&mut harness);
    let part = show_label(english(Text::EqualizerSpeakers));
    harness.get_by_role_and_label(Role::CheckBox, &part).click();
    harness.run_steps(SETTLE_FRAMES);
    let hidden = |harness: &Harness<'_, Fixture>| {
        let customisations = &harness.state().dashboard.customisations;
        customisations
            .get("AVC-X3800H")
            .is_some_and(|customisation| customisation.is_hidden(&key))
    };
    assert!(hidden(&harness));
}

/// A receiver found at another address gets a new model, which knows of no open window.
#[test]
fn the_graphic_eq_is_read_for_a_model_that_took_over() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    harness.state_mut().devices[0] = equalizer_model(playing_state());
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(harness.state().graphic_eq_reads, 2);
    assert!(!band(&harness, "1 kHz").accesskit_node().is_disabled());
}

/// Lets the clicks from now on count as quick ones, although `click_at` takes a few seconds; the
/// ones before are too old for that.
fn click_quickly(harness: &mut Harness<'_, Fixture>) {
    harness.ctx.options_mut(|options| {
        options.input_options.max_double_click_delay = 4.0;
    });
    harness.run_steps(SCROLL_FRAMES);
}

/// The second of two quick clicks on the rail set the band to 0.
#[test]
fn quick_clicks_on_the_rail_are_a_step_each() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    harness.state_mut().confirms = true;
    click_quickly(&mut harness);
    let above = knob(&harness, "1 kHz", 5.5);
    for tenths in [20, 25, 30] {
        click_at(&mut harness, above);
        assert_eq!(curves_sent(&mut harness), [front_curve(tenths)]);
    }
}

/// The first click brings the knob under the pointer.
#[test]
fn a_quick_click_after_a_step_does_not_set_zero() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    harness.state_mut().confirms = true;
    click_quickly(&mut harness);
    let just_above = knob(&harness, "1 kHz", 1.5) - Vec2::new(0.0, 10.0);
    click_at(&mut harness, just_above);
    assert_eq!(curves_sent(&mut harness), [front_curve(20)]);
    click_at(&mut harness, just_above);
    assert!(curves_sent(&mut harness).is_empty());
}

#[test]
fn a_third_quick_click_on_the_knob_leaves_the_zero() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    harness.state_mut().confirms = true;
    click_quickly(&mut harness);
    let mut model = equalizer_model(playing_state());
    let raised = speaker_curves("500:500:500:500:550:500:500:500:500");
    let curves = (SetupValueKind::EqualizerCurvesOfEach, raised);
    model.state.setup_values.extend([curves]);
    harness.state_mut().devices[0] = model;
    harness.run_steps(SETTLE_FRAMES);
    let at = knob(&harness, "1 kHz", 5.0);
    for sent in [vec![], vec![front_curve(0)], vec![]] {
        click_at(&mut harness, at);
        assert_eq!(curves_sent(&mut harness), sent);
    }
}

/// egui goes on with a drag over a slider greyed meanwhile; let go, it wrote the old band into the
/// new curve.
#[test]
fn a_lock_ends_the_drag_for_good() {
    let mut harness = with_graphic_eq(equalizer_model(playing_state()), WIDE);
    let from = knob(&harness, "1 kHz", 1.5);
    let to = knob(&harness, "1 kHz", -10.0);
    harness.hover_at(from);
    harness.run_steps(2);
    harness.drag_at(from);
    harness.run_steps(2);
    harness.hover_at(to);
    harness.run_steps(2);
    assert_eq!(band_value(&harness, "1 kHz"), "-10.0 dB");

    harness.state_mut().answers_graphic_eq = false;
    harness.state_mut().devices[0].open_graphic_eq();
    harness.run_steps(2);
    assert!(band(&harness, "1 kHz").accesskit_node().is_disabled());
    let lowered = speaker_curves("500:500:500:500:470:500:500:500:500");
    let state = &mut harness.state_mut().devices[0].state;
    let curves = (SetupValueKind::EqualizerCurvesOfEach, lowered);
    state.setup_values.extend([curves]);
    harness.state_mut().answers_graphic_eq = true;
    harness.state_mut().devices[0].open_graphic_eq();
    harness.run_steps(2);

    let on = to + Vec2::new(0.0, 20.0);
    harness.hover_at(on);
    harness.run_steps(2);
    assert_eq!(band_value(&harness, "1 kHz"), "-3.0 dB");
    harness.drop_at(on);
    harness.run_steps(SETTLE_FRAMES);
    assert!(curves_sent(&mut harness).is_empty());
    assert_eq!(band_value(&harness, "1 kHz"), "-3.0 dB");
    let from = knob(&harness, "1 kHz", -3.0);
    drag(&mut harness, from, to);
    assert_eq!(curves_sent(&mut harness), [front_curve(-100)], "a new drag");
}

#[test]
fn curves_that_could_not_be_read_can_be_read_again() {
    for size in [EQUALIZER_WINDOW, SMALLEST_WINDOW_ZOOMED] {
        for language in [Language::English, Language::German] {
            let folder = tempfile::tempdir().expect("temporary folder");
            let model = equalizer_model(playing_state());
            let mut harness = harness_in(vec![model], language, size, folder.path());
            harness.state_mut().graphic_eq_fails = true;
            harness
                .get_by_role_and_label(Role::Tab, tr(language, Text::TabSound))
                .click_accesskit();
            harness.run_steps(SETTLE_FRAMES);
            open_graphic_eq(&mut harness);
            let again = tr(language, Text::InputsReadAgain);
            let window = Rect::from_min_size(Pos2::ZERO, size);
            let notice = tr(language, Text::EqualizerNotRead);
            let notice = harness.get_by_label(notice).rect();
            let button = harness.get_by_role_and_label(Role::Button, again).rect();
            let close = tr(language, Text::Close);
            let close = harness.get_by_role_and_label(Role::Button, close).rect();
            for drawn in [notice, button, close] {
                assert!(window.contains_rect(drawn), "{drawn:?} in {size:?}");
            }
            assert!(!notice.intersects(button), "{notice:?} {button:?}");

            harness.state_mut().graphic_eq_fails = false;
            harness.get_by_role_and_label(Role::Button, again).click();
            harness.run_steps(SETTLE_FRAMES);
            assert_eq!(harness.state().graphic_eq_reads, 2);
            assert!(harness.query_by_label(again).is_none());
            assert!(!band(&harness, "1 kHz").accesskit_node().is_disabled());
        }
    }
}

/// The receiver takes no change then and says nothing.
#[test]
fn with_the_main_zone_off_the_graphic_eq_is_greyed() {
    let mut model = equalizer_model(playing_state());
    model.state.main.power = Some(false);
    let harness = with_graphic_eq(model, WIDE);
    let reason = english(Text::ReasonMainZoneOff);
    assert!(harness.query_by_label(reason).is_some());
    assert!(band(&harness, "1 kHz").accesskit_node().is_disabled());
    assert!(first_switch_disabled(&harness, english(Text::GraphicEq)));
}

/// A 1080p24 picture from the media player on a receiver with the HDMI diagnostics.
fn with_hdmi_diagnostics() -> DeviceModel {
    let mut state = playing_state();
    state.main.source = Some(Source::from_token("MPLAY"));
    state.signal.input_resolution = Some("1080p24".to_owned());
    state.signal.output_resolution = Some("1080p24".to_owned());
    let television = HdmiTelevision {
        connected: Some(true),
        hdr: vec!["HDR10".to_owned(), "HLG".to_owned()],
        ..HdmiTelevision::default()
    };
    state.hdmi.televisions = BTreeMap::from([(HdmiOutput::One, television)]);
    let info = SourceInfo {
        name: Some("Media Player".to_owned()),
        hdcp: Some(HdcpSetting::Auto),
        signal_format: Some(SignalFormat::Enhanced),
        ..SourceInfo::default()
    };
    state.sources.insert("MPLAY".to_owned(), info);
    let mut model = device(LIVING_ROOM, 2, true, state);
    let capabilities = model.capabilities.as_mut().expect("set by `device`");
    capabilities.model = "AVC-X3800H".to_owned();
    model
}

/// The window of the HDMI diagnostics, opened with the button of its card.
fn hdmi_diagnostics_in(
    model: DeviceModel,
    language: Language,
    size: Vec2,
) -> Harness<'static, Fixture> {
    let folder = tempfile::tempdir().expect("temporary folder");
    let mut harness = harness_in(vec![model], language, size, folder.path());
    harness.state_mut()._state_folder = Some(folder);
    let signal = tr(language, Text::TabSignal);
    harness.get_by_role_and_label(Role::Tab, signal).click();
    harness.run_steps(SETTLE_FRAMES);
    let open = tr(language, Text::HdmiDiagnosticsOpen);
    harness.get_by_label(open).scroll_to_me();
    harness.run_steps(SCROLL_FRAMES);
    click_button(&mut harness, open);
    harness
}

fn shows_hdmi_diagnostics(harness: &Harness<'_, Fixture>) -> bool {
    let report = english(Text::HdmiReport);
    harness.query_by_label(report).is_some()
}

const HDMI_TESTS: [(Text, HdmiTest); 3] = [
    (Text::HdmiVideoTest, HdmiTest::Video),
    (Text::HdmiAudioTest, HdmiTest::Audio),
    (Text::HdmiInputTest, HdmiTest::Input),
];

fn is_reading_hdmi_lists(harness: &Harness<'_, Fixture>) -> bool {
    let model = &harness.state().devices[0];
    model.hdmi_diagnostics.reads.state().is_some()
}

#[test]
fn the_hdmi_card_opens_the_diagnostics_and_each_button_runs_its_test() {
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = hdmi_diagnostics_in(with_hdmi_diagnostics(), Language::English, size);
    assert!(is_reading_hdmi_lists(&harness));
    for (name, test) in HDMI_TESTS {
        harness.state_mut().actions.clear();
        click_button(&mut harness, english(name));
        let run = (LIVING_ROOM.to_owned(), Action::RunHdmiTest(test));
        assert_eq!(harness.state().actions, [run], "{name:?}");
    }
    click_button(&mut harness, english(Text::Close));
    assert!(!shows_hdmi_diagnostics(&harness));
    assert!(!is_reading_hdmi_lists(&harness));
}

#[test]
fn a_running_hdmi_test_locks_the_window() {
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = hdmi_diagnostics_in(with_hdmi_diagnostics(), Language::English, size);
    let diagnostics = &mut harness.state_mut().devices[0].hdmi_diagnostics;
    diagnostics.start(HdmiTest::Video, KnownSource::MediaPlayer);
    harness.run_steps(SETTLE_FRAMES);
    let running = english(Text::HdmiTestRunning);
    assert!(harness.query_by_label(running).is_some());
    let tests = HDMI_TESTS.map(|(name, _)| name);
    let locked = tests.into_iter().chain([Text::HdmiReport, Text::Close]);
    for name in locked.clone() {
        assert!(button_disabled(&harness, english(name)), "{name:?}");
    }
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    assert!(shows_hdmi_diagnostics(&harness), "closed by Escape");

    let diagnostics = &mut harness.state_mut().devices[0].hdmi_diagnostics;
    diagnostics.finish(Err(Error::Shutdown));
    harness.run_steps(SETTLE_FRAMES);
    for name in locked {
        assert!(!button_disabled(&harness, english(name)), "{name:?}");
    }
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    assert!(!shows_hdmi_diagnostics(&harness));
}

#[test]
fn the_hdmi_report_goes_to_the_clipboard() {
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = hdmi_diagnostics_in(with_hdmi_diagnostics(), Language::English, size);
    let report = english(Text::HdmiReport);
    harness.get_by_role_and_label(Role::Button, report).click();
    let mut copied = None;
    for _ in 0..SETTLE_FRAMES {
        harness.step();
        for command in &harness.output().platform_output.commands {
            if let OutputCommand::CopyText(text) = command {
                copied = Some(text.clone());
            }
        }
    }
    let copied = copied.expect("a copied text");
    assert!(copied.contains("Model: AVC-X3800H"), "{copied}");
    assert!(!copied.contains(LIVING_ROOM), "{copied}");
}

/// The longest result and hint in the smallest windows: nothing leaves the window at its side and
/// the buttons stay.
#[test]
fn the_hdmi_diagnostics_fit_small_windows_in_both_languages() {
    for size in [
        Vec2::new(640.0, 480.0),
        Vec2::new(520.0, 480.0),
        SMALLEST_WINDOW,
    ] {
        for language in Language::ALL {
            let mut model = with_hdmi_diagnostics();
            let diagnostics = &mut model.hdmi_diagnostics;
            diagnostics.start(HdmiTest::Video, KnownSource::MediaPlayer);
            diagnostics.finish(Ok(HdmiTestRun {
                source: KnownSource::MediaPlayer,
                result: HdmiTestResult::Failed(HdmiFault::Known(HdmiFaultPart::Player, 11)),
                signals: None,
                television_hdcp: None,
                is_ended: false,
            }));
            let harness = hdmi_diagnostics_in(model, language, size);
            let case = format!("{size:?} {language:?}");
            let window = Rect::from_min_size(Pos2::ZERO, size);
            for name in [Text::HdmiReport, Text::Close] {
                let button = harness.get_by_role_and_label(Role::Button, tr(language, name));
                assert!(window.contains_rect(button.rect()), "{case}: {name:?}");
            }
            let close = harness.get_by_role_and_label(Role::Button, tr(language, Text::Close));
            let edge = close.rect().right();
            let words = [
                Text::HdmiPlayerSends,
                Text::HdmiTelevisionTakes,
                Text::HdmiVideoTest,
                Text::HdmiInputTest,
            ];
            for name in words {
                let rect = harness.get_by_label(tr(language, name)).rect();
                assert!(rect.right() <= edge, "{case}: {name:?} {rect:?}");
            }
            let result = harness.query_all_by_role(Role::Label).filter(|label| {
                let text = label.accesskit_node().value().unwrap_or_default();
                text.contains("V1-11") || text.contains("4K/8K")
            });
            let mut seen = 0;
            for label in result {
                seen += 1;
                assert!(label.rect().right() <= edge, "{case}: {:?}", label.rect());
            }
            assert!(seen > 0, "{case}: the result is there");
        }
    }
}

/// "up to 4K 120 Hz" ended in dots there, as every longer list of HDR formats did.
#[test]
fn what_the_tv_takes_is_never_cut_off_in_a_small_window() {
    let mut model = with_hdmi_diagnostics();
    let televisions = &mut model.state.hdmi.televisions;
    let television = televisions.get_mut(&HdmiOutput::One).expect("a TV");
    television.hdr.insert(1, "Dolby Vision".to_owned());
    let size = Vec2::new(520.0, 480.0);
    let harness = hdmi_diagnostics_in(model, Language::English, size);
    let formats = rect_of(&harness, "HDR10, Dolby Vision, HLG");
    let name = rect_of(&harness, "TV on HDMI 1");
    assert!(
        formats.height() > 1.5 * name.height(),
        "one cut line: {formats:?}"
    );
    let tests = rect_of(&harness, english(Text::HdmiTests));
    assert!(formats.bottom() < tests.top());
}

#[test]
fn a_receiver_without_the_hdmi_tests_has_no_button_for_them() {
    let mut model = with_hdmi_diagnostics();
    model.capabilities.as_mut().expect("known").model = "AVR-X3600H".to_owned();
    let harness = harness_on(Text::TabSignal, vec![model], Vec2::new(1200.0, 900.0));
    assert!(harness.query_by_label(english(Text::HdmiCard)).is_some());
    let open = english(Text::HdmiDiagnosticsOpen);
    assert!(harness.query_by_label(open).is_none());
}

/// What a cable test left on the media player; the card and the window offer it.
fn left_after_a_cable_test() -> KeptCableTest {
    let text = "source = \"MPLAY\"
[receiver]
mac = \"0123456789abcdef\"
[settings.limits]
[settings.formats]
MPLAY = \"ENH\"
[settings.hdcp]
[settings.lists.hdmi_maximum_resolutions]
MPLAY = \"4K18G\"
";
    let record: CableTestRecord = toml::from_str(text).expect("a record");
    KeptCableTest::new(&record).expect("an entry")
}

fn cable_result(passed_from: usize) -> CableTestRun {
    let rates = CableRate::ALL.into_iter().enumerate();
    let rates = rates.map(|(index, rate)| (rate, index >= passed_from));
    CableTestRun {
        result: Ok(rates.collect()),
        is_ended: true,
        restore: CableTestRestore::Done,
    }
}

fn shows_guide(harness: &Harness<'_, Fixture>) -> bool {
    let start = english(Text::HdmiCableStart);
    harness.query_by_label(start).is_some()
}

#[test]
fn the_cable_test_starts_from_its_guide_only() {
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = hdmi_diagnostics_in(with_hdmi_diagnostics(), Language::English, size);
    let open = english(Text::HdmiCableTestOpen);
    click_button(&mut harness, open);
    for step in [
        Text::HdmiCableGuidePower,
        Text::HdmiCableGuideUnplug,
        Text::HdmiCableGuidePlug,
        Text::HdmiCableGuideStart,
        Text::HdmiCableGuideBack,
    ] {
        assert!(harness.query_by_label(english(step)).is_some(), "{step:?}");
    }
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    assert!(!shows_guide(&harness));
    assert!(shows_hdmi_diagnostics(&harness), "only the guide closed");
    click_button(&mut harness, open);
    click_button(&mut harness, english(Text::Cancel));
    assert!(!shows_guide(&harness));
    assert!(harness.state().actions.is_empty(), "nothing started yet");

    click_button(&mut harness, open);
    click_button(&mut harness, english(Text::HdmiCableStart));
    assert!(!shows_guide(&harness));
    let test = (LIVING_ROOM.to_owned(), Action::TestHdmiCable);
    assert_eq!(harness.state().actions, [test]);
}

#[test]
fn settings_left_are_offered_in_the_card_and_in_the_window() {
    let mut model = with_hdmi_diagnostics();
    let left = Some(left_after_a_cable_test());
    model.hdmi_diagnostics.set_left_settings(left);
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = harness_on(Text::TabSignal, vec![model], size);
    let put_back = english(Text::HdmiPutBack);
    let asked = [(LIVING_ROOM.to_owned(), Action::PutHdmiSettingsBack)];
    let says = |harness: &Harness<'_, Fixture>| {
        let notice = harness.query_by_label_contains("After a cable test");
        notice.is_some()
    };
    assert!(says(&harness));
    harness.get_by_label(put_back).scroll_to_me();
    harness.run_steps(SCROLL_FRAMES);
    click_button(&mut harness, put_back);
    assert_eq!(harness.state().actions, asked);

    let mut model = with_hdmi_diagnostics();
    let left = Some(left_after_a_cable_test());
    model.hdmi_diagnostics.set_left_settings(left);
    let mut harness = hdmi_diagnostics_in(model, Language::English, size);
    let keep = english(Text::HdmiKeep);
    assert!(harness.query_by_label(keep).is_none(), "nothing failed yet");
    // The card behind the window has the same button; the window's is drawn last.
    let buttons: Vec<Rect> = harness
        .query_all_by_role_and_label(Role::Button, put_back)
        .map(|button| button.rect())
        .collect();
    assert_eq!(buttons.len(), 2);
    assert!(button_disabled(&harness, english(Text::HdmiCableTestOpen)));
    harness.state_mut().actions.clear();
    let button = harness
        .query_all_by_role_and_label(Role::Button, put_back)
        .last();
    button.expect("the window's").click();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(harness.state().actions, asked);
}

/// With all of it at once, nothing leaves the window and the buttons stay in it.
#[test]
fn the_cable_test_fits_small_windows_in_both_languages() {
    for size in [Vec2::new(520.0, 480.0), SMALLEST_WINDOW] {
        for language in Language::ALL {
            let case = format!("{size:?} {language:?}");
            let window = Rect::from_min_size(Pos2::ZERO, size);
            let word = |text: Text| tr(language, text);
            let mut harness = hdmi_diagnostics_in(with_hdmi_diagnostics(), language, size);
            harness
                .get_by_label(word(Text::HdmiCableTestOpen))
                .scroll_to_me();
            harness.run_steps(SCROLL_FRAMES);
            click_button(&mut harness, word(Text::HdmiCableTestOpen));
            for name in [
                Text::HdmiCableGuidePower,
                Text::HdmiCableGuideBack,
                Text::HdmiCableStart,
            ] {
                let rect = harness.get_by_label(word(name)).rect();
                assert!(window.contains_rect(rect), "{case}: {name:?} {rect:?}");
            }

            let mut model = with_hdmi_diagnostics();
            let diagnostics = &mut model.hdmi_diagnostics;
            diagnostics.start_cable_test();
            diagnostics.finish_cable_test(Ok(CableTestRun {
                restore: CableTestRestore::Different,
                ..cable_result(3)
            }));
            diagnostics.set_left_settings(Some(left_after_a_cable_test()));
            let harness = hdmi_diagnostics_in(model, language, size);
            let close = harness.get_by_role_and_label(Role::Button, word(Text::Close));
            assert!(window.contains_rect(close.rect()), "{case}");
            let edge = close.rect().right();
            for text in [word(Text::HdmiCableTelevisionBack), "Gbit/s"] {
                let labels = harness.query_all_by_label_contains(text);
                let right = labels.map(|label| label.rect().right()).fold(0.0, f32::max);
                assert!(right > 0.0 && right <= edge, "{case}: {text} {right}");
            }
            let put_back = harness
                .query_all_by_role_and_label(Role::Button, word(Text::HdmiPutBack))
                .last();
            let put_back = put_back.expect("the window's button").rect();
            assert!(window.contains_rect(put_back), "{case}: {put_back:?}");
            let keep = harness
                .query_all_by_role_and_label(Role::Button, word(Text::HdmiKeep))
                .last();
            let keep = keep.expect("the window's button").rect();
            assert!(window.contains_rect(keep), "{case}: {keep:?}");
        }
    }
}

#[test]
fn copying_the_report_is_confirmed_for_a_moment() {
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = hdmi_diagnostics_in(with_hdmi_diagnostics(), Language::English, size);
    let copied = english(Text::HdmiReportCopied);
    assert!(harness.query_by_label(copied).is_none());
    click_button(&mut harness, english(Text::HdmiReport));
    assert!(harness.query_by_label(copied).is_some());
    let now = |harness: &Harness<'_, Fixture>| harness.ctx.input(|input| input.time);
    let later = now(&harness) + 3.0;
    while now(&harness) < later {
        harness.step();
    }
    assert!(harness.query_by_label(copied).is_none());
}

/// The rows that ask for a read of the TV and the signal are hidden; the window shows the values
/// all the same.
#[test]
fn the_hdmi_window_has_its_values_read_without_the_rows_of_the_card() {
    let hidden = "start_tab = \"last_used\"

[customisations.AVC-X3800H]
collected = []
hidden = [HIDDEN]
";
    let folder = tempfile::tempdir().expect("temporary folder");
    let items = [
        "item.hdmi_television",
        "item.hdmi_signal.hdr",
        "item.hdmi_signal.colour_space",
        "item.hdmi_signal.pixel_depth",
        "item.hdmi_signal.colorimetry",
        "item.hdmi_signal.frl_rate",
        "item.hdmi_setting.hdcp",
        "item.hdmi_setting.signal_format",
    ];
    let items = items.map(|item| format!("\"{item}\"")).join(", ");
    let state = hidden.replace("HIDDEN", &items);
    std::fs::write(folder.path().join("denon-desktop.state.toml"), state).expect("write");
    let size = Vec2::new(1200.0, 900.0);
    let models = vec![with_hdmi_diagnostics()];
    let mut harness = harness_in(models, Language::English, size, folder.path());
    open_tab(&mut harness, Text::TabSignal);
    harness.state_mut().dashboard.take_hdmi_card_drawn();
    harness.run_steps(SETTLE_FRAMES);
    let asked = harness.state_mut().dashboard.take_hdmi_card_drawn();
    assert_eq!(asked, None, "the card is drawn without those rows");
    click_button(&mut harness, english(Text::HdmiDiagnosticsOpen));
    let asked = harness.state_mut().dashboard.take_hdmi_card_drawn();
    assert_eq!(asked.as_deref(), Some(LIVING_ROOM));
}

/// After a restart nothing pointed at the settings left when the card was hidden or not looked at.
#[test]
fn settings_left_are_noted_for_the_device_on_every_tab() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let hidden = "start_tab = \"last_used\"

[customisations.AVC-X3800H]
collected = []
hidden = [\"section.hdmi\"]
";
    std::fs::write(folder.path().join("denon-desktop.state.toml"), hidden).expect("write");
    let mut model = with_hdmi_diagnostics();
    let left = Some(left_after_a_cable_test());
    model.hdmi_diagnostics.set_left_settings(left);
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = harness_in(vec![model], Language::English, size, folder.path());
    let notice = english(Text::HdmiLeftNotice);
    for tab in [Text::TabSignal, Text::TabListen, Text::TabSound] {
        open_tab(&mut harness, tab);
        assert!(harness.query_by_label(notice).is_some(), "{tab:?}");
    }
    click_button(&mut harness, english(Text::HdmiGoToDiagnostics));
    assert!(shows_hdmi_diagnostics(&harness));
    let put_back = english(Text::HdmiPutBack);
    assert!(harness.query_by_label(put_back).is_some());
}

#[test]
fn giving_up_the_settings_left_asks_first() {
    let mut model = with_hdmi_diagnostics();
    let diagnostics = &mut model.hdmi_diagnostics;
    diagnostics.set_left_settings(Some(left_after_a_cable_test()));
    diagnostics.start_restore();
    diagnostics.finish_restore(Ok(CableTestRestore::Different));
    confirmed_change(&mut model, &main_mute(true), 0.0);
    model.state.main.muted = Some(true);
    let size = Vec2::new(1200.0, 900.0);
    let mut harness = harness_on(Text::TabSignal, vec![model], size);
    let keep = english(Text::HdmiKeep);
    harness.get_by_label(keep).scroll_to_me();
    harness.run_steps(SCROLL_FRAMES);
    click_button(&mut harness, keep);
    let asked = |action| [(LIVING_ROOM.to_owned(), action)];
    assert_eq!(
        harness.state().actions,
        asked(Action::AskToKeepHdmiSettings)
    );

    let answers = [
        (Text::Cancel, Action::DropKeepQuestion),
        (Text::HdmiKeep, Action::KeepHdmiSettings),
    ];
    for (button, action) in answers {
        let state = harness.state_mut();
        state.actions.clear();
        state.devices[0].hdmi_diagnostics.ask_to_keep(None);
        harness.run_steps(SETTLE_FRAMES);
        let question = harness.query_by_label_contains("Nothing is sent to the receiver.");
        assert!(question.is_some());
        press_ctrl_z(&mut harness);
        let undos = &harness.state().undos;
        assert!(undos.is_empty(), "the question keeps the keys");
        let button = harness
            .query_all_by_role_and_label(Role::Button, english(button))
            .last();
        button.expect("the question's button").click();
        harness.step();
        let model = &mut harness.state_mut().devices[0];
        model.hdmi_diagnostics.end_keep_question();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(harness.state().actions, asked(action));
    }
}

/// The layout with what plays and the volume above the tabs, in `language`; `looks` are further
/// lines of the settings' `[appearance]`.
fn header_harness_in(
    devices: Vec<DeviceModel>,
    size: Vec2,
    language: Language,
    looks: &str,
) -> Harness<'static, Fixture> {
    let folder = tempfile::tempdir().expect("temporary folder");
    let state = format!("{RECEIVER_TABS_STATE}\n[appearance]\nlayout = \"player_header\"\n{looks}");
    std::fs::write(folder.path().join("denon-desktop.state.toml"), state).expect("write");
    let mut harness = harness_in(devices, language, size, folder.path());
    harness.state_mut()._state_folder = Some(folder);
    harness
}

fn header_harness(devices: Vec<DeviceModel>, size: Vec2) -> Harness<'static, Fixture> {
    header_harness_in(devices, size, Language::English, "")
}

/// The window the app opens with.
const FIRST_WINDOW: Vec2 = Vec2::new(1200.0, 780.0);

fn main_zone(language: Language, part: Text) -> String {
    format!("{}: {}", tr(language, Text::MainZone), tr(language, part))
}

fn strip_name(part: Text) -> String {
    main_zone(Language::English, part)
}

fn player() -> DeviceModel {
    let mut model = device(LIVING_ROOM, 2, true, player_state());
    model.state.main.source = Some(Source::from_token("NET"));
    model
}

fn station() -> DeviceModel {
    let mut model = player();
    model.state.media = Some(NowPlaying {
        song: Some("Song A".to_owned()),
        station: Some("Radio C".to_owned()),
        source_name: Some("TuneIn".to_owned()),
        kind: Some(MediaKind::Station),
        ..NowPlaying::default()
    });
    model
}

fn is_disabled(harness: &Harness<'_, Fixture>, role: Role, label: &str) -> bool {
    harness
        .get_by_role_and_label(role, label)
        .accesskit_node()
        .is_disabled()
}

fn tab_names(harness: &Harness<'_, Fixture>) -> Vec<String> {
    let names = DashboardTab::ALL
        .into_iter()
        .chain([DashboardTab::Home])
        .map(|tab| english(tab.title()).to_owned());
    names
        .filter(|name| harness.query_by_role_and_label(Role::Tab, name).is_some())
        .collect()
}

fn accent(harness: &Harness<'_, Fixture>) -> Color32 {
    Tokens::get(&harness.ctx).accent
}

#[test]
fn the_classic_layout_has_no_player_header() {
    let harness = harness(vec![player()], WIDE);
    for part in [Text::Volume, Text::Mute, Text::Power] {
        assert!(harness.query_by_label(&strip_name(part)).is_none());
    }
    assert_eq!(Tokens::get(&harness.ctx), Tokens::dark());
}

/// The choice shows at once and is stored; the way back brings every row back where it was.
#[test]
fn the_layout_is_chosen_in_the_settings() {
    let mut harness = harness(vec![player()], FIRST_WINDOW);
    let rows = |harness: &Harness<'_, Fixture>| {
        let labels = harness.query_all_by_role(Role::Label);
        labels.map(|label| label.rect()).collect::<Vec<_>>()
    };
    let classic = rows(&harness);
    open_appearance_menu(&mut harness);
    click_button(&mut harness, english(Text::LayoutPlayerHeader));
    let slider = strip_name(Text::Volume);
    assert!(harness.query_by_label(&slider).is_some());
    let row = harness.query_by_role_and_label(Role::Slider, english(Text::Volume));
    assert!(row.is_none(), "left to the strip");
    assert!(harness.query_by_label(english(Text::NowPlaying)).is_none());
    assert_eq!(
        stored_appearance(&harness).layout,
        DashboardLayout::PlayerHeader
    );
    assert_ne!(Tokens::get(&harness.ctx).canvas, Tokens::dark().canvas);
    click_button(&mut harness, english(Text::LayoutClassic));
    click_button(&mut harness, english(Text::Close));
    assert!(harness.query_by_label(&slider).is_none());
    assert_eq!(rows(&harness), classic);
    assert_eq!(stored_appearance(&harness).layout, DashboardLayout::Classic);
    assert!(
        harness.state().dashboard.customisations[TEST_MODEL]
            .order
            .is_empty()
    );
}

/// The strip's buttons and the bar beside them keep their places while a notice comes above.
#[test]
fn the_position_in_the_player_header_can_be_dragged() {
    let mut model = player();
    model.state.playback = seekable_state(PlayState::Pause).playback;
    let mut harness = header_harness(vec![model], FIRST_WINDOW);
    let (from, to) = (bar_at(&harness, 0.25), bar_at(&harness, 0.5));
    press(&mut harness, from);
    harness.state_mut().devices[0].note_undo(Notice::Unconfirmed);
    harness.run_steps(2);
    let to = eframe::egui::pos2(to.x, bar_at(&harness, 0.5).y);
    move_to(&mut harness, to);
    release(&mut harness, to);
    assert_eq!(jumps(&harness), [(TITLE, 100)]);
}

#[test]
fn every_control_of_the_player_header_sends_what_its_row_sends() {
    let zone = Zone::Main;
    let playback = |command| Action::Playback(command);
    let presses = [
        (
            english(Text::Previous).to_owned(),
            playback(PlaybackCommand::Previous),
        ),
        (
            english(Text::Pause).to_owned(),
            playback(PlaybackCommand::Pause),
        ),
        (
            english(Text::Stop).to_owned(),
            playback(PlaybackCommand::Stop),
        ),
        (
            english(Text::Next).to_owned(),
            playback(PlaybackCommand::Next),
        ),
        (
            format!("{}: off", english(Text::Shuffle)),
            playback(PlaybackCommand::SetShuffle(true)),
        ),
        (
            repeat_label(Text::RepeatOff),
            playback(PlaybackCommand::SetRepeat(Repeat::All)),
        ),
        (
            strip_name(Text::Quieter),
            Action::StepVolume { zone, up: false },
        ),
        (
            strip_name(Text::Louder),
            Action::StepVolume { zone, up: true },
        ),
        (strip_name(Text::Mute), Action::Mute { zone, muted: true }),
        (
            strip_name(Text::Power),
            Action::ZonePower { zone, on: false },
        ),
    ];
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    for (label, action) in presses {
        harness.state_mut().actions.clear();
        click_button(&mut harness, &label);
        let sent = [(LIVING_ROOM.to_owned(), action)];
        assert_eq!(harness.state().actions, sent, "{label}");
    }
    click_button(&mut harness, english(Text::Library));
    let library = harness.state_mut().dashboard.take_library_request();
    assert_eq!(
        library,
        Some((LIVING_ROOM.to_owned(), LibrarySection::Favourites))
    );
}

/// The strip is no way past "Allow loud" or the receiver's own limit.
#[test]
fn the_player_headers_volume_keeps_its_ceiling() {
    for size in [FIRST_WINDOW, SMALLEST_WINDOW, SMALLEST_WINDOW_ZOOMED] {
        let mut model = player();
        model.state.maximum_volume = Some(volume(10.0));
        let mut harness = header_harness(vec![model], size);
        for (loud, ceiling) in [(false, 0.0), (true, 10.0)] {
            harness.state_mut().dashboard.view.loud = loud;
            harness.run_steps(SETTLE_FRAMES);
            harness.state_mut().actions.clear();
            let name = strip_name(Text::Volume);
            let slider = harness.get_by_role_and_label(Role::Slider, &name);
            assert_eq!(slider.accesskit_node().max_numeric_value(), Some(ceiling));
            let place = slider.rect();
            let past_the_end = Pos2::new(place.right() + 40.0, place.center().y);
            drag(&mut harness, place.center(), past_the_end);
            let highest = harness
                .state()
                .actions
                .iter()
                .map(|(_, action)| match action {
                    Action::SetVolume {
                        zone: Zone::Main,
                        decibels,
                    } => *decibels,
                    other => panic!("{other:?}"),
                });
            let highest = highest.fold(f32::MIN, f32::max);
            assert_eq!(f64::from(highest), ceiling, "{size} loud {loud}");
        }
    }
}

/// Each control waits for its own answer, as its row does; the slider never does.
#[test]
fn a_control_of_the_player_header_waits_for_its_answer() {
    let pause = english(Text::Pause).to_owned();
    let louder = strip_name(Text::Louder);
    let quieter = strip_name(Text::Quieter);
    let (mute, power) = (strip_name(Text::Mute), strip_name(Text::Power));
    let slider = strip_name(Text::Volume);
    let zone = Zone::Main;
    let cases = [
        (Action::Playback(PlaybackCommand::Pause), vec![&pause]),
        (
            Action::StepVolume { zone, up: true },
            vec![&louder, &quieter],
        ),
        (Action::Mute { zone, muted: true }, vec![&mute]),
        (Action::ZonePower { zone, on: false }, vec![&power]),
    ];
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    for (action, locked) in cases {
        let mut model = player();
        let sent = model.submit(&action, Origin::Click, 0.0, CLOCK, false);
        assert!(sent.request().is_some(), "{action:?}");
        harness.state_mut().devices = vec![model];
        harness.run_steps(SETTLE_FRAMES);
        for button in [&pause, &louder, &quieter, &mute, &power] {
            assert_eq!(
                is_disabled(&harness, Role::Button, button),
                locked.contains(&button),
                "{button} after {action:?}"
            );
        }
        assert!(!is_disabled(&harness, Role::Slider, &slider));
    }
}

#[test]
fn off_the_zone_keeps_only_its_power_and_offline_nothing_can_be_used() {
    let volume_parts = [Text::Louder, Text::Quieter, Text::Mute].map(strip_name);
    let (slider, power) = (strip_name(Text::Volume), strip_name(Text::Power));
    let mut off = player();
    off.state.main.power = Some(false);
    let mut harness = header_harness(vec![off], FIRST_WINDOW);
    for part in &volume_parts {
        assert!(is_disabled(&harness, Role::Button, part), "{part}");
    }
    assert!(is_disabled(&harness, Role::Slider, &slider));
    assert!(harness.query_by_label(english(Text::ZoneIsOff)).is_some());
    click_button(&mut harness, &power);
    let on = Action::ZonePower {
        zone: Zone::Main,
        on: true,
    };
    assert_eq!(harness.state().actions, [(LIVING_ROOM.to_owned(), on)]);
    let low = header_harness(harness.state().devices.clone(), SMALLEST_WINDOW_ZOOMED);
    let mute = strip_name(Text::Mute);
    assert!(is_disabled(&low, Role::Button, &mute), "the low strip");

    harness.state_mut().devices[0].connection = ConnectionState::Disconnected;
    harness.run_steps(SETTLE_FRAMES);
    let words = [Text::Library, Text::Pause].map(|text| english(text).to_owned());
    for part in volume_parts.iter().chain(&words).chain([&power]) {
        assert!(is_disabled(&harness, Role::Button, part), "{part}");
    }
    assert!(is_disabled(&harness, Role::Slider, &slider));
}

/// A station needs what its rows gave: its name, the service, the way to keep it and why two
/// buttons do nothing.
#[test]
fn a_station_in_the_player_header_can_be_saved() {
    for size in [FIRST_WINDOW, SMALLEST_WINDOW] {
        let mut harness = header_harness(vec![station()], size);
        assert!(harness.query_by_label("Song A").is_some());
        assert!(harness.query_by_label("Radio C, TuneIn").is_some());
        let note = english(Text::NotForStation);
        assert!(harness.query_by_label_contains(note).is_some(), "{size}");
        for button in [Text::Previous, Text::Next] {
            assert!(is_disabled(&harness, Role::Button, english(button)));
        }
        click_button(&mut harness, english(Text::SaveFavourite));
        let sent = [(LIVING_ROOM.to_owned(), Action::AddFavourite)];
        assert_eq!(harness.state().actions, sent);
        let title = harness.state_mut().devices[0].state.media.as_mut();
        title.expect("media").kind = Some(MediaKind::Track);
        harness.run_steps(SETTLE_FRAMES);
        let save = harness.query_by_label(english(Text::SaveFavourite));
        assert!(save.is_none(), "only a station is saved");
    }
}

/// Without HEOS: the source, how it is heard and what arrives; the signal line would repeat it.
#[test]
fn a_source_without_heos_shows_its_name_and_signal() {
    let mut model = living_room();
    model.state.signal.sample_rate = Some("48 kHz".to_owned());
    model.state.signal.output_resolution = Some(denon_core::NO_RESOLUTION.to_owned());
    let harness = header_harness(vec![model], FIRST_WINDOW);
    let picture = harness.query_by_role_and_label(Role::Image, "Blu-ray");
    assert!(picture.is_some());
    assert!(harness.query_by_label("STEREO, Dirac Movie").is_some());
    for value in ["Dolby Atmos", "48 kHz"] {
        assert_eq!(harness.query_all_by_label(value).count(), 1, "{value}");
    }
    let no_signal = harness.query_by_label(denon_core::NO_RESOLUTION);
    assert!(no_signal.is_none(), "not a value to read");
    assert!(harness.query_by_label(english(Text::Pause)).is_none());
    let heos = header_harness(vec![player()], FIRST_WINDOW);
    assert!(heos.query_by_label("Dolby Atmos").is_some(), "the line");
}

/// Before the receiver has told anything the strip stands as it will: nothing jumps.
#[test]
fn an_unknown_receiver_has_the_same_strip() {
    let empty = device(LIVING_ROOM, 2, true, ReceiverState::default());
    let unknown = header_harness(vec![empty], FIRST_WINDOW);
    let known = header_harness(vec![player()], FIRST_WINDOW);
    let slider = |harness: &Harness<'_, Fixture>| {
        let name = strip_name(Text::Volume);
        let slider = harness.get_by_role_and_label(Role::Slider, &name);
        (slider.rect(), slider.accesskit_node().is_disabled())
    };
    let listen = |harness: &Harness<'_, Fixture>| {
        let tab = harness.get_by_role_and_label(Role::Tab, english(Text::TabListen));
        tab.rect()
    };
    assert_eq!(slider(&unknown), (slider(&known).0, true));
    assert_eq!(listen(&unknown), listen(&known));
    assert!(unknown.query_all_by_label(UNKNOWN_VALUE).count() >= 2);
}

/// On the zone 2 tab both zones have a volume: a screen reader could not tell them apart.
#[test]
fn zone_2_and_the_player_header_have_names_of_their_own() {
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    open_tab(&mut harness, Text::TabZone2);
    for (role, part) in [
        (Role::Slider, Text::Volume),
        (Role::Button, Text::Mute),
        (Role::Switch, Text::Power),
    ] {
        let plain = harness.query_all_by_role_and_label(role, english(part));
        assert_eq!(plain.count(), 1, "{part:?} of zone 2");
        assert_eq!(harness.query_all_by_label(&strip_name(part)).count(), 1);
    }
    for (part, state) in [(Text::Mute, Toggled::False), (Text::Power, Toggled::True)] {
        let name = strip_name(part);
        let button = harness.get_by_role_and_label(Role::Button, &name);
        assert_eq!(button.accesskit_node().toggled(), Some(state), "{name}");
    }
    harness.check_accessibility();
}

#[test]
fn tab_walks_the_player_header_in_reading_order() {
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    let expected = [
        english(Text::Previous).to_owned(),
        english(Text::Pause).to_owned(),
        english(Text::Stop).to_owned(),
        english(Text::Next).to_owned(),
        format!("{}: off", english(Text::Shuffle)),
        repeat_label(Text::RepeatOff),
        english(Text::Library).to_owned(),
        strip_name(Text::Quieter),
        strip_name(Text::Louder),
        strip_name(Text::Mute),
        strip_name(Text::Power),
        strip_name(Text::Volume),
        english(Text::TabListen).to_owned(),
    ];
    harness.get_by_label(&expected[0]).focus();
    harness.run_steps(2);
    for name in &expected {
        let focused = harness.get_by(|node| node.is_focused());
        assert_eq!(focused.accesskit_node().label().as_ref(), Some(name));
        let ring = Tokens::get(&harness.ctx).accent_foreground();
        let place = focused.rect();
        let has_ring = harness.output().shapes.iter().any(|clipped| {
            matches!(&clipped.shape, eframe::egui::Shape::Rect(shape)
                if shape.stroke.color == ring
                    && shape.stroke.width > 1.0
                    && shape.rect.expand(0.5).contains_rect(place))
        });
        let is_slider = *name == strip_name(Text::Volume);
        assert!(has_ring || is_slider, "{name}");
        harness.key_press(Key::Tab);
        harness.run_steps(2);
    }
}

/// A notice above the strip and the next title came while the volume was dragged: the drag must
/// not end on them.
#[test]
fn a_volume_drag_goes_on_while_a_notice_and_a_title_change() {
    for size in [FIRST_WINDOW, SMALLEST_WINDOW, SMALLEST_WINDOW_ZOOMED] {
        let mut harness = header_harness(vec![player()], size);
        let slider = |harness: &Harness<'_, Fixture>| {
            let name = strip_name(Text::Volume);
            harness.get_by_role_and_label(Role::Slider, &name).rect()
        };
        let place = slider(&harness);
        harness.hover_at(place.center());
        harness.run_steps(2);
        harness.drag_at(place.center());
        harness.run_steps(2);
        let steps: [fn(&mut DeviceModel); 3] = [
            |model| model.note_undo(Notice::Unconfirmed),
            |model| {
                let media = model.state.media.as_mut().expect("media");
                media.song = Some("Another song".to_owned());
                media.image_url = Some("http://covers.test/another.jpg".to_owned());
                media.kind = Some(MediaKind::Station);
            },
            |model| model.state.playback = None,
        ];
        for (index, change) in steps.into_iter().enumerate() {
            change(&mut harness.state_mut().devices[0]);
            harness.run_steps(2);
            harness.state_mut().actions.clear();
            let x = place.left() + place.width() * (0.2 + 0.1 * index as f32);
            harness.hover_at(Pos2::new(x, slider(&harness).center().y));
            harness.run_steps(2);
            let moves = harness.state().actions.iter();
            let volumes = moves.filter(|(_, action)| matches!(action, Action::SetVolume { .. }));
            assert!(volumes.count() > 0, "{size}, change {index}");
        }
        assert_ne!(
            slider(&harness).top(),
            place.top(),
            "the notice took a line"
        );
    }
}

/// Both read on the strip as they are.
const RED_COVER: Rgb = Rgb([228, 114, 88]);
const GREEN_COVER: Rgb = Rgb([90, 200, 110]);

fn receive_cover(model: &mut DeviceModel, url: &str, accent: Option<Rgb>) {
    let picture = CoverImage {
        size: [2, 2],
        rgba: vec![u8::MAX; 16],
        accent,
    };
    model.covers.receive(url, Ok(picture));
}

/// `model` with its cover loaded.
fn with_cover(mut model: DeviceModel, accent: Rgb) -> DeviceModel {
    receive_cover(&mut model, COVER_URL, Some(accent));
    model
}

fn colour(rgb: Rgb) -> Color32 {
    let [red, green, blue] = rgb.0;
    Color32::from_rgb(red, green, blue)
}

/// At each new title the window turned blue until the next cover was there.
#[test]
fn the_accent_follows_the_cover_without_a_flash() {
    let mut harness = header_harness(vec![with_cover(player(), RED_COVER)], FIRST_WINDOW);
    assert_eq!(accent(&harness), colour(RED_COVER));
    let next = "http://covers.test/next.jpg";
    let model = &mut harness.state_mut().devices[0];
    let media = model.state.media.as_mut().expect("media");
    media.image_url = Some(next.to_owned());
    assert!(model.covers.wants(next));
    for _ in 0..SETTLE_FRAMES {
        harness.step();
        assert_eq!(accent(&harness), colour(RED_COVER), "while it loads");
    }
    receive_cover(&mut harness.state_mut().devices[0], next, Some(GREEN_COVER));
    harness.step();
    assert_eq!(accent(&harness), colour(GREEN_COVER));
    harness.state_mut().devices[0].state.main.source = Some(Source::from_token("BD"));
    harness.step();
    let settings = Tokens::of_settings(&harness.state().dashboard.view.appearance, true);
    assert_eq!(accent(&harness), settings.accent, "no cover");
}

#[test]
fn a_receiver_switched_to_shows_its_own_accent_at_once() {
    let mut studio = with_cover(player(), GREEN_COVER);
    studio.name = STUDIO.to_owned();
    let devices = vec![with_cover(player(), RED_COVER), studio];
    let mut harness = header_harness(devices, FIRST_WINDOW);
    assert_eq!(accent(&harness), colour(RED_COVER));
    harness.get_by_label(STUDIO).click();
    harness.step();
    while harness.state().dashboard.selected == 0 {
        assert_eq!(accent(&harness), colour(RED_COVER));
        harness.step();
    }
    assert_eq!(accent(&harness), colour(GREEN_COVER), "in the same frame");
}

#[test]
fn the_covers_colour_is_switched_off_in_the_settings() {
    let cover = || vec![with_cover(player(), RED_COVER)];
    let mut harness = header_harness(cover(), FIRST_WINDOW);
    open_colours_menu(&mut harness);
    let switch = english(Text::AccentFromCover);
    let blue = Tokens::dark().accent;
    for (expected, on) in [(blue, false), (colour(RED_COVER), true)] {
        harness.get_by_role_and_label(Role::Switch, switch).click();
        harness.run_steps(SETTLE_FRAMES);
        assert_eq!(accent(&harness), expected, "{on}");
        assert_eq!(stored_appearance(&harness).accent_from_cover, Some(on));
    }
    let own = header_harness_in(
        cover(),
        FIRST_WINDOW,
        Language::English,
        "accent = \"#40a0f0\"\n",
    );
    assert_eq!(accent(&own), Color32::from_rgb(0x40, 0xa0, 0xf0));
}

#[test]
fn the_classic_layout_ignores_the_cover_and_its_switch() {
    let mut harness = harness(vec![with_cover(player(), RED_COVER)], WIDE);
    harness
        .state_mut()
        .dashboard
        .view
        .appearance
        .accent_from_cover = Some(true);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(Tokens::get(&harness.ctx), Tokens::dark());
}

/// Everything on Home stood in the strip: an empty tab, and with every other tab hidden an empty
/// window.
#[test]
fn a_tab_the_player_header_empties_leaves_the_row() {
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    let customisation = |harness: &mut Harness<'_, Fixture>, change: fn(&mut Vec<CustomKey>)| {
        let dashboard = &mut harness.state_mut().dashboard;
        let customisation = dashboard
            .customisations
            .entry(TEST_MODEL.to_owned())
            .or_default();
        let mut hidden = Vec::new();
        change(&mut hidden);
        for key in &hidden {
            customisation.hide(key);
        }
        customisation.collect(&CustomKey::Item(ItemId::Volume(Zone::Main)));
        dashboard.view.tab = DashboardTab::Home;
        harness.run_steps(SETTLE_FRAMES);
    };
    let home = english(Text::TabHome).to_owned();
    customisation(&mut harness, |_| {});
    assert!(!tab_names(&harness).contains(&home));
    assert!(tab_is_chosen(&harness, Text::TabListen));
    assert_eq!(harness.state().dashboard.view.tab, DashboardTab::Home);

    customisation(&mut harness, |hidden| {
        let tabs = DashboardTab::ALL.into_iter().skip(1).map(CustomKey::Tab);
        hidden.extend(tabs);
        hidden.push(CustomKey::Item(ItemId::Source(Zone::Main)));
        for card in [
            SectionId::SignalLine,
            SectionId::ListenSound,
            SectionId::Queue,
        ] {
            hidden.push(CustomKey::Section(card));
        }
        hidden.push(CustomKey::Item(ItemId::QuickSelect(Zone::Main)));
        hidden.push(CustomKey::Item(ItemId::Sleep(Zone::Main)));
        hidden.push(CustomKey::Item(ItemId::Zone2Line));
    });
    assert_eq!(tab_names(&harness), Vec::<String>::new());
    let note = english(Text::HeaderHoldsEverything);
    assert!(harness.query_by_label(note).is_some());
    start_customising(&mut harness);
    assert!(harness.query_by_label(note).is_none());
    assert!(tab_names(&harness).contains(&english(Text::TabSound).to_owned()));
    harness.get_by_label(english(Text::CustomiseDone)).click();
    harness.run_steps(SETTLE_FRAMES);

    harness.state_mut().dashboard.view.tab = DashboardTab::Home;
    harness.state_mut().dashboard.view.appearance.layout = DashboardLayout::Classic;
    harness.run_steps(SETTLE_FRAMES);
    assert!(tab_is_chosen(&harness, Text::TabHome));
}

/// The menu worked on rows nobody saw: "Move up" on the source changed the classic order only.
#[test]
fn a_menu_move_below_the_player_header_is_offered_only_where_it_shows() {
    let mut harness = header_harness(vec![living_room()], FIRST_WINDOW);
    let source = english(Text::Source);
    let row = harness.get_all_by_label(source).next().expect("the row");
    row.click_secondary();
    harness.run_steps(SETTLE_FRAMES);
    let up = english(Text::MoveUp);
    assert!(is_disabled(&harness, Role::Button, up));
    harness.key_press(Key::Escape);
    harness.run_steps(SETTLE_FRAMES);
    pick_from_context_menu(&mut harness, source, Text::MoveDown);
    assert!(top_of(&harness, source) > top_of(&harness, english(Text::QuickSelect)));
    assert_eq!(
        stored_order(&harness, "section.main_zone")[..3],
        ["item.power.main", "item.volume.main", "item.mute.main"]
    );
    // With the strip's rows between two others one click still has to show.
    let customisations = &mut harness.state_mut().dashboard.customisations;
    let order = &mut customisations.get_mut(TEST_MODEL).expect("changed").order;
    let rows = [
        "source.main",
        "volume.main",
        "mute.main",
        "quick_select.main",
    ];
    let rows = rows.map(|row| format!("item.{row}")).to_vec();
    order.insert("section.main_zone".to_owned(), rows);
    harness.run_steps(SETTLE_FRAMES);
    assert!(top_of(&harness, source) < top_of(&harness, english(Text::QuickSelect)));
    pick_from_context_menu(&mut harness, english(Text::QuickSelect), Text::MoveUp);
    assert!(top_of(&harness, source) > top_of(&harness, english(Text::QuickSelect)));
}

#[test]
fn customising_says_where_the_player_headers_parts_are() {
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    let note = english(Text::HeaderPartsNote);
    assert!(harness.query_by_label(note).is_none());
    start_customising(&mut harness);
    assert!(harness.query_by_label(note).is_some());
    assert!(harness.query_by_label(&strip_name(Text::Volume)).is_some());
    for part in [Text::Volume, Text::Mute, Text::Song, Text::LibraryPart] {
        let check_box = show_label(english(part));
        assert!(harness.query_by_label(&check_box).is_none(), "{part:?}");
    }
    let source = show_label(english(Text::Source));
    assert!(harness.query_by_label(&source).is_some());
}

/// A part the strip shows would not appear on the tab it is added to.
#[test]
fn the_player_headers_parts_cannot_be_added() {
    for (strip, volumes) in [(false, 1), (true, 0)] {
        let model = vec![player()];
        let mut harness = if strip {
            header_harness(model, FIRST_WINDOW)
        } else {
            harness(model, FIRST_WINDOW)
        };
        open_tab(&mut harness, Text::TabDevice);
        start_customising(&mut harness);
        let listed = |harness: &Harness<'_, Fixture>, card: Text, part: &str| {
            let entry = format!(
                "{}: {} › {} › {part}",
                english(Text::AddParts),
                english(Text::TabListen),
                english(card)
            );
            harness.query_all_by_label(&entry).count()
        };
        let whole = |card: Text| format!("{} ({})", english(card), english(Text::WholeCard));
        let volume = listed(&harness, Text::MainZone, english(Text::Volume));
        assert_eq!(volume, volumes);
        let player = listed(&harness, Text::NowPlaying, &whole(Text::NowPlaying));
        assert_eq!(player, volumes);
        assert_eq!(listed(&harness, Text::MainZone, english(Text::Source)), 1);
        // The card is present once all of it that can appear does, row by row.
        let customisations = &mut harness.state_mut().dashboard.customisations;
        let customisation = customisations.entry(TEST_MODEL.to_owned()).or_default();
        for row in [
            ItemId::Source(Zone::Main),
            ItemId::QuickSelect(Zone::Main),
            ItemId::Sleep(Zone::Main),
            ItemId::Zone2Line,
        ] {
            customisation.add_to_tab(DashboardTab::Device, &CustomKey::Item(row));
        }
        harness.run_steps(SETTLE_FRAMES);
        let entry = format!(
            "{}: {} › {} › {}",
            english(Text::AddParts),
            english(Text::TabListen),
            english(Text::MainZone),
            whole(Text::MainZone)
        );
        assert_eq!(is_disabled(&harness, Role::Button, &entry), strip);
    }
}

/// Without frames the cards stand in three columns in the window the app opens with.
#[test]
fn the_player_header_layout_opens_with_three_columns() {
    let lefts = |harness: &Harness<'_, Fixture>| {
        [Text::MainZone, Text::Sound, Text::Queue].map(|card| {
            let titles = harness.query_all_by_role_and_label(Role::Label, english(card));
            titles.last().expect("the card's title").rect().left()
        })
    };
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    let [zone, sound, queue] = lefts(&harness);
    assert!(zone < sound && sound < queue, "{zone} {sound} {queue}");
    let looks = &mut harness.state_mut().dashboard.view.appearance;
    looks.auto_columns = false;
    looks.third_column = true;
    harness.run_steps(SETTLE_FRAMES);
    let [zone, sound, queue] = lefts(&harness);
    assert!(zone == sound && sound < queue, "{zone} {sound} {queue}");
    let narrower = Vec2::new(1080.0, 780.0);
    let [zone, sound, queue] = lefts(&header_harness(vec![player()], narrower));
    assert!(zone == sound && sound < queue, "{zone} {sound} {queue}");
}

/// Every form of the strip in both languages, with symbols and with words: its controls stand in
/// the strip clear of each other, and below them a tab and a card have room. Between 776 and 900
/// a station's note once wrapped word by word over the tabs and the first card.
#[test]
fn the_player_header_fits_every_window() {
    const FORMS: [(Vec2, f32); 5] = [
        (FIRST_WINDOW, 150.0),
        (SMALLEST_WINDOW, 178.0),
        (EQUALIZER_WINDOW, 178.0),
        (Vec2::new(427.0, 480.0), 178.0),
        (SMALLEST_WINDOW_ZOOMED, 60.0),
    ];
    // Around the width where the volume moves beside the words.
    const BETWEEN: [(Vec2, f32); 7] = [
        (Vec2::new(776.0, 480.0), 178.0),
        (Vec2::new(800.0, 480.0), 178.0),
        (Vec2::new(880.0, 480.0), 178.0),
        (Vec2::new(899.0, 480.0), 178.0),
        (Vec2::new(900.0, 480.0), 178.0),
        // The narrowest with the volume beside the words.
        (Vec2::new(916.0, 480.0), 150.0),
        (Vec2::new(960.0, 480.0), 150.0),
    ];
    let models = [long_station(), long_song(), blu_ray_with_every_value()];
    for language in Language::ALL {
        for labels in ["symbols_and_text", "text"] {
            let looks = format!("labels = \"{labels}\"\n");
            let mut harness =
                header_harness_in(vec![models[0].clone()], FIRST_WINDOW, language, &looks);
            // The German words are the longer ones.
            let between = match language {
                Language::German => BETWEEN.as_slice(),
                Language::English => &[],
            };
            for &(size, tallest) in FORMS.iter().chain(between) {
                harness.set_size(size);
                for model in &models {
                    harness.state_mut().devices = vec![model.clone()];
                    harness.run_steps(RESIZE_FRAMES);
                    check_strip_fits(&harness, size, language, tallest);
                }
            }
        }
    }
}

/// The first frame lays out for the new size, the second with the measured one.
const RESIZE_FRAMES: usize = 2;
const LONG_ELAPSED: Duration = Duration::from_secs(4_354);
const LONG_DURATION: Duration = Duration::from_secs(12_159);

/// With a notice above and a change on its way.
fn with_notice_and_change(mut model: DeviceModel) -> DeviceModel {
    let mute = Action::Mute {
        zone: Zone::Main,
        muted: true,
    };
    model.submit(&mute, Origin::Click, 0.0, CLOCK, false);
    model.note_undo(Notice::Unconfirmed);
    connect_headphones(&mut model, true, true);
    model
}

fn long_station() -> DeviceModel {
    let mut model = station();
    let media = model.state.media.as_mut().expect("media");
    media.song = Some("A very long title ".repeat(20));
    media.artist = Some("A very long name ".repeat(20));
    let playback = model.state.playback.as_mut().expect("playback");
    playback.progress = Some(Progress {
        position: LONG_ELAPSED,
        duration: None,
    });
    with_notice_and_change(model)
}

fn long_song() -> DeviceModel {
    let mut model = player();
    let playback = model.state.playback.as_mut().expect("playback");
    playback.progress = Some(Progress {
        position: LONG_ELAPSED,
        duration: Some(LONG_DURATION),
    });
    with_notice_and_change(model)
}

fn blu_ray_with_every_value() -> DeviceModel {
    let mut model = living_room();
    model.state.signal.sample_rate = Some("192 kHz".to_owned());
    model.state.signal.channel_layout = Some("3/4/.1".to_owned());
    model.state.signal.output_resolution = Some("4K24".to_owned());
    with_notice_and_change(model)
}

fn check_strip_fits(harness: &Harness<'_, Fixture>, size: Vec2, language: Language, tallest: f32) {
    let listen = harness.get_by_role_and_label(Role::Tab, tr(language, Text::TabListen));
    let tabs = listen.rect();
    let notice = tr(language, Text::ReceiverDidNotConfirm);
    let notice = harness.get_by_label(notice).rect();
    let context = format!("{size} {language:?}");
    // The strip and the gaps above and below it.
    let strip = tabs.top() - notice.bottom();
    assert!(strip <= tallest + 25.0, "{context}: {strip} high");
    let strip = Rect::from_min_max(
        Pos2::new(0.0, notice.bottom()),
        Pos2::new(size.x, tabs.top()),
    );
    let mut places: Vec<(String, Rect)> = Vec::new();
    for role in [Role::Button, Role::Slider, Role::Label, Role::Image] {
        for node in harness.query_all_by_role(role) {
            let place = node.rect();
            // Also what only reaches into the strip, or out of it.
            if !place.is_positive() || !strip.shrink(1.0).intersects(place) {
                continue;
            }
            let data = node.accesskit_node();
            let name = data.label().or(data.value()).unwrap_or_default();
            assert!(
                strip.contains_rect(place),
                "{context}: {name} at {place:?} leaves the strip {strip:?}"
            );
            let on_one_line = role != Role::Button || place.height() < 36.0;
            assert!(on_one_line, "{context}: {name} at {place:?}");
            let hit = places
                .iter()
                .find(|(_, other)| other.shrink(0.5).intersects(place.shrink(0.5)));
            assert!(
                hit.is_none(),
                "{context}: {name} at {place:?} meets {hit:?}"
            );
            places.push((name, place));
        }
    }
    let slider = main_zone(language, Text::Volume);
    let slider = harness.get_by_role_and_label(Role::Slider, &slider).rect();
    assert!(slider.width() >= 60.0, "{context}: {slider:?}");
    for part in [Text::Mute, Text::Power] {
        let name = main_zone(language, part);
        assert!(harness.query_by_label(&name).is_some(), "{context}: {name}");
    }
    // Tabs wider than the window widened everything below them past its edge.
    for slider in harness.query_all_by_role(Role::Slider) {
        assert!(slider.rect().right() <= size.x, "{context}: {slider:?}");
    }
    let card = harness
        .get_all_by_label(tr(language, Text::MainZone))
        .next();
    let card = card.expect("the first card").rect();
    assert!(card.bottom() + 25.0 < size.y, "{context}: {card:?}");
}

/// The painted rectangles, circles left out.
fn painted_rects(harness: &Harness<'_, Fixture>) -> Vec<eframe::egui::epaint::RectShape> {
    fn walk(shape: &eframe::egui::Shape, out: &mut Vec<eframe::egui::epaint::RectShape>) {
        match shape {
            eframe::egui::Shape::Rect(rect) => out.push(rect.clone()),
            eframe::egui::Shape::Vec(shapes) => shapes.iter().for_each(|inner| walk(inner, out)),
            _ => {}
        }
    }
    let mut rects = Vec::new();
    for clipped in &harness.output().shapes {
        walk(&clipped.shape, &mut rects);
    }
    rects
}

fn connect_headphones(model: &mut DeviceModel, wired: bool, bluetooth: bool) {
    model.state.audio.headphones_plugged = Some(wired);
    let connected = DeviceDetail::BluetoothHeadphones(bluetooth);
    let details = &mut model.state.device.details;
    details.insert(connected.kind(), connected);
}

/// The receiver ignores a disconnection meanwhile (X3800H, 2026-12-26).
#[test]
fn searched_headphones_are_not_shown_as_connected() {
    let mut state = playing_state();
    for detail in [
        DeviceDetail::BluetoothTransmitter(true),
        DeviceDetail::BluetoothHeadphones(true),
    ] {
        state.device.details.insert(detail.kind(), detail);
    }
    let mut harness = harness_for_on(Text::TabDevice, state);
    let label = english(Text::BluetoothHeadphones);
    let symbol = english(Text::BluetoothHeadphonesConnected);
    for is_searched in [false, true] {
        harness.state_mut().devices[0]
            .state
            .device
            .headphones_searched = is_searched;
        harness.run_steps(SETTLE_FRAMES);
        let choice = harness.get_by_role_and_label(Role::ComboBox, label);
        assert_eq!(choice.accesskit_node().is_disabled(), is_searched);
        let value = if is_searched {
            Text::HeadphonesSearched
        } else {
            Text::HeadphonesConnected
        };
        assert_eq!(choice.value().as_deref(), Some(english(value)));
        let hint = english(Text::ReasonHeadphonesSearched);
        assert_eq!(shows_on_hover(&mut harness, label, hint), is_searched);
        open_tab(&mut harness, Text::TabListen);
        assert_eq!(harness.query_by_label(symbol).is_some(), !is_searched);
        open_tab(&mut harness, Text::TabDevice);
    }
}

/// Beside the main zone's volume in every form of the window, in a low one also in its row below. The
/// slider keeps its place, or a held pointer would ask for another volume when headphones are
/// plugged in.
#[test]
fn connected_headphones_show_beside_the_volume() {
    let names = [
        Text::HeadphonesPluggedIn,
        Text::BluetoothHeadphonesConnected,
    ]
    .map(english);
    let in_header = |size| header_harness(vec![player()], size);
    let classic = harness(vec![player()], WIDE);
    let harnesses = [
        (in_header(FIRST_WINDOW), strip_name(Text::Volume)),
        (in_header(Vec2::new(620.0, 480.0)), strip_name(Text::Volume)),
        (in_header(Vec2::new(900.0, 400.0)), strip_name(Text::Volume)),
        (classic, english(Text::Volume).to_owned()),
    ];
    for (index, (mut harness, slider)) in harnesses.into_iter().enumerate() {
        let place = |harness: &Harness<'_, Fixture>| {
            let slider = harness.get_all_by_role_and_label(Role::Slider, &slider);
            slider.map(|slider| slider.rect()).next()
        };
        let before = place(&harness);
        assert!(before.is_some(), "{index}");
        for shown in [[true, false], [false, true], [true, true], [false, false]] {
            connect_headphones(&mut harness.state_mut().devices[0], shown[0], shown[1]);
            harness.run_steps(SETTLE_FRAMES);
            let seen = names.map(|name| {
                let mut symbols = harness.query_all_by_role_and_label(Role::Image, name);
                symbols.next().is_some()
            });
            assert_eq!(seen, shown, "{index}");
            assert_eq!(place(&harness), before, "{index} {shown:?}");
        }
        connect_headphones(&mut harness.state_mut().devices[0], true, true);
        harness.state_mut().devices[0].state.main.power = Some(false);
        harness.run_steps(SETTLE_FRAMES);
        for name in names {
            let mut symbols = harness.query_all_by_label(name);
            assert!(symbols.next().is_none(), "{index} {name}");
        }
    }
}

/// The rail was white on the white strip.
#[test]
fn the_rails_of_the_player_header_are_seen_in_both_themes() {
    for theme in ["light", "dark"] {
        let looks = format!("theme = \"{theme}\"\n");
        let models = vec![with_cover(player(), RED_COVER)];
        let mut harness = header_harness_in(models, FIRST_WINDOW, Language::English, &looks);
        let tokens = Tokens::get(&harness.ctx);
        assert_eq!(tokens.dark, theme == "dark");
        let slider = rect_of(&harness, &strip_name(Text::Volume));
        let times = rect_of(&harness, "0:13").union(rect_of(&harness, "-3:52"));
        let above_the_times = times.translate(Vec2::new(0.0, -times.height()));
        let fills = |harness: &Harness<'_, Fixture>, place: Rect| -> Vec<Color32> {
            let bars = painted_rects(harness).into_iter();
            let bars = bars.filter(|bar| place.expand(2.0).contains_rect(bar.rect));
            bars.map(|bar| bar.fill).collect()
        };
        for place in [slider, above_the_times] {
            let shown = [tokens.rail(), tokens.accent];
            assert_eq!(fills(&harness, place), shown, "{theme} {place:?}");
        }
        harness.state_mut().devices[0].state.main.muted = Some(true);
        harness.run_steps(SETTLE_FRAMES);
        let shown = [tokens.rail(), tokens.muted_fill()];
        assert_eq!(fills(&harness, slider), shown, "{theme}, muted");
        for colour in [tokens.rail(), tokens.muted_fill(), tokens.accent] {
            assert_ne!(colour, tokens.card, "{theme}");
        }
    }
}

#[test]
fn cards_have_a_frame_in_the_classic_layout_only() {
    let framed = |harness: &Harness<'_, Fixture>| {
        let tokens = Tokens::get(&harness.ctx);
        let titles = harness.query_all_by_role_and_label(Role::Label, english(Text::MainZone));
        let title = titles.last().expect("the card's title").rect();
        painted_rects(harness).iter().any(|shape| {
            let is_card = shape.fill == tokens.card && shape.stroke.color == tokens.card_border;
            is_card && shape.rect.contains_rect(title)
        })
    };
    assert!(framed(&harness(vec![player()], FIRST_WINDOW)));
    assert!(!framed(&header_harness(vec![player()], FIRST_WINDOW)));
    let own = "[appearance.colours.dark]\ncard_border = \"#506070\"\n";
    let model = vec![player()];
    let own_border = header_harness_in(model, FIRST_WINDOW, Language::English, own);
    assert!(framed(&own_border));
}

/// Taken out before the cards were spread, the player left the right column free: the sound card
/// moved over there, and a card dropped beside it was stored in another column than it stood in.
#[test]
fn cards_stay_in_their_column_when_the_player_header_takes_one_out() {
    let harness = header_harness(vec![living_room()], Vec2::new(960.0, 780.0));
    let left = |card: Text| {
        let titles = harness.query_all_by_role_and_label(Role::Label, english(card));
        titles.last().expect("the card's title").rect().left()
    };
    assert!((left(Text::MainZone) - left(Text::Sound)).abs() < SAME_LINE);
}

#[test]
fn the_player_header_shows_power_repeat_one_and_a_waiting_mute() {
    let mut harness = header_harness(vec![player()], FIRST_WINDOW);
    let tokens = Tokens::get(&harness.ctx);
    let power = rect_of(&harness, &strip_name(Text::Power));
    assert_eq!(text_colours_in(&harness, power), [tokens.success]);
    let is_marked = |harness: &Harness<'_, Fixture>, value: Text| {
        let button = rect_of(harness, &repeat_label(value));
        harness.output().shapes.iter().any(|clipped| {
            matches!(&clipped.shape, eframe::egui::Shape::Text(text)
                if text.galley.text() == "1"
                    && button.expand(4.0).contains_rect(text.visual_bounding_rect()))
        })
    };
    assert!(!is_marked(&harness, Text::RepeatOff));
    assert!(harness.query_by_label("…").is_none());

    let mute = Action::Mute {
        zone: Zone::Main,
        muted: true,
    };
    let model = &mut harness.state_mut().devices[0];
    model.submit(&mute, Origin::Click, 0.0, CLOCK, false);
    let playback = model.state.playback.as_mut().expect("playback");
    playback.mode = Some(PlayMode {
        repeat: Repeat::One,
        shuffle: false,
    });
    model.state.main.power = Some(false);
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(text_colours_in(&harness, power), [tokens.text_dim]);
    assert!(is_marked(&harness, Text::RepeatOne));
    let waiting = rect_of(&harness, "…");
    assert!(waiting.right() < power.left(), "{waiting:?}");
    assert!((waiting.center().y - power.center().y).abs() < power.height());
}

/// The low strip's slider shares its row. When the music ended or a digit went, its rail grew under
/// a pointer held still, and that asked for a louder volume.
#[test]
fn a_volume_slider_held_still_stays_where_it_is() {
    let set_volume = |model: &mut DeviceModel, decibels: f32| {
        model.state.main.volume = Some(Volume::from_decibels(decibels).expect("valid volume"));
    };
    for size in [SMALLEST_WINDOW_ZOOMED, SMALLEST_WINDOW, FIRST_WINDOW] {
        for scale in ["decibels", "absolute"] {
            let looks = format!("volume_scale = \"{scale}\"\n");
            let mut model = player();
            set_volume(&mut model, -10.0);
            let playback = model.state.playback.clone();
            let mut harness = header_harness_in(vec![model], size, Language::German, &looks);
            harness.run_steps(SETTLE_FRAMES);
            let slider = |harness: &Harness<'_, Fixture>| {
                let name = main_zone(Language::German, Text::Volume);
                harness.get_by_role_and_label(Role::Slider, &name).rect()
            };
            let place = slider(&harness);
            let held_at = Pos2::new(place.left() + place.width() * 0.3, place.center().y);
            harness.drag_at(held_at);
            harness.run_steps(SETTLE_FRAMES);
            harness.state_mut().actions.clear();
            let asked = |harness: &Harness<'_, Fixture>| -> Vec<Action> {
                let actions = harness.state().actions.iter();
                actions.map(|(_, action)| action.clone()).collect()
            };
            let before = {
                harness.run_steps(1);
                asked(&harness)
            };
            for change in 0..4 {
                let model = &mut harness.state_mut().devices[0];
                match change {
                    0 => model.state.playback = None,
                    1 => model.state.playback.clone_from(&playback),
                    2 => set_volume(model, -9.5),
                    _ => set_volume(model, 0.0),
                }
                harness.run_steps(SETTLE_FRAMES);
                assert_eq!(slider(&harness), place, "{size} {scale}, change {change}");
                let now = asked(&harness);
                let is_same = now
                    .iter()
                    .all(|action| before.is_empty() || before.contains(action));
                assert!(is_same, "{size} {scale}, change {change}: {now:?}");
            }
        }
    }
}

/// Zoomed in, the last tabs of a narrow window stood beyond its edge and nothing led there.
#[test]
fn every_tab_can_be_reached_in_a_narrow_window() {
    let state = |layout: &str, labels: &str| {
        format!("[appearance]\nlayout = \"{layout}\"\nlabels = \"{labels}\"\n")
    };
    for language in Language::ALL {
        for (layout, labels) in [
            ("classic", "symbols_and_text"),
            ("player_header", "symbols_and_text"),
            ("player_header", "text"),
        ] {
            for height in [400.0, 480.0] {
                let folder = tempfile::tempdir().expect("temporary folder");
                let path = folder.path().join("denon-desktop.state.toml");
                std::fs::write(path, state(layout, labels)).expect("write");
                let size = Vec2::new(427.0, height);
                let mut harness = harness_in(vec![player()], language, size, folder.path());
                harness.run_steps(SETTLE_FRAMES);
                let last = tr(language, Text::TabDevice);
                let tab = |harness: &Harness<'_, Fixture>| {
                    harness.get_by_role_and_label(Role::Tab, last).rect()
                };
                let context = format!("{language:?} {layout} {labels} {height}");
                let first = harness.get_by_role_and_label(Role::Tab, tr(language, Text::TabHome));
                harness.hover_at(first.rect().center());
                harness.event(eframe::egui::Event::MouseWheel {
                    unit: eframe::egui::MouseWheelUnit::Point,
                    delta: Vec2::new(-400.0, 0.0),
                    phase: eframe::egui::TouchPhase::Move,
                    modifiers: eframe::egui::Modifiers::NONE,
                    source: eframe::egui::MouseWheelSource::Unknown,
                });
                harness.run_steps(30);
                assert!(
                    tab(&harness).right() <= size.x,
                    "{context}: {}",
                    tab(&harness)
                );
                harness.hover_at(tab(&harness).center());
                harness.run_steps(2);
                harness.get_by_role_and_label(Role::Tab, last).click();
                harness.run_steps(SETTLE_FRAMES);
                let is_chosen = harness.get_by_role_and_label(Role::Tab, last);
                assert_eq!(
                    is_chosen.accesskit_node().toggled(),
                    Some(eframe::egui::accesskit::Toggled::True),
                    "{context}"
                );
            }
        }
    }
}

fn state_with_greyed(layout: &str, is_greyed: bool, customisation: &str) -> String {
    format!(
        "start_tab = \"home\"\n\n[appearance]\nlayout = \"{layout}\"\n\
         show_unavailable = {is_greyed}\n\n[customisations.Test]\n{customisation}"
    )
}

/// With the greyed-out settings shown, a part collected from a hidden tab was gone from Home.
#[test]
fn greyed_out_settings_keep_what_was_collected_from_a_hidden_tab() {
    let customisation = "collected = [\"section.main_zone\"]\nhidden = [\"tab.listen\"]\n";
    for layout in ["classic", "player_header"] {
        let [plain, greyed] = [false, true].map(|is_greyed| {
            harness_with_state(&state_with_greyed(layout, is_greyed, customisation))
        });
        assert_eq!(tab_names(&greyed), tab_names(&plain), "{layout}");
        for harness in [&plain, &greyed] {
            let source = harness.query_all_by_label(english(Text::Source)).count();
            assert!(source > 0, "{layout}");
        }
    }
}

/// The strip takes the volume, and bass alone is greyed out: that is no reason for a tab.
#[test]
fn greyed_out_settings_alone_keep_no_tab_below_the_strip() {
    let customisation = "collected = [\"item.volume.main\", \"item.bass\"]\n";
    let mut state = playing_state();
    state.audio.tone_control = Some(false);
    let device = device(LIVING_ROOM, 2, true, state);
    let [plain, greyed] = [false, true].map(|is_greyed| {
        let state = state_with_greyed("player_header", is_greyed, customisation);
        harness_with_state_for(vec![device.clone()], &state)
    });
    assert_eq!(tab_names(&greyed), tab_names(&plain));
    let home = english(Text::TabHome).to_owned();
    assert!(!tab_names(&greyed).contains(&home));
}

/// Narrowed or zoomed in, the window showed a row of tabs with none marked.
#[test]
fn the_chosen_and_the_focused_tab_come_into_sight() {
    for layout in ["classic", "player_header"] {
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = format!("[appearance]\nlayout = \"{layout}\"\n");
        std::fs::write(folder.path().join("denon-desktop.state.toml"), state).expect("write");
        let devices = vec![player()];
        let mut harness = harness_in(devices, Language::German, FIRST_WINDOW, folder.path());
        let tab = |harness: &Harness<'_, Fixture>, tab: Text| {
            let name = tr(Language::German, tab);
            harness.get_by_role_and_label(Role::Tab, name).rect()
        };
        let last = tr(Language::German, Text::TabDevice);
        harness.get_by_role_and_label(Role::Tab, last).click();
        harness.run_steps(SETTLE_FRAMES);
        let narrow = Vec2::new(427.0, 480.0);
        harness.set_size(narrow);
        harness.run_steps(SCROLL_FRAMES);
        let place = tab(&harness, Text::TabDevice);
        assert!(place.right() <= narrow.x, "{layout}, chosen: {place}");
        let first = tr(Language::German, Text::TabHome);
        harness.get_by_role_and_label(Role::Tab, first).focus();
        harness.run_steps(SCROLL_FRAMES);
        let place = tab(&harness, Text::TabHome);
        assert!(place.left() >= 0.0, "{layout}, focused: {place}");
    }
}

/// The row of tabs cut the ring at its left edge.
#[test]
fn the_focus_ring_of_the_first_tab_is_whole() {
    let mut harness = harness(vec![player()], FIRST_WINDOW);
    harness
        .get_by_role_and_label(Role::Tab, english(Text::TabListen))
        .focus();
    harness.run_steps(SETTLE_FRAMES);
    let tab = harness.get_by_role_and_label(Role::Tab, english(Text::TabListen));
    let tab = tab.rect();
    let accent = accent(&harness);
    let shapes = harness.output().shapes.iter();
    let rings: Vec<_> = shapes
        .filter_map(|clipped| match &clipped.shape {
            eframe::egui::Shape::Rect(ring) if ring.stroke.color == accent => {
                Some((ring.rect, clipped.clip_rect))
            }
            _ => None,
        })
        .filter(|(ring, _)| ring.expand(4.0).contains_rect(tab) && ring.width() < tab.width() + 9.0)
        .collect();
    assert!(!rings.is_empty(), "no ring around {tab}");
    for (ring, clip) in rings {
        assert!(clip.contains_rect(ring), "{ring} is cut by {clip}");
    }
}

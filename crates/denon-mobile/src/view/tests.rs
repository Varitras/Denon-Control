use std::collections::BTreeSet;

use denon_core::{
    Availability, ChannelCell, ChannelLevel, ChannelPresence, DiracSlotState, FrameRate,
    HdmiOutput, HdmiRead, Identity, KnownMultEqMode, MultEqMode, NO_RESOLUTION, PlayMode, Progress,
    QueueEntry, QuickSelectName, SetupValue, SoundModeMenuEntry, SourceInfo, SpeakerMap,
};

use super::*;
use crate::source::SourceKind;

const NOW_SESSION: u64 = 7;

fn capabilities(has_dirac: bool, has_audyssey: bool) -> Capabilities {
    Capabilities {
        model: "AVR-X3800H".to_owned(),
        mac: None,
        zones: 2,
        has_dirac,
        has_audyssey,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: Some(4),
    }
}

fn snapshot(connection: ConnectionState) -> Snapshot {
    Snapshot {
        connection,
        state: ReceiverState::default(),
        capabilities: None,
        speaker_map_expected: false,
        details_expected: false,
        hdmi_read: HdmiRead::default(),
        dirac_slot_awaited: false,
    }
}

/// Online with a known model, every value still to be told.
fn online() -> Snapshot {
    Snapshot {
        capabilities: Some(capabilities(true, true)),
        ..snapshot(ConnectionState::Online)
    }
}

fn online_with(change: impl FnOnce(&mut ReceiverState)) -> Snapshot {
    let mut snapshot = online();
    change(&mut snapshot.state);
    snapshot
}

fn extras() -> Extras {
    Extras {
        session: NOW_SESSION,
        now: Instant::now(),
        position: None,
        history: Vec::new(),
        curves: CurvesReading::default(),
    }
}

fn shown(snapshot: &Snapshot) -> ReceiverView {
    view(snapshot, extras())
}

fn volume(decibels: f32) -> Option<Volume> {
    Some(Volume::from_decibels(decibels).unwrap())
}

fn source(token: &str) -> Option<Source> {
    Some(Source::from_token(token))
}

fn text(value: &str) -> Reading {
    Reading::value(value)
}

#[test]
fn before_anything_is_read_every_value_is_unknown() {
    let view = shown(&snapshot(ConnectionState::Synchronising));
    assert_eq!(view.session, NOW_SESSION);
    assert_eq!(view.connection, Connection::Reading);
    assert_eq!((view.model, view.zone2), (None, None));
    assert_eq!(view.main.power, None);
    assert_eq!(view.main.volume, None);
    assert_eq!(view.main.muted, None);
    assert_eq!(view.main.source, None);
    assert_eq!(view.main.sleep, SleepView::Unknown);
    assert_eq!(view.main.quick_select, None);
    assert!(!view.main.takes_commands);
    assert!(view.sources.is_empty() && view.quick_selects.is_empty());
    assert_eq!(view.sound.mode, None);
    assert_eq!(view.sound.category, None);
    assert!(view.sound.menu.is_empty());
    assert_eq!(view.sound.room, RoomCorrection::Unknown);
    assert_eq!(view.sound.tone_control, None);
    assert_eq!(view.playing, None);
    assert_eq!(view.headphones, Headphones::None);
    assert!(view.televisions.is_empty() && !view.has_dirac);
    let unknown = VideoValue {
        input: Reading::Unknown,
        output: Reading::Unknown,
        is_converted: false,
    };
    let signal = SignalView {
        format: Reading::Unknown,
        sample_rate: Reading::Unknown,
        layout: Reading::Unknown,
        channels_in: Reading::Unknown,
        channels_out: Reading::Unknown,
        arriving: Vec::new(),
        speakers: Vec::new(),
        resolution: unknown.clone(),
        hdr: unknown.clone(),
        colour_space: unknown.clone(),
        colour_depth: unknown.clone(),
        colorimetry: unknown,
        kind: SignalKind::Unknown,
    };
    assert_eq!(view.signal, signal);
}

#[test]
fn the_menu_is_told_only_while_the_remote_control_works() {
    let with = |connection, power, open| {
        let mut snapshot = snapshot(connection);
        snapshot.state.main.power = power;
        snapshot.state.on_screen_menu = open;
        shown(&snapshot).menu_open
    };
    let (online, on) = (ConnectionState::Online, Some(true));
    assert_eq!(with(online, on, Some(true)), Some(true));
    assert_eq!(with(online, on, Some(false)), Some(false));
    assert_eq!(with(online, on, None), None);
    assert_eq!(with(online, Some(false), Some(true)), None);
    assert_eq!(with(online, None, Some(true)), None);
    assert_eq!(with(ConnectionState::Synchronising, on, Some(true)), None);
}

#[test]
fn a_retry_tells_how_long_it_is_away() {
    let now = Instant::now();
    let retry_at = now + Duration::from_millis(1500);
    let waiting = snapshot(ConnectionState::Waiting { retry_at });
    let extras = Extras { now, ..extras() };
    let milliseconds = 1500;
    assert_eq!(
        view(&waiting, extras).connection,
        Connection::Waiting { milliseconds }
    );
    for (state, wanted) in [
        (ConnectionState::Disconnected, Connection::Disconnected),
        (ConnectionState::Connecting, Connection::Connecting),
        (ConnectionState::Online, Connection::Online),
    ] {
        assert_eq!(shown(&snapshot(state)).connection, wanted);
    }
}

#[test]
fn the_model_comes_from_the_receiver() {
    let view = shown(&online_with(|state| {
        state.identity = Some(Identity {
            model: "AVR-X3800H".to_owned(),
            mac: None,
            serial: None,
            firmware: Default::default(),
        });
    }));
    assert_eq!(view.model.as_deref(), Some("AVR-X3800H"));
}

#[test]
fn the_volume_scale_follows_the_receivers_display() {
    let scale = |told| shown(&online_with(|state| state.main.volume_display = told)).volume_scale;
    assert_eq!(scale(None), None, "the number would jump once it is told");
    let absolute = Some(VolumeDisplay::Absolute);
    assert_eq!(scale(absolute), Some(VolumeScale::Absolute));
    let relative = Some(VolumeDisplay::Relative);
    assert_eq!(scale(relative), Some(VolumeScale::Decibels));
}

/// Without its rate nobody can tell whether `PCM ZERO` is silence.
#[test]
fn a_format_waits_for_its_sample_rate_while_the_receiver_is_read() {
    let format = |connection, told: &str, rate: Option<&str>| {
        let mut snapshot = online_with(|state| {
            state.signal.input_format = Some(told.to_owned());
            state.signal.sample_rate = rate.map(str::to_owned);
        });
        snapshot.connection = connection;
        shown(&snapshot).signal.format
    };
    let reading = ConnectionState::Synchronising;
    assert_eq!(format(reading, "PCM ZERO", None), Reading::Unknown);
    assert_eq!(format(reading, "PCM", None), Reading::Unknown);
    let silent = format(reading, "PCM ZERO", Some(NO_SAMPLE_RATE));
    assert_eq!(silent, Reading::NoSignal);
    assert_eq!(format(reading, "PCM", Some("48K")), text("PCM"));
    let untold = format(ConnectionState::Online, "PCM", None);
    assert_eq!(untold, text("PCM"), "asked, and the model does not tell it");
}

#[test]
fn a_zone_shows_what_was_told() {
    let view = shown(&online_with(|state| {
        state.main.power = Some(false);
        state.main.volume = volume(-24.5);
        state.main.muted = Some(true);
        state.main.sleep = Some(SleepTimer::Minutes(30));
        state.main.quick_select = Some(2);
        state.maximum_volume = volume(5.0);
        state.zone2.sleep = Some(SleepTimer::Off);
        state.zone2.quick_select = Some(0);
    }));
    let main = &view.main;
    assert_eq!((main.power, main.volume), (Some(false), Some(-24.5)));
    assert_eq!((main.maximum, main.step), (5.0, 0.5));
    assert_eq!((main.muted, main.quick_select), (Some(true), Some(2)));
    assert_eq!(main.sleep, SleepView::Minutes { minutes: 30 });
    assert_eq!(main.fixed_volume, Some(false));
    let zone2 = view.zone2.unwrap();
    assert_eq!(zone2.sleep, SleepView::Off);
    assert_eq!(zone2.quick_select, None, "slot 0 is none in use");
    assert_eq!((zone2.maximum, zone2.step), (MAXIMUM_SET_DECIBELS, 1.0));
}

#[test]
fn a_limit_above_what_can_be_set_does_not_count() {
    let view = shown(&online_with(|state| state.maximum_volume = volume(19.5)));
    assert_eq!(view.main.maximum, MAXIMUM_SET_DECIBELS);
}

#[test]
fn a_read_zone_takes_commands_before_the_rest_is_read() {
    let mut early = snapshot(ConnectionState::Synchronising);
    early.capabilities = Some(capabilities(true, false));
    early.state.main.power = Some(true);
    early.state.main.volume = volume(-30.0);
    let view = shown(&early);
    assert!(view.main.takes_commands);
    assert!(!view.zone2.unwrap().takes_commands);
    assert_eq!(view.sound.bass.block, Some(BlockReason::Offline));
}

#[test]
fn a_receiver_with_one_zone_has_no_second_one() {
    let mut single = online_with(|state| {
        state.sources.insert("CD".to_owned(), SourceInfo::default());
    });
    single.capabilities.as_mut().unwrap().zones = 1;
    let view = shown(&single);
    assert_eq!(view.zone2, None);
    assert!(view.sources.iter().all(|source| !source.follows_main_zone));
}

#[test]
fn zone_2_at_a_fixed_level_is_told_apart_from_an_unread_one() {
    let fixed = |level: Option<&str>| {
        let snapshot = online_with(|state| {
            let level = level.map(|level| SetupValue::Single(level.to_owned()));
            let kind = SetupValueKind::Zone2VolumeLevel;
            state.setup_values.extend(level.map(|level| (kind, level)));
        });
        shown(&snapshot).zone2.unwrap().fixed_volume
    };
    assert_eq!(fixed(None), None);
    assert_eq!(fixed(Some("VAR")), Some(false));
    assert_eq!(fixed(Some("040")), Some(true));
}

fn info(name: Option<&str>, used: Option<bool>) -> SourceInfo {
    SourceInfo {
        name: name.map(str::to_owned),
        used,
        ..SourceInfo::default()
    }
}

#[test]
fn sources_come_in_the_receivers_order_with_what_may_choose_them() {
    let view = shown(&online_with(|state| {
        for (token, told) in [
            ("GAME", info(Some("Console"), Some(true))),
            ("NET", info(None, Some(true))),
            ("TV", info(Some("TV Audio"), Some(true))),
            ("BD", info(Some("Disc"), Some(false))),
            ("CD", info(Some(""), None)),
        ] {
            state.sources.insert(token.to_owned(), told);
        }
    }));
    let told: Vec<_> = view
        .sources
        .iter()
        .map(|it| {
            let zones = (it.main_zone_takes, it.zone2_takes);
            (it.token.as_str(), it.name.as_str(), it.used, zones)
        })
        .collect();
    assert_eq!(
        told,
        [
            ("BD", "Disc", false, (true, true)),
            ("TV", "TV Audio", true, (true, false)),
            ("CD", "CD", false, (true, true)),
            ("NET", "NET", true, (true, true)),
            ("GAME", "Console", true, (false, false)),
            ("SOURCE", "SOURCE", true, (false, true)),
        ]
    );
    let last = view.sources.last().unwrap();
    assert!(last.follows_main_zone);
    assert_eq!(view.sources[3].kind, SourceKind::Streaming);
}

#[test]
fn zone_2_following_the_main_zone_shows_what_that_plays() {
    let view = shown(&online_with(|state| {
        state.main.source = source("PHONO");
        state.zone2.source = source("SOURCE");
        let record_player = info(Some("Records"), Some(true));
        state.sources.insert("PHONO".to_owned(), record_player);
    }));
    let main = view.main.source.unwrap();
    assert_eq!(
        (main.name.as_str(), main.follows_main_zone),
        ("Records", false)
    );
    let zone2 = view.zone2.unwrap().source.unwrap();
    assert_eq!(
        (zone2.token.as_str(), zone2.name.as_str()),
        ("SOURCE", "Records")
    );
    assert_eq!(
        (zone2.kind, zone2.follows_main_zone),
        (SourceKind::Turntable, true)
    );
}

#[test]
fn quick_selects_have_a_name_only_when_the_user_gave_one() {
    let view = shown(&online_with(|state| {
        let name = |name: &str| QuickSelectName {
            name: name.to_owned(),
            source: None,
        };
        let names = &mut state.device.names.quick_selects;
        names.insert(1, name("Quick Select 1"));
        names.insert(2, name("Film night"));
    }));
    let names: Vec<_> = view
        .quick_selects
        .iter()
        .map(|it| (it.slot, it.name.as_deref()))
        .collect();
    assert_eq!(
        names,
        [(1, None), (2, Some("Film night")), (3, None), (4, None)]
    );
}

fn menu(entries: &[(&str, &str, bool)], category: &str) -> SoundModeMenu {
    let entries = entries
        .iter()
        .zip(1..)
        .map(|((category, name, active), number)| SoundModeMenuEntry {
            category: SoundModeCategory::from_token(category),
            number,
            active: *active,
            name: (*name).to_owned(),
        });
    SoundModeMenu {
        entries: entries.collect(),
        category: Some(SoundModeCategory::from_token(category)),
    }
}

#[test]
fn the_sound_mode_menu_is_the_receivers_own() {
    let view = shown(&online_with(|state| {
        state.audio.sound_mode = Some(SoundMode::from_token("DOLBY AUDIO-DSUR"));
        let entries = [("MOV", "Stereo", false), ("MUS", "Dolby Surround", true)];
        state.audio.sound_mode_menu = Some(menu(&entries, "MUS"));
    }));
    assert_eq!(view.sound.mode.as_deref(), Some("Dolby Surround"));
    assert_eq!(view.sound.category, Some(SoundCategory::Music));
    let active = SoundModeChoice {
        category: Some(SoundCategory::Music),
        name: "Dolby Surround".to_owned(),
        active: true,
    };
    assert_eq!(view.sound.menu.len(), 2);
    assert_eq!(view.sound.menu[1], active);
}

#[test]
fn a_menu_older_than_the_mode_does_not_name_it() {
    let view = shown(&online_with(|state| {
        state.audio.sound_mode = Some(SoundMode::from_token("STEREO"));
        state.audio.sound_mode_menu = Some(menu(&[("MOV", "Dolby Surround", true)], "MOV"));
    }));
    assert_eq!(view.sound.mode.as_deref(), Some("STEREO"));
}

#[test]
fn a_model_without_a_menu_offers_the_modes_it_takes_by_name() {
    let view = shown(&online_with(|state| {
        state.audio.sound_mode = Some(SoundMode::from_token("STEREO"));
    }));
    let active: Vec<_> = view.sound.menu.iter().filter(|it| it.active).collect();
    assert_eq!(active.len(), 1);
    assert_eq!(
        (active[0].name.as_str(), active[0].category),
        ("STEREO", None)
    );
    assert!(view.sound.menu.iter().all(|it| it.name != "DOLBY ATMOS"));
}

#[test]
fn dirac_unknown_off_and_on_are_three_states() {
    let active = |told, awaited| {
        let mut snapshot = online_with(|state| state.audio.dirac_active_slot = told);
        snapshot.dirac_slot_awaited = awaited;
        match shown(&snapshot).sound.room {
            RoomCorrection::Dirac { active, .. } => active,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(active(None, false), DiracActive::Unknown);
    assert_eq!(active(Some(None), false), DiracActive::Off);
    assert_eq!(active(Some(Some(2)), false), DiracActive::Slot { slot: 2 });
    assert_eq!(active(Some(Some(2)), true), DiracActive::Unknown);
}

#[test]
fn dirac_slots_carry_name_and_filter() {
    let view = shown(&online_with(|state| {
        let slot = |name: &str, loaded| DiracSlotState {
            name: Some(name.to_owned()),
            filter_loaded: loaded,
            filter_type: None,
        };
        state
            .audio
            .dirac_slots
            .insert(1, slot("Evening", Some(true)));
        state.audio.dirac_slots.insert(3, slot("", Some(false)));
    }));
    assert!(view.has_dirac);
    let RoomCorrection::Dirac { slots, .. } = view.sound.room else {
        panic!("{:?}", view.sound.room);
    };
    let choice = |slot, name: Option<&str>, has_filter| DiracChoice {
        slot,
        name: name.map(str::to_owned),
        has_filter,
    };
    let wanted = [
        choice(1, Some("Evening"), Some(true)),
        choice(3, None, Some(false)),
    ];
    assert_eq!(slots, wanted);
}

#[test]
fn a_model_without_dirac_shows_audyssey_or_nothing() {
    let mut audyssey = online_with(|state| {
        state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Flat));
        state.audio.audyssey_calibrated = Some(true);
    });
    audyssey.capabilities = Some(capabilities(false, true));
    let view = shown(&audyssey);
    assert!(!view.has_dirac);
    let mode = Some("FLAT".to_owned());
    let calibrated = Some(true);
    assert_eq!(
        view.sound.room,
        RoomCorrection::Audyssey { mode, calibrated }
    );
    audyssey.capabilities = Some(capabilities(false, false));
    assert_eq!(shown(&audyssey).sound.room, RoomCorrection::None);
}

#[test]
fn tone_levels_say_why_they_are_greyed() {
    let bass = |bass, tone_control| {
        let snapshot = online_with(|state| {
            state.audio.bass = bass;
            state.audio.tone_control = tone_control;
        });
        shown(&snapshot).sound.bass
    };
    let told = bass(Some(-3), Some(true));
    assert_eq!((told.value, told.block), (Some(-3.0), None));
    assert_eq!((told.minimum, told.maximum, told.step), (-6.0, 6.0, 1.0));
    assert!(!told.steps_only);
    assert_eq!(bass(Some(2), None).block, None, "unknown keeps it");
    let off = bass(Some(2), Some(false));
    assert_eq!(off.block, Some(BlockReason::ToneControlOff));
    assert_eq!(bass(None, Some(false)).block, Some(BlockReason::NotOffered));
}

#[test]
fn everything_is_read_once_online_with_nothing_still_expected() {
    let read = |change: fn(&mut Snapshot)| {
        let mut snapshot = online();
        change(&mut snapshot);
        shown(&snapshot).everything_read
    };
    assert!(read(|_| {}));
    assert!(!read(|it| it.details_expected = true));
    assert!(!read(|it| it.speaker_map_expected = true));
    assert!(!read(|it| it.connection = ConnectionState::Synchronising));
}

/// Said too early, "not offered" stood beside controls that worked a moment later.
#[test]
fn a_value_still_to_come_is_not_called_missing() {
    let blocks = |details_expected| {
        let mut snapshot = online_with(|state| {
            let level = ChannelLevel::from_decibels(1.0).unwrap();
            state.audio.subwoofer_levels.insert(2, level);
            state.audio.treble = Some(1);
        });
        snapshot.details_expected = details_expected;
        let sound = shown(&snapshot).sound;
        [
            sound.bass.block,
            sound.subwoofers[0].block,
            sound.dialogue_enhancer.block,
            sound.dynamic_volume.block,
            sound.treble.block,
        ]
    };
    let to_come = Some(BlockReason::NotReadYet);
    assert_eq!(blocks(true), [to_come, to_come, to_come, to_come, None]);
    let missing = Some(BlockReason::NotOffered);
    assert_eq!(blocks(false), [missing, missing, missing, missing, None]);
}

#[test]
fn the_center_takes_steps_until_dirac_is_on() {
    let center = |level: Option<f32>, dirac| {
        let snapshot = online_with(|state| {
            let level = level.map(|level| ChannelLevel::from_decibels(level).unwrap());
            let channel = Channel::Known(KnownChannel::Center);
            let levels = &mut state.audio.channel_volumes;
            levels.extend(level.map(|level| (channel, level)));
            state.audio.dirac_active_slot = dirac;
        });
        shown(&snapshot).sound.center
    };
    let untold = center(None, Some(None));
    assert_eq!((untold.value, untold.block), (None, None));
    assert!(untold.steps_only);
    assert_eq!(
        (untold.minimum, untold.maximum, untold.step),
        (-12.0, 12.0, 0.5)
    );
    assert_eq!(center(Some(1.5), None).value, Some(1.5));
    let blocked = center(Some(1.5), Some(Some(1)));
    assert_eq!(blocked.block, Some(BlockReason::DiracOn));
}

fn cells(labels: &[(&'static str, ChannelPresence)]) -> Vec<ChannelCell> {
    let cell = |(label, presence): &(&'static str, ChannelPresence)| ChannelCell {
        label,
        index: 0,
        row: 0,
        column: 0,
        presence: *presence,
    };
    labels.iter().map(cell).collect()
}

#[test]
fn a_setup_without_a_center_speaker_offers_no_center_level() {
    let view = shown(&online_with(|state| {
        state.speaker_map = Some(SpeakerMap {
            input_signal: Vec::new(),
            active_speakers: cells(&[("FL", ChannelPresence::Active)]),
            skipped_entries: 0,
        });
    }));
    assert_eq!(view.sound.center.block, Some(BlockReason::NotOffered));
}

#[test]
fn subwoofers_keep_their_place_when_one_is_not_told() {
    let view = shown(&online_with(|state| {
        let level = ChannelLevel::from_decibels(1.0).unwrap();
        state.audio.subwoofer_levels.insert(2, level);
    }));
    let told: Vec<_> = view
        .sound
        .subwoofers
        .iter()
        .map(|it| (it.value, it.block))
        .collect();
    assert_eq!(
        told,
        [(None, Some(BlockReason::NotOffered)), (Some(1.0), None)]
    );
}

#[test]
fn the_dialogue_enhancer_depends_on_the_signal() {
    let kind = SoundDetailKind::DialogueEnhancer;
    let enhancer = |offer: Option<Availability>| {
        let snapshot = online_with(|state| {
            let detail = SoundDetail::DialogueEnhancer(Intensity::Medium);
            state.audio.sound_details.insert(kind, detail);
            let offers = &mut state.audio.sound_detail_availability;
            offers.extend(offer.map(|offer| (kind, offer)));
        });
        shown(&snapshot).sound.dialogue_enhancer
    };
    let offered = ChoiceView {
        value: Some(2),
        choices: 4,
        block: None,
    };
    assert_eq!(enhancer(None), offered);
    assert_eq!(enhancer(Some(Availability::Available)), offered);
    let blocked = enhancer(Some(Availability::NotAvailable));
    assert_eq!(blocked.block, Some(BlockReason::NotForThisSignal));
    let untold = shown(&online()).sound.dialogue_enhancer;
    assert_eq!(
        (untold.value, untold.block),
        (None, Some(BlockReason::NotOffered))
    );
}

#[test]
fn dynamic_volume_is_only_shown() {
    let volume = |calibrated, level| {
        let snapshot = online_with(|state| {
            state.audio.dynamic_volume = level;
            state.audio.audyssey_calibrated = calibrated;
        });
        shown(&snapshot).sound.dynamic_volume
    };
    let heavy = Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Heavy));
    let told = volume(Some(true), heavy.clone());
    assert_eq!((told.value, told.choices), (Some(3), 4));
    assert_eq!(told.block, Some(BlockReason::OnlyShown));
    let uncalibrated = volume(Some(false), heavy);
    assert_eq!(uncalibrated.block, Some(BlockReason::NotCalibrated));
    assert_eq!(volume(None, None).block, Some(BlockReason::NotOffered));
}

#[test]
fn sound_values_keep_no_signal_apart_from_unknown() {
    let view = shown(&online_with(|state| {
        state.signal.input_format = Some("PCM".to_owned());
        state.signal.sample_rate = Some(NO_SAMPLE_RATE.to_owned());
        state.signal.channel_layout = Some("2/0/.0".to_owned());
    }));
    assert_eq!(view.signal.format, text("PCM"));
    assert_eq!(view.signal.sample_rate, Reading::NoSignal);
    assert_eq!(view.signal.layout, text("2/0/.0"));
    assert_eq!(view.signal.channels_in, text("2.0"));
    assert_eq!(view.signal.channels_out, Reading::Unknown);
}

/// The receiver writes a missing value in several ways, and not always the one usual for its line.
#[test]
fn no_placeholder_of_the_receiver_is_shown_as_a_value() {
    for placeholder in ["---", "--", "-", "NON", ""] {
        let told = || Some(placeholder.to_owned());
        let signal = shown(&online_with(|state| {
            state.signal.input_format = told();
            state.signal.sample_rate = told();
            state.signal.channel_layout = told();
            state.signal.input_resolution = told();
            state.signal.output_resolution = told();
            state.hdmi.signal.hdr.input = told();
            state.hdmi.signal.hdr.output = told();
        }))
        .signal;
        let picture = |value: VideoValue| [value.input, value.output];
        let sound = [
            signal.format,
            signal.sample_rate,
            signal.layout,
            signal.channels_in,
        ];
        let shown = sound
            .into_iter()
            .chain(picture(signal.resolution))
            .chain(picture(signal.hdr));
        for (place, value) in shown.enumerate() {
            assert_eq!(value, Reading::NoSignal, "{placeholder:?} at {place}");
        }
        assert_eq!(signal.kind, SignalKind::Nothing, "{placeholder:?}");
    }
}

#[test]
fn a_source_is_called_sound_only_when_it_delivers_sound() {
    let kind = |format: Option<&str>, sample_rate: &str, resolution: Option<&str>| {
        let signal = shown(&online_with(|state| {
            state.signal.input_format = format.map(str::to_owned);
            state.signal.sample_rate = Some(sample_rate.to_owned());
            state.signal.input_resolution = resolution.map(str::to_owned);
        }))
        .signal;
        (signal.kind, signal.format)
    };
    let no_picture = Some(NO_RESOLUTION);
    let nothing = (SignalKind::Nothing, Reading::NoSignal);
    let player_off = kind(Some("PCM ZERO"), NO_SAMPLE_RATE, no_picture);
    assert_eq!(player_off, nothing);
    assert_eq!(kind(Some("---"), NO_SAMPLE_RATE, no_picture), nothing);
    let digital = kind(Some("PCM"), "48 kHz", no_picture);
    assert_eq!(digital, (SignalKind::SoundOnly, text("PCM")));
    let analogue = kind(Some("Analog"), NO_SAMPLE_RATE, no_picture);
    assert_eq!(analogue, (SignalKind::SoundOnly, text("Analog")));
    let silent_picture = kind(Some("PCM ZERO"), NO_SAMPLE_RATE, Some("4K60"));
    assert_eq!(silent_picture, (SignalKind::Picture, Reading::NoSignal));
    let unread = kind(None, NO_SAMPLE_RATE, no_picture);
    assert_eq!(unread, (SignalKind::Unknown, Reading::Unknown));
}

/// The X3800H leaves its grid of arriving channels empty while the network player sounds, and
/// tells `2/0/.0` as the layout.
#[test]
fn network_music_shows_its_channels_although_the_grid_is_empty() {
    let channels = |format: &str, sample_rate: &str, layout: &str| {
        let signal = shown(&online_with(|state| {
            state.signal.input_format = Some(format.to_owned());
            state.signal.sample_rate = Some(sample_rate.to_owned());
            state.signal.channel_layout = Some(layout.to_owned());
            state.speaker_map = Some(SpeakerMap {
                input_signal: cells(&[
                    ("FL", ChannelPresence::Inactive),
                    ("C", ChannelPresence::Inactive),
                    ("FR", ChannelPresence::Inactive),
                ]),
                active_speakers: cells(&[("FL", ChannelPresence::Active)]),
                skipped_entries: 0,
            });
        }))
        .signal;
        let arriving = signal.arriving.iter().filter(|cell| cell.is_active);
        let arriving: Vec<_> = arriving.map(|cell| cell.label.clone()).collect();
        (signal.channels_in, signal.layout, arriving.join(" "))
    };
    let music = (text("2.0"), text("2/0/.0"), "FL FR".to_owned());
    assert_eq!(channels("PCM", "44.1 kHz", "2/0/.0"), music);
    let nothing = (Reading::NoSignal, Reading::NoSignal, String::new());
    assert_eq!(channels("PCM ZERO", NO_SAMPLE_RATE, " / /.0"), nothing);
    let film = (text("5.1"), text("3/2/.1"), String::new());
    assert_eq!(channels("PCM", "48 kHz", "3/2/.1"), film);
    let left_over = (Reading::NoSignal, text("2/0/.0"), String::new());
    assert_eq!(channels("PCM ZERO", NO_SAMPLE_RATE, "2/0/.0"), left_over);
}

#[test]
fn channels_and_speakers_come_from_the_grids() {
    let view = shown(&online_with(|state| {
        state.speaker_map = Some(SpeakerMap {
            input_signal: cells(&[
                ("FL", ChannelPresence::Active),
                ("FR", ChannelPresence::Active),
            ]),
            active_speakers: cells(&[
                ("FL", ChannelPresence::Active),
                ("FR", ChannelPresence::Active),
                ("SW", ChannelPresence::Active),
                ("C", ChannelPresence::Inactive),
            ]),
            skipped_entries: 0,
        });
    }));
    assert_eq!(view.signal.channels_in, text("2.0"));
    assert_eq!(view.signal.channels_out, text("2.1"));
    assert_eq!(view.signal.arriving.len(), 2);
    assert_eq!(view.signal.speakers.len(), 4);
}

#[test]
fn a_picture_is_converted_only_when_both_sides_are_known_and_differ() {
    let resolution = |input: Option<&str>, output: Option<&str>| {
        let snapshot = online_with(|state| {
            state.signal.input_resolution = input.map(str::to_owned);
            state.signal.output_resolution = output.map(str::to_owned);
            state.signal.input_format = Some("PCM".to_owned());
        });
        let signal = shown(&snapshot).signal;
        (signal.resolution.is_converted, signal.kind)
    };
    assert_eq!(
        resolution(Some("1080p24"), Some("4K24")),
        (true, SignalKind::Picture)
    );
    assert_eq!(
        resolution(Some("4K24"), Some("4K24")),
        (false, SignalKind::Picture)
    );
    let menu_only = resolution(Some(NO_RESOLUTION), Some("1080p50"));
    assert_eq!(menu_only, (false, SignalKind::SoundOnly));
    assert_eq!(
        resolution(None, Some("1080p50")),
        (false, SignalKind::Unknown)
    );
}

#[test]
fn picture_details_are_named_and_unknown_codes_stay_raw() {
    let view = shown(&online_with(|state| {
        state.signal.input_resolution = Some("4K24".to_owned());
        state.signal.output_resolution = Some(NO_RESOLUTION.to_owned());
        let signal = &mut state.hdmi.signal;
        signal.hdr.input = Some("Dolby Vision".to_owned());
        signal.colour_space.input = Some(ColourSpace::YCbCr420);
        signal.depth.input = Some(PixelDepth::Other(7));
        signal.colorimetry.input = Some(Colorimetry::Bt2020);
    }));
    let signal = view.signal;
    assert_eq!(signal.hdr.input, text("Dolby Vision"));
    assert_eq!(signal.hdr.output, Reading::NoSignal);
    assert_eq!(signal.colour_space.input, text("YCbCr 4:2:0"));
    assert_eq!(signal.colour_depth.input, text("Code 7"));
    assert_eq!(signal.colorimetry.input, text("BT.2020"));
}

#[test]
fn a_picture_without_hdr_is_not_called_no_signal() {
    let view = shown(&online_with(|state| {
        state.signal.input_resolution = Some("1080p50".to_owned());
        state.hdmi.signal.depth.input = Some(PixelDepth::Bits8);
    }));
    assert_eq!(view.signal.hdr.input, Reading::Unknown);
    assert_eq!(view.signal.colour_depth.input, text("8 bit"));
}

fn streaming(change: impl FnOnce(&mut NowPlaying, &mut HeosPlayback)) -> Snapshot {
    online_with(|state| {
        state.main.source = source("NET");
        let mut media = NowPlaying {
            song: Some("Slow River".to_owned()),
            source_id: Some(3),
            queue_id: Some(2),
            kind: Some(MediaKind::Track),
            ..NowPlaying::default()
        };
        let mut playback = HeosPlayback {
            state: PlayState::Play,
            ..HeosPlayback::default()
        };
        change(&mut media, &mut playback);
        state.media = Some(media);
        state.playback = Some(playback);
    })
}

#[test]
fn a_title_comes_with_its_mode_and_queue() {
    let playing_title = streaming(|media, playback| {
        media.source_name = Some("TuneIn".to_owned());
        media.image_url = Some("http://192.0.2.9/cover.png".to_owned());
        playback.mode = Some(PlayMode {
            repeat: Repeat::One,
            shuffle: true,
        });
        playback.progress = Some(Progress {
            position: Duration::from_secs(10),
            duration: Some(Duration::from_secs(200)),
        });
        playback.queue = [1, 2]
            .map(|queue_id| QueueEntry {
                queue_id,
                song: Some(format!("Song {queue_id}")),
                artist: None,
                album: None,
            })
            .to_vec();
        playback.queue_count = 60;
        playback.queue_stale = true;
    });
    let position = Some(Duration::from_millis(12_500));
    let playing = view(
        &playing_title,
        Extras {
            position,
            ..extras()
        },
    );
    let playing = playing.playing.unwrap();
    assert_eq!(playing.title.as_deref(), Some("Slow River"));
    assert_eq!(playing.service.as_deref(), Some("TuneIn"));
    assert!(playing.cover_url.is_some() && playing.can_skip);
    assert_eq!(playing.state, PlayingState::Playing);
    assert_eq!(playing.position_ms, Some(12_500), "the one counted on");
    assert_eq!(playing.duration_ms, Some(200_000));
    assert_eq!(
        (playing.repeat, playing.shuffle),
        (Some(RepeatMode::One), Some(true))
    );
    let current: Vec<bool> = playing.queue.iter().map(|it| it.is_current).collect();
    assert_eq!(current, [false, true]);
    assert_eq!(playing.queue_total, 60);
    assert!(!playing.queue_complete && playing.queue_stale);
}

#[test]
fn a_station_cannot_skip_and_an_unnamed_service_keeps_its_number() {
    let station = shown(&streaming(|media, playback| {
        media.kind = Some(MediaKind::Station);
        media.station = Some("Radio Example".to_owned());
        playback.state = PlayState::Unknown("unknown".to_owned());
    }));
    let playing = station.playing.unwrap();
    assert!(!playing.can_skip);
    assert_eq!(playing.station.as_deref(), Some("Radio Example"));
    assert_eq!(playing.service.as_deref(), Some("3"));
    assert_eq!(playing.state, PlayingState::Unknown);
    assert_eq!((playing.repeat, playing.shuffle), (None, None));
}

#[test]
fn another_input_plays_no_title() {
    let mut other = streaming(|_, _| {});
    other.state.main.source = source("BD");
    assert_eq!(shown(&other).playing, None);
}

#[test]
fn headphones_count_once_they_are_found_and_the_zone_is_on() {
    let kind = DeviceDetailKind::BluetoothHeadphones;
    let bluetooth = |searched, power| {
        shown(&online_with(|state| {
            let detail = DeviceDetail::BluetoothHeadphones(true);
            state.device.details.insert(kind, detail);
            state.device.headphones_searched = searched;
            state.main.power = power;
        }))
        .headphones
    };
    assert_eq!(bluetooth(false, Some(true)), Headphones::Bluetooth);
    assert_eq!(bluetooth(true, Some(true)), Headphones::None);
    assert_eq!(bluetooth(false, Some(false)), Headphones::None);
    let plugged = shown(&online_with(|state| {
        state.audio.headphones_plugged = Some(true);
    }));
    assert_eq!(plugged.headphones, Headphones::PluggedIn);
}

#[test]
fn a_television_names_its_best_picture() {
    let resolution = |family: &str, rates: &[u16]| Resolution {
        family: family.to_owned(),
        rates: rates
            .iter()
            .map(|hertz| FrameRate {
                hertz: *hertz,
                suffix: String::new(),
            })
            .collect(),
    };
    let view = shown(&online_with(|state| {
        let television = HdmiTelevision {
            connected: Some(true),
            hdr: vec!["HDR10".to_owned()],
            resolutions: vec![
                resolution("480p", &[]),
                resolution("4K", &[24, 120, 60]),
                resolution("1080p", &[24, 60]),
            ],
            max_frl: Some("40Gbps".to_owned()),
            ..HdmiTelevision::default()
        };
        let unplugged = HdmiTelevision {
            connected: Some(false),
            ..HdmiTelevision::default()
        };
        state.hdmi.televisions.insert(HdmiOutput::One, television);
        state.hdmi.televisions.insert(HdmiOutput::Two, unplugged);
    }));
    let wanted = TelevisionView {
        output: 1,
        best_resolution: Some("4K120".to_owned()),
        hdr: vec!["HDR10".to_owned()],
        data_rate: Some("40Gbps".to_owned()),
    };
    assert_eq!(view.televisions, [wanted]);
    let old = resolution("480p", &[]);
    assert_eq!(highest_rate(&old), Some(60));
}

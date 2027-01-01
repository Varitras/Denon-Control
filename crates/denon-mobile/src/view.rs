//! Turns the receiver's state into what the app shows. A pure function of its arguments: the same
//! snapshot and extras always give the same view.

use std::time::Duration;

use denon_core::{
    Availability, BASS_TREBLE_DECIBELS, Capabilities, Channel, Colorimetry, ColourSpace,
    ConnectionState, DeviceDetail, DeviceDetailKind, DynamicVolumeLevel, HdmiTelevision,
    HeosPlayback, InOut, Intensity, KnownChannel, KnownDynamicVolumeLevel, KnownSoundMode,
    KnownSoundModeCategory, KnownSource, LEVEL_LIMIT_DECIBELS, MAXIMUM_SET_DECIBELS, MediaKind,
    NO_SAMPLE_RATE, NowPlaying, PixelDepth, PlayState, QUICK_SELECT_SLOTS, RATELESS_FAMILIES,
    ReceiverState, Repeat, Resolution, SetupValue, SetupValueKind, SleepTimer, Snapshot,
    SoundDetail, SoundDetailKind, SoundMode, SoundModeCategory, SoundModeMenu, Source, Volume,
    VolumeDisplay, Zone, ZoneState, is_all_zone_stereo_mode, is_directly_settable, is_heos_source,
    menu_sound_mode, starts_all_zone_stereo,
};
use tokio::time::Instant;

use crate::channels::{arriving, channels_in, channels_out, grid, layout_reading};
use crate::source::kind_of;
use crate::types::{
    BlockReason, ChoiceView, Connection, DiracActive, DiracChoice, Headphones, HistoryEntry,
    LevelView, PlayingState, PlayingView, QueueItem, QuickSelectView, Reading, ReceiverView,
    RepeatMode, RoomCorrection, SignalKind, SignalView, SleepView, SoundCategory, SoundModeChoice,
    SoundView, SourceView, TelevisionView, VideoValue, VolumeScale, ZoneView,
};

/// The step of the subwoofer levels and of the only change a channel level takes.
const LEVEL_STEP_DECIBELS: f32 = 0.5;
/// Bass and treble move in whole decibels.
const TONE_STEP_DECIBELS: f32 = 1.0;
/// What zone 2's volume level says when the zone's volume can be changed; else it names the level.
const ZONE2_VOLUME_VARIABLE: &str = "VAR";
/// The sound format the receiver names while nothing arrives, then without a sample rate (X3800H,
/// 2026-12-05).
const SILENCE: &str = "PCM ZERO";
/// 4K is 2160 lines: families are compared by their lines.
const LINES_PER_K: u32 = 540;
const K_SUFFIX: char = 'K';
const PROGRESSIVE: char = 'p';

/// What the view needs besides the receiver's state.
pub(crate) struct Extras {
    pub session: u64,
    pub now: Instant,
    /// Where the playing title stands at `now`.
    pub position: Option<Duration>,
    /// Newest first.
    pub history: Vec<HistoryEntry>,
}

pub(crate) fn view(snapshot: &Snapshot, extras: Extras) -> ReceiverView {
    let state = &snapshot.state;
    let capabilities = snapshot.capabilities.as_ref();
    let has_zone2 = capabilities.is_some_and(Capabilities::has_zone2);
    let identity = state.identity.as_ref();
    ReceiverView {
        session: extras.session,
        connection: connection(snapshot.connection, extras.now),
        everything_read: everything_read(snapshot),
        model: identity.map(|identity| identity.model.clone()),
        volume_scale: state.main.volume_display.map(|display| match display {
            VolumeDisplay::Relative => VolumeScale::Decibels,
            VolumeDisplay::Absolute => VolumeScale::Absolute,
        }),
        main: zone(snapshot, Zone::Main),
        zone2: has_zone2.then(|| zone(snapshot, Zone::Zone2)),
        sources: sources(state, has_zone2),
        sound: sound(snapshot),
        signal: signal(snapshot),
        menu_open: state.on_screen_menu.filter(|_| takes_remote_keys(snapshot)),
        playing: playing(state, extras.position),
        headphones: headphones(state),
        history: extras.history,
        quick_selects: quick_selects(snapshot),
        televisions: televisions(state),
        has_dirac: capabilities.is_some_and(|capabilities| capabilities.has_dirac),
    }
}

fn everything_read(snapshot: &Snapshot) -> bool {
    let is_expected = snapshot.details_expected || snapshot.speaker_map_expected;
    snapshot.connection == ConnectionState::Online && !is_expected
}

/// A main zone whose power is not known counts as off: no key is sent while unsure.
pub(crate) fn takes_remote_keys(snapshot: &Snapshot) -> bool {
    snapshot.connection == ConnectionState::Online && snapshot.state.main.power == Some(true)
}

fn connection(state: ConnectionState, now: Instant) -> Connection {
    match state {
        ConnectionState::Disconnected => Connection::Disconnected,
        ConnectionState::Connecting => Connection::Connecting,
        ConnectionState::Synchronising => Connection::Reading,
        ConnectionState::Online => Connection::Online,
        ConnectionState::Waiting { retry_at } => Connection::Waiting {
            milliseconds: milliseconds(retry_at.saturating_duration_since(now)),
        },
    }
}

fn milliseconds(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn zone(snapshot: &Snapshot, zone: Zone) -> ZoneView {
    let state = &snapshot.state;
    let told: &ZoneState = match zone {
        Zone::Main => &state.main,
        Zone::Zone2 => &state.zone2,
    };
    ZoneView {
        power: told.power,
        volume: told.volume.map(Volume::decibels),
        maximum: maximum_volume(state, zone),
        step: zone.volume_step_decibels(),
        fixed_volume: fixed_volume(state, zone),
        muted: told.muted,
        source: told
            .source
            .as_ref()
            .map(|source| zone_source(state, source)),
        sleep: match told.sleep {
            None => SleepView::Unknown,
            Some(SleepTimer::Off) => SleepView::Off,
            Some(SleepTimer::Minutes(minutes)) => SleepView::Minutes { minutes },
        },
        takes_commands: snapshot.takes_basic_commands(zone),
        // The receiver says 0 when none is in use.
        quick_select: told
            .quick_select
            .filter(|slot| *slot >= *QUICK_SELECT_SLOTS.start()),
    }
}

/// The receiver reports a limit for the main zone only.
fn maximum_volume(state: &ReceiverState, zone: Zone) -> f32 {
    let told = match zone {
        Zone::Main => state.maximum_volume.map(Volume::decibels),
        Zone::Zone2 => None,
    };
    told.unwrap_or(MAXIMUM_SET_DECIBELS)
        .min(MAXIMUM_SET_DECIBELS)
}

fn fixed_volume(state: &ReceiverState, zone: Zone) -> Option<bool> {
    if zone == Zone::Main {
        return Some(false);
    }
    let level = state.setup_values.get(&SetupValueKind::Zone2VolumeLevel)?;
    Some(level.single()? != ZONE2_VOLUME_VARIABLE)
}

fn zone_source(state: &ReceiverState, source: &Source) -> SourceView {
    let follows_main_zone = *source == Source::Known(KnownSource::FollowMainZone);
    let played = match &state.main.source {
        Some(main) if follows_main_zone => main,
        _ => source,
    };
    SourceView {
        token: source.to_string(),
        follows_main_zone,
        ..source_view(state, played)
    }
}

fn source_view(state: &ReceiverState, source: &Source) -> SourceView {
    let token = source.to_string();
    let told = state.sources.get(&token);
    let name = told
        .and_then(|told| told.name.as_deref())
        .filter(|name| !name.is_empty());
    // The receiver takes only the inputs of its command sheet; the X3600H lists others, too.
    let is_selectable = matches!(source, Source::Known(_));
    let is_television = *source == Source::Known(KnownSource::Tv);
    SourceView {
        name: name.unwrap_or(&token).to_owned(),
        kind: kind_of(source),
        used: told.and_then(|told| told.used) == Some(true),
        follows_main_zone: false,
        main_zone_takes: is_selectable,
        zone2_takes: is_selectable && !is_television,
        token,
    }
}

/// The known inputs in the order of the receiver's own menu, then the others.
fn sources(state: &ReceiverState, has_zone2: bool) -> Vec<SourceView> {
    let place = |source: &Source| match source {
        Source::Known(known) => KnownSource::ALL.iter().position(|other| other == known),
        Source::Unknown(_) => None,
    };
    let mut told: Vec<Source> = state
        .sources
        .keys()
        .map(|token| Source::from_token(token))
        .collect();
    told.sort_by_key(|source| place(source).unwrap_or(usize::MAX));
    let follow = Source::Known(KnownSource::FollowMainZone);
    let follow = SourceView {
        used: true,
        follows_main_zone: true,
        main_zone_takes: false,
        zone2_takes: true,
        ..source_view(state, &follow)
    };
    let follow = (has_zone2 && !told.is_empty()).then_some(follow);
    let told = told.iter().map(|source| source_view(state, source));
    told.chain(follow).collect()
}

fn quick_selects(snapshot: &Snapshot) -> Vec<QuickSelectView> {
    let Some(capabilities) = &snapshot.capabilities else {
        return Vec::new();
    };
    let last = capabilities
        .quick_select_slots
        .unwrap_or(*QUICK_SELECT_SLOTS.end());
    let names = &snapshot.state.device.names;
    (*QUICK_SELECT_SLOTS.start()..=last)
        .map(|slot| QuickSelectView {
            slot,
            name: names.custom_quick_select(slot).map(str::to_owned),
        })
        .collect()
}

pub(crate) fn core_category(category: SoundCategory) -> KnownSoundModeCategory {
    match category {
        SoundCategory::Movie => KnownSoundModeCategory::Movie,
        SoundCategory::Music => KnownSoundModeCategory::Music,
        SoundCategory::Game => KnownSoundModeCategory::Game,
        SoundCategory::Pure => KnownSoundModeCategory::Pure,
    }
}

fn category_view(category: KnownSoundModeCategory) -> SoundCategory {
    match category {
        KnownSoundModeCategory::Movie => SoundCategory::Movie,
        KnownSoundModeCategory::Music => SoundCategory::Music,
        KnownSoundModeCategory::Game => SoundCategory::Game,
        KnownSoundModeCategory::Pure => SoundCategory::Pure,
    }
}

fn known_category(category: &SoundModeCategory) -> Option<SoundCategory> {
    match category {
        SoundModeCategory::Known(known) => Some(category_view(*known)),
        SoundModeCategory::Unknown(_) => None,
    }
}

pub(crate) fn sound(snapshot: &Snapshot) -> SoundView {
    let audio = &snapshot.state.audio;
    let menu = audio.sound_mode_menu.as_ref();
    let level =
        |value: Option<f32>, reason: Option<BlockReason>| block(snapshot, value.is_some(), reason);
    let tone_reason = (audio.tone_control == Some(false)).then_some(BlockReason::ToneControlOff);
    let tone = |value: Option<i8>| {
        let value = value.map(f32::from);
        tone_level(value, level(value, tone_reason))
    };
    let highest = audio.subwoofer_levels.keys().max().copied().unwrap_or(0);
    let subwoofers = (1..=highest).map(|index| {
        let value = audio.subwoofer_levels.get(&index);
        let value = value.map(|level| level.decibels());
        speaker_level(value, false, level(value, None))
    });
    SoundView {
        mode: sound_mode_text(menu, audio.sound_mode.as_ref()),
        category: menu
            .and_then(|menu| menu.category.as_ref())
            .and_then(known_category),
        menu: sound_mode_choices(menu, audio.sound_mode.as_ref()),
        room: room_correction(snapshot),
        tone_control: audio.tone_control,
        bass: tone(audio.bass),
        treble: tone(audio.treble),
        center: center(snapshot),
        subwoofers: subwoofers.collect(),
        dialogue_enhancer: dialogue_enhancer(snapshot),
        dynamic_volume: dynamic_volume(snapshot),
    }
}

/// The first reason that holds, the most general one first.
fn block(snapshot: &Snapshot, is_told: bool, reason: Option<BlockReason>) -> Option<BlockReason> {
    if snapshot.connection != ConnectionState::Online {
        return Some(BlockReason::Offline);
    }
    if !is_told && snapshot.details_expected {
        return Some(BlockReason::NotReadYet);
    }
    if !is_told {
        return Some(BlockReason::NotOffered);
    }
    reason
}

fn tone_level(value: Option<f32>, block: Option<BlockReason>) -> LevelView {
    LevelView {
        value,
        minimum: f32::from(*BASS_TREBLE_DECIBELS.start()),
        maximum: f32::from(*BASS_TREBLE_DECIBELS.end()),
        step: TONE_STEP_DECIBELS,
        steps_only: false,
        block,
    }
}

fn speaker_level(value: Option<f32>, steps_only: bool, block: Option<BlockReason>) -> LevelView {
    LevelView {
        value,
        minimum: -LEVEL_LIMIT_DECIBELS,
        maximum: LEVEL_LIMIT_DECIBELS,
        step: LEVEL_STEP_DECIBELS,
        steps_only,
        block,
    }
}

/// Unlike the other levels, the center is offered although the receiver has not told its value: it
/// does so only after a step.
fn center(snapshot: &Snapshot) -> LevelView {
    let state = &snapshot.state;
    let channel = Channel::Known(KnownChannel::Center);
    let value = state.audio.channel_volumes.get(&channel);
    let is_present = state.speaker_map.as_ref().is_none_or(|map| {
        let label = KnownChannel::Center.token();
        map.active_speakers.iter().any(|cell| cell.label == label)
    });
    let dirac = takes_no_channel_levels(state).then_some(BlockReason::DiracOn);
    speaker_level(
        value.map(|level| level.decibels()),
        true,
        block(snapshot, is_present, dirac),
    )
}

/// With Dirac on the receiver ignores a channel level step without a word (X3800H, 2026-12-24).
fn takes_no_channel_levels(state: &ReceiverState) -> bool {
    matches!(state.audio.dirac_active_slot, Some(Some(_)))
}

fn place_in<T: PartialEq>(choices: &[T], value: &T) -> Option<u8> {
    let place = choices.iter().position(|choice| choice == value)?;
    u8::try_from(place).ok()
}

fn choice_count<T>(choices: &[T]) -> u8 {
    u8::try_from(choices.len()).unwrap_or(u8::MAX)
}

fn dialogue_enhancer(snapshot: &Snapshot) -> ChoiceView {
    let state = &snapshot.state;
    let kind = SoundDetailKind::DialogueEnhancer;
    let value = match state.audio.sound_details.get(&kind) {
        Some(SoundDetail::DialogueEnhancer(intensity)) => place_in(&Intensity::ALL, intensity),
        _ => None,
    };
    let reason = is_refused_now(state, kind).then_some(BlockReason::NotForThisSignal);
    ChoiceView {
        value,
        choices: choice_count(&Intensity::ALL),
        block: block(snapshot, value.is_some(), reason),
    }
}

/// Whether the receiver says that `kind` cannot be set now; not every model tells.
fn is_refused_now(state: &ReceiverState, kind: SoundDetailKind) -> bool {
    let offer = state.audio.sound_detail_availability.get(&kind);
    offer.is_some_and(|offer| *offer != Availability::Available)
}

fn dynamic_volume(snapshot: &Snapshot) -> ChoiceView {
    let state = &snapshot.state;
    let value = match &state.audio.dynamic_volume {
        Some(DynamicVolumeLevel::Known(level)) => place_in(KnownDynamicVolumeLevel::ALL, level),
        _ => None,
    };
    let is_calibrated = state.audio.audyssey_calibrated != Some(false);
    let reason = if is_calibrated {
        BlockReason::OnlyShown
    } else {
        BlockReason::NotCalibrated
    };
    ChoiceView {
        value,
        choices: choice_count(KnownDynamicVolumeLevel::ALL),
        block: block(snapshot, value.is_some(), Some(reason)),
    }
}

/// The menu arrives about 1.5 s after the mode, and the one sent while All Zone Stereo runs marks
/// another mode: an active entry known to mean another mode does not name the reported one.
fn sound_mode_text(menu: Option<&SoundModeMenu>, reported: Option<&SoundMode>) -> Option<String> {
    let names_reported = |name: &str| match reported {
        Some(SoundMode::Known(mode)) => menu_sound_mode(name).is_none_or(|it| it.mode == *mode),
        Some(other) => !is_all_zone_stereo_mode(other),
        None => true,
    };
    let entries = menu.map(|menu| menu.entries.as_slice()).unwrap_or_default();
    let active = entries.iter().find(|entry| entry.active);
    active
        .filter(|entry| names_reported(&entry.name))
        .map(|entry| entry.name.clone())
        .or_else(|| reported.map(ToString::to_string))
}

/// The receiver's own menu, else the modes it takes by name.
fn sound_mode_choices(
    menu: Option<&SoundModeMenu>,
    reported: Option<&SoundMode>,
) -> Vec<SoundModeChoice> {
    let entries = menu.map(|menu| menu.entries.as_slice()).unwrap_or_default();
    let offered: Vec<SoundModeChoice> = entries
        .iter()
        .filter_map(|entry| {
            Some(SoundModeChoice {
                category: Some(known_category(&entry.category)?),
                name: entry.name.clone(),
                active: entry.active,
            })
        })
        .collect();
    // A receiver whose mode is not read yet has not told whether it has a menu either.
    let Some(reported) = reported.filter(|_| offered.is_empty()) else {
        return offered;
    };
    KnownSoundMode::ALL
        .iter()
        .filter(|mode| is_directly_settable(**mode))
        .map(|mode| SoundModeChoice {
            category: None,
            name: mode.token().to_owned(),
            active: *reported == SoundMode::Known(*mode),
        })
        .collect()
}

/// While All Zone Stereo runs the receiver takes no sound mode (X3800H, 2026-12-20). The sound mode
/// tells it on a receiver not asked for the setting yet.
pub(crate) fn all_zone_stereo_runs(state: &ReceiverState) -> bool {
    let kind = SetupValueKind::AllZoneStereo;
    let told = state.setup_values.get(&kind).and_then(SetupValue::single);
    let is_told = told.is_some_and(|value| starts_all_zone_stereo(kind, value));
    let mode = state.audio.sound_mode.as_ref();
    is_told || mode.is_some_and(is_all_zone_stereo_mode)
}

fn room_correction(snapshot: &Snapshot) -> RoomCorrection {
    let Some(capabilities) = &snapshot.capabilities else {
        return RoomCorrection::Unknown;
    };
    let audio = &snapshot.state.audio;
    if capabilities.has_dirac {
        let slots = audio.dirac_slots.iter().map(|(slot, told)| DiracChoice {
            slot: *slot,
            name: told.name.clone().filter(|name| !name.is_empty()),
            has_filter: told.filter_loaded,
        });
        let active = match audio.dirac_active_slot {
            _ if snapshot.dirac_slot_awaited => DiracActive::Unknown,
            None => DiracActive::Unknown,
            Some(None) => DiracActive::Off,
            Some(Some(slot)) => DiracActive::Slot { slot },
        };
        return RoomCorrection::Dirac {
            slots: slots.collect(),
            active,
        };
    }
    if capabilities.has_audyssey {
        return RoomCorrection::Audyssey {
            mode: audio.mult_eq.as_ref().map(ToString::to_string),
            calibrated: audio.audyssey_calibrated,
        };
    }
    RoomCorrection::None
}

/// The receiver writes a missing value as `---` or `NON`, and not always the one usual for its line.
pub(crate) fn is_placeholder(value: &str) -> bool {
    value == NO_SAMPLE_RATE || value.chars().all(|character| character == '-')
}

/// A told value, with the receiver's words for "no signal" told apart.
fn reading(told: Option<&str>) -> Reading {
    match told {
        None => Reading::Unknown,
        Some(value) if is_placeholder(value) => Reading::NoSignal,
        Some(value) => Reading::value(value),
    }
}

fn converted(input: Reading, output: Reading) -> VideoValue {
    VideoValue {
        is_converted: input.is_value() && output.is_value() && input != output,
        input,
        output,
    }
}

pub(crate) fn signal(snapshot: &Snapshot) -> SignalView {
    let state = &snapshot.state;
    let told = &state.signal;
    let map = state.speaker_map.as_ref();
    let layout = told.channel_layout.as_deref();
    let resolution = converted(
        reading(told.input_resolution.as_deref()),
        reading(told.output_resolution.as_deref()),
    );
    let hdmi = &state.hdmi.signal;
    let sample_rate = reading(told.sample_rate.as_deref());
    // The rate is asked for after the format, and only both together tell silence.
    let is_half_read =
        sample_rate == Reading::Unknown && snapshot.connection != ConnectionState::Online;
    let format = match told.input_format.as_deref() {
        _ if is_half_read => Reading::Unknown,
        Some(SILENCE) if sample_rate == Reading::NoSignal => Reading::NoSignal,
        format => reading(format),
    };
    let has_sound = format.is_value();
    SignalView {
        kind: signal_kind(&format, &resolution.input),
        format,
        sample_rate,
        layout: layout_reading(layout),
        channels_in: channels_in(map, layout, has_sound),
        channels_out: channels_out(map),
        arriving: map
            .map(|map| arriving(map, layout, has_sound))
            .unwrap_or_default(),
        speakers: map
            .map(|map| grid(&map.active_speakers))
            .unwrap_or_default(),
        hdr: hdmi_value(&hdmi.hdr, &resolution, Clone::clone),
        colour_space: hdmi_value(&hdmi.colour_space, &resolution, |it| colour_space_text(*it)),
        colour_depth: hdmi_value(&hdmi.depth, &resolution, |it| depth_text(*it)),
        colorimetry: hdmi_value(&hdmi.colorimetry, &resolution, |it| colorimetry_text(*it)),
        resolution,
    }
}

fn signal_kind(sound: &Reading, picture: &Reading) -> SignalKind {
    match (sound, picture) {
        (_, Reading::Value { .. }) => SignalKind::Picture,
        (Reading::Value { .. }, Reading::NoSignal) => SignalKind::SoundOnly,
        (Reading::NoSignal, Reading::NoSignal) => SignalKind::Nothing,
        (_, Reading::Unknown) | (Reading::Unknown, Reading::NoSignal) => SignalKind::Unknown,
    }
}

/// The receiver names nothing both without a picture and for a plain one, so only its resolution
/// tells that there is no signal.
fn hdmi_value<T>(
    told: &InOut<T>,
    resolution: &VideoValue,
    text: impl Fn(&T) -> String,
) -> VideoValue {
    let side = |value: &Option<T>, picture: &Reading| match value {
        Some(value) => reading(Some(&text(value))),
        None if *picture == Reading::NoSignal => Reading::NoSignal,
        None => Reading::Unknown,
    };
    converted(
        side(&told.input, &resolution.input),
        side(&told.output, &resolution.output),
    )
}

/// A code nobody has matched with a name yet.
fn unnamed_code(code: u8) -> String {
    format!("Code {code}")
}

fn colour_space_text(space: ColourSpace) -> String {
    let name = match space {
        ColourSpace::YCbCr422 => "YCbCr 4:2:2",
        ColourSpace::YCbCr444 => "YCbCr 4:4:4",
        ColourSpace::Rgb => "RGB",
        ColourSpace::YCbCr420 => "YCbCr 4:2:0",
        ColourSpace::Bt2020 => "BT.2020",
        ColourSpace::Other(code) => return unnamed_code(code),
    };
    name.to_owned()
}

fn depth_text(depth: PixelDepth) -> String {
    match depth {
        PixelDepth::Bits8 => "8 bit".to_owned(),
        PixelDepth::Bits12 => "12 bit".to_owned(),
        PixelDepth::Other(code) => unnamed_code(code),
    }
}

fn colorimetry_text(colorimetry: Colorimetry) -> String {
    match colorimetry {
        Colorimetry::Bt2020 => "BT.2020".to_owned(),
        Colorimetry::Other(code) => unnamed_code(code),
    }
}

/// `position` replaces the one HEOS told last, which is older than this report.
fn playing(state: &ReceiverState, position: Option<Duration>) -> Option<PlayingView> {
    if !is_heos_source(state.main.source.as_ref()) {
        return None;
    }
    if state.media.is_none() && state.playback.is_none() {
        return None;
    }
    let media = state.media.clone().unwrap_or_default();
    let playback = state.playback.clone().unwrap_or_default();
    let mode = playback.mode;
    Some(PlayingView {
        service: service(&media),
        state: playing_state(&playback.state),
        position_ms: position.map(milliseconds),
        duration_ms: playback
            .progress
            .and_then(|progress| progress.duration)
            .map(milliseconds),
        can_skip: media.kind != Some(MediaKind::Station),
        repeat: mode.map(|mode| repeat_view(mode.repeat)),
        shuffle: mode.map(|mode| mode.shuffle),
        queue: queue(&playback, media.queue_id),
        queue_total: u32::try_from(playback.queue_count).unwrap_or(u32::MAX),
        queue_complete: playback.queue_complete,
        queue_stale: playback.queue_stale,
        title: media.song,
        artist: media.artist,
        album: media.album,
        station: media.station,
        cover_url: media.image_url,
    })
}

/// The service's name, or its number while HEOS has not named it.
fn service(media: &NowPlaying) -> Option<String> {
    let number = || media.source_id.map(|number| number.to_string());
    media.source_name.clone().or_else(number)
}

fn playing_state(state: &PlayState) -> PlayingState {
    match state {
        PlayState::Play => PlayingState::Playing,
        PlayState::Pause => PlayingState::Paused,
        PlayState::Stop => PlayingState::Stopped,
        PlayState::Unknown(_) => PlayingState::Unknown,
    }
}

fn repeat_view(repeat: Repeat) -> RepeatMode {
    match repeat {
        Repeat::Off => RepeatMode::Off,
        Repeat::All => RepeatMode::All,
        Repeat::One => RepeatMode::One,
    }
}

fn queue(playback: &HeosPlayback, current: Option<i64>) -> Vec<QueueItem> {
    let items = playback.queue.iter().map(|entry| QueueItem {
        id: entry.queue_id,
        title: entry.song.clone(),
        artist: entry.artist.clone(),
        album: entry.album.clone(),
        is_current: current == Some(entry.queue_id),
    });
    items.collect()
}

/// None while the main zone is off: they play its sound.
fn headphones(state: &ReceiverState) -> Headphones {
    if state.main.power == Some(false) {
        return Headphones::None;
    }
    if state.audio.headphones_plugged == Some(true) {
        return Headphones::PluggedIn;
    }
    let kind = DeviceDetailKind::BluetoothHeadphones;
    let connected = Some(&DeviceDetail::BluetoothHeadphones(true));
    let is_connected = state.device.details.get(&kind) == connected;
    // The receiver tells them as connected while it still looks for them.
    if is_connected && !state.device.headphones_searched {
        return Headphones::Bluetooth;
    }
    Headphones::None
}

fn televisions(state: &ReceiverState) -> Vec<TelevisionView> {
    let connected = state
        .hdmi
        .televisions
        .iter()
        .filter(|(_, television)| television.connected != Some(false));
    let views = connected.map(|(output, television)| TelevisionView {
        output: output.number(),
        best_resolution: best_resolution(television),
        hdr: television.hdr.clone(),
        data_rate: television.max_frl.clone(),
    });
    views.collect()
}

fn best_resolution(television: &HdmiTelevision) -> Option<String> {
    let largest = television
        .resolutions
        .iter()
        .max_by_key(|resolution| family_rank(&resolution.family))?;
    Some(format!("{}{}", largest.family, highest_rate(largest)?))
}

/// A family the receiver names without rates runs at its norm rate.
fn highest_rate(resolution: &Resolution) -> Option<u16> {
    let told = resolution.rates.iter().map(|rate| rate.hertz).max();
    let norm = || {
        let mut families = RATELESS_FAMILIES.iter();
        let family = families.find(|(family, _)| *family == resolution.family);
        family.map(|(_, hertz)| *hertz)
    };
    told.or_else(norm)
}

/// Lines, then progressive before interlaced; a family of another form comes last.
fn family_rank(family: &str) -> (u32, bool) {
    let digits_end = family
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(family.len());
    let number: u32 = family[..digits_end].parse().unwrap_or_default();
    let is_in_k = family[digits_end..].starts_with(K_SUFFIX);
    let lines = if is_in_k {
        number.saturating_mul(LINES_PER_K)
    } else {
        number
    };
    (lines, family.contains(PROGRESSIVE))
}

#[cfg(test)]
mod tests;

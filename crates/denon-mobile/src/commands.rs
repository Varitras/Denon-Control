//! Every task the app can give for the open receiver. Each ends in a `CommandOutcome`; the new
//! value comes with the next report.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use denon_core::{
    ChannelLevel, Command, ConnectionState, Intensity, KnownChannel, KnownSource,
    MAXIMUM_QUIET_DECIBELS, MINIMUM_VOLUME_DECIBELS, MenuKey, PlaybackCommand, ReceiverHandle,
    Repeat, SoundDetail, SoundMode, SoundModeCategory, Source, Volume, Zone, all_zone_stereo_runs,
    check_volume,
};

use crate::channel_levels::{channel_levels, listed_channel};
use crate::equalizer::{CurveChange, EqualizerDesk, EqualizerSpeakerChoice, Switching};
use crate::outcome::{CommandOutcome, RefusalReason};
use crate::session::{Engine, Session};
use crate::settings::{SettingChange, SettingId, setting_command};
use crate::types::{LevelView, RepeatMode, SoundCategory, ZoneId};
use crate::view::{core_category, sound, takes_remote_keys};
use crate::volume::VolumeLane;

/// The highest volume in decibels that needs no permission, see `Session::set_loud_allowed`.
#[uniffi::export]
pub fn quiet_limit() -> f32 {
    MAXIMUM_QUIET_DECIBELS
}

/// The bottom of every volume, in decibels.
#[uniffi::export]
pub fn minimum_volume() -> f32 {
    MINIMUM_VOLUME_DECIBELS
}

/// A volume in decibels as the receiver's other scale writes it, 0 to 98.
#[uniffi::export]
pub fn absolute_volume(decibels: f32) -> f32 {
    decibels - MINIMUM_VOLUME_DECIBELS
}

/// The levels of `SoundView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LevelControl {
    Bass,
    Treble,
    /// Takes `step_level` only.
    Center,
    /// `number` counts from 1, as `SoundView::subwoofers` does.
    Subwoofer {
        number: u8,
    },
}

/// What the player can be told; all need the main zone to play the streaming module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlaybackTask {
    Play,
    Pause,
    Stop,
    /// Not for a station, see `PlayingView::can_skip`.
    Next,
    /// As `Next`.
    Previous,
    Repeat {
        mode: RepeatMode,
    },
    Shuffle {
        on: bool,
    },
}

impl From<PlaybackTask> for PlaybackCommand {
    fn from(task: PlaybackTask) -> Self {
        match task {
            PlaybackTask::Play => Self::Play,
            PlaybackTask::Pause => Self::Pause,
            PlaybackTask::Stop => Self::Stop,
            PlaybackTask::Next => Self::Next,
            PlaybackTask::Previous => Self::Previous,
            PlaybackTask::Repeat { mode } => Self::SetRepeat(match mode {
                RepeatMode::Off => Repeat::Off,
                RepeatMode::All => Repeat::All,
                RepeatMode::One => Repeat::One,
            }),
            PlaybackTask::Shuffle { on } => Self::SetShuffle(on),
        }
    }
}

/// The keys of the receiver's remote control that move through its on-screen menu, and the lists
/// they open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Back,
    Options,
    Info,
    ChannelLevel,
}

impl From<RemoteKey> for MenuKey {
    fn from(key: RemoteKey) -> Self {
        match key {
            RemoteKey::Up => Self::CursorUp,
            RemoteKey::Down => Self::CursorDown,
            RemoteKey::Left => Self::CursorLeft,
            RemoteKey::Right => Self::CursorRight,
            RemoteKey::Enter => Self::Enter,
            RemoteKey::Back => Self::Back,
            RemoteKey::Options => Self::Options,
            RemoteKey::Info => Self::Info,
            RemoteKey::ChannelLevel => Self::ChannelLevel,
        }
    }
}

impl From<ZoneId> for Zone {
    fn from(zone: ZoneId) -> Self {
        match zone {
            ZoneId::Main => Self::Main,
            ZoneId::Zone2 => Self::Zone2,
        }
    }
}

#[uniffi::export]
impl Session {
    /// Switches one zone; the other one stays as it is.
    pub async fn set_power(&self, zone: ZoneId, on: bool) -> CommandOutcome {
        self.command(move |link| async move { link.set_power(zone.into(), on).await })
            .await
    }

    /// Sets a volume in decibels, rounded to the zone's step. For one value at a time; a finger on
    /// the slider or a held key goes through `set_volume_dragging`.
    pub async fn set_volume(&self, zone: ZoneId, decibels: f32) -> CommandOutcome {
        self.command(move |link| async move { link.set_volume(zone.into(), decibels).await })
            .await
    }

    /// Sets a volume as `set_volume` does, while it is still moving. Call it for every change:
    /// ten values a second go out at most, the last one always does, and one overtaken by a later
    /// call ends as `Superseded`.
    pub async fn set_volume_dragging(&self, zone: ZoneId, decibels: f32) -> CommandOutcome {
        self.command(move |link| async move { link.drag_volume(zone.into(), decibels).await })
            .await
    }

    /// Moves the volume by one `ZoneView::step`.
    pub async fn step_volume(&self, zone: ZoneId, up: bool) -> CommandOutcome {
        self.command(move |link| async move { link.step_volume(zone.into(), up).await })
            .await
    }

    pub async fn set_muted(&self, zone: ZoneId, muted: bool) -> CommandOutcome {
        let zone = zone.into();
        self.command(move |link| async move { link.send(Command::Mute { zone, muted }).await })
            .await
    }

    /// Chooses an input by `SourceView::token`. Zone 2 must be on: the receiver would switch it on.
    pub async fn select_source(&self, zone: ZoneId, token: String) -> CommandOutcome {
        self.command(move |link| async move { link.select_source(zone.into(), &token).await })
            .await
    }

    /// Recalls what the receiver stored under a quick select button. Zone 2 must be on.
    pub async fn quick_select(&self, zone: ZoneId, slot: u8) -> CommandOutcome {
        self.command(move |link| async move { link.quick_select(zone.into(), slot).await })
            .await
    }

    /// Switches the zone off after 1 to 120 minutes; `None` ends the timer. Zone 2 must be on.
    pub async fn set_sleep(&self, zone: ZoneId, minutes: Option<u16>) -> CommandOutcome {
        self.command(move |link| async move { link.set_sleep(zone.into(), minutes).await })
            .await
    }

    /// Switches to the group's own mode for the present signal.
    pub async fn select_sound_category(&self, category: SoundCategory) -> CommandOutcome {
        self.command(move |link| async move { link.select_category(category).await })
            .await
    }

    /// Chooses an entry of `SoundView::menu` by its `category` and `name`. Can take some seconds:
    /// some modes are only reached step by step.
    pub async fn select_sound_mode(
        &self,
        category: Option<SoundCategory>,
        name: String,
    ) -> CommandOutcome {
        self.command(move |link| async move { link.select_mode(category, &name).await })
            .await
    }

    /// Chooses a Dirac filter by `DiracChoice::slot`; `None` switches Dirac off.
    pub async fn select_dirac_slot(&self, slot: Option<u8>) -> CommandOutcome {
        self.command(move |link| async move { link.select_dirac_slot(slot).await })
            .await
    }

    /// Without it the receiver ignores bass and treble.
    pub async fn set_tone_control(&self, on: bool) -> CommandOutcome {
        let command = Command::ToneControl(on);
        self.command(move |link| async move { link.send(command).await })
            .await
    }

    /// Sets a level in decibels, rounded to its step. Not for one with `LevelView::steps_only`.
    pub async fn set_level(&self, control: LevelControl, decibels: f32) -> CommandOutcome {
        self.command(move |link| async move { link.set_level(control, decibels).await })
            .await
    }

    /// Moves a level by one `LevelView::step`.
    pub async fn step_level(&self, control: LevelControl, up: bool) -> CommandOutcome {
        self.command(move |link| async move { link.step_level(control, up).await })
            .await
    }

    /// Moves the level of a speaker of `SoundView::channels` by one step of 0.5 dB.
    pub async fn step_channel_level(&self, channel: String, up: bool) -> CommandOutcome {
        self.command(move |link| async move { link.step_channel_level(&channel, up).await })
            .await
    }

    /// Changes one setting of `ReceiverView::settings`. What it does not take, and what it holds
    /// already, is not sent. A moving slider gives one value, when it is let go.
    pub async fn set_setting(&self, id: SettingId, change: SettingChange) -> CommandOutcome {
        self.command(move |link| async move { link.set_setting(id, change).await })
            .await
    }

    /// Sets one band of a curve of `ReceiverView::equalizer`, when the finger lets go. `reading` is
    /// the `EqualizerView::reading` the curve was shown with, `band` counts from 0 and `tenths` are
    /// tenths of a decibel. Changes given one after the other are all kept; one overtaken by a later
    /// value for the same band ends as `Superseded`.
    pub async fn set_equalizer_band(
        &self,
        reading: u64,
        speakers: EqualizerSpeakerChoice,
        band: u8,
        tenths: i32,
    ) -> CommandOutcome {
        self.command(move |link| async move {
            link.set_equalizer_band(reading, &speakers, band, tenths)
                .await
        })
        .await
    }

    /// Sets every band of a curve to 0, for each of its speakers.
    pub async fn flatten_equalizer(
        &self,
        reading: u64,
        speakers: EqualizerSpeakerChoice,
    ) -> CommandOutcome {
        self.command(move |link| async move { link.flatten_equalizer(reading, &speakers).await })
            .await
    }

    /// `value` as in `SoundView::dialogue_enhancer`.
    pub async fn set_dialogue_enhancer(&self, value: u8) -> CommandOutcome {
        self.command(move |link| async move { link.set_dialogue_enhancer(value).await })
            .await
    }

    pub async fn playback(&self, task: PlaybackTask) -> CommandOutcome {
        self.command(move |link| async move {
            match link.handle.control_playback(task.into()).await {
                Ok(()) => CommandOutcome::Confirmed,
                Err(error) => error.into(),
            }
        })
        .await
    }

    /// Presses a key of the remote control. Needs the main zone to be on, else it ends as
    /// `MainZoneOff`. The receiver answers no key, so `Confirmed` only says that it was sent; while
    /// one is held, send the next only after that.
    pub async fn press_remote_key(&self, key: RemoteKey) -> CommandOutcome {
        self.command(move |link| async move { link.press_key(Command::MenuKey(key.into())).await })
            .await
    }

    /// Opens or closes the receiver's setup menu, under the conditions of `press_remote_key`. Sent
    /// also when `ReceiverView::menu_open` says so already: the menu can close without a word.
    pub async fn set_menu_open(&self, open: bool) -> CommandOutcome {
        self.command(
            move |link| async move { link.press_key(Command::OnScreenMenu { open }).await },
        )
        .await
    }

    /// Reads the next entries of the queue, or a stale one again from its start; they come with the
    /// next report.
    pub async fn load_more_queue(&self) -> CommandOutcome {
        self.command(|link| async move { link.load_more_queue().await })
            .await
    }
}

impl Session {
    async fn command<F: Future<Output = CommandOutcome> + Send + 'static>(
        &self,
        task: impl FnOnce(Link) -> F + Send + 'static,
    ) -> CommandOutcome {
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move {
            match engine.link() {
                Some(link) => task(link).await,
                None => CommandOutcome::NotConnected,
            }
        })
        .await
    }
}

/// What belongs to the tasks of one connection.
pub(crate) struct Tasks {
    pub handle: ReceiverHandle,
    main_volume: VolumeLane,
    zone2_volume: VolumeLane,
    /// Two selections at once would take each other's answers for their own.
    sound_mode: tokio::sync::Mutex<()>,
    pub equalizer: Arc<EqualizerDesk>,
}

impl Tasks {
    pub fn new(handle: ReceiverHandle) -> Self {
        Self {
            handle,
            main_volume: VolumeLane::new(),
            zone2_volume: VolumeLane::new(),
            sound_mode: tokio::sync::Mutex::new(()),
            equalizer: Arc::default(),
        }
    }

    pub fn volume(&self, zone: Zone) -> &VolumeLane {
        match zone {
            Zone::Main => &self.main_volume,
            Zone::Zone2 => &self.zone2_volume,
        }
    }

    /// Ends what still waits for its turn.
    pub fn discard_volumes(&self) {
        self.main_volume.discard();
        self.zone2_volume.discard();
    }
}

/// The open connection as one task sees it: it stays with this one when another is opened.
pub(crate) struct Link {
    engine: Arc<Engine>,
    tasks: Arc<Tasks>,
    handle: ReceiverHandle,
}

impl Engine {
    pub(crate) fn link(self: &Arc<Self>) -> Option<Link> {
        let tasks = self.tasks()?;
        Some(Link {
            engine: Arc::clone(self),
            handle: tasks.handle.clone(),
            tasks,
        })
    }
}

fn stepped(level: &LevelView, up: bool) -> Option<f32> {
    let step = if up { level.step } else { -level.step };
    level.value.map(|value| value + step)
}

fn is_in_range(level: &LevelView, value: f32) -> bool {
    (level.minimum..=level.maximum).contains(&value)
}

/// `value` on the nearest `step`; `None` for what is no number.
fn on_step(value: f32, step: f32) -> Option<f32> {
    // Adding zero turns the -0.0 of a small negative value into 0.0.
    value
        .is_finite()
        .then(|| (value / step).round() * step + 0.0)
}

impl Link {
    fn is_loud(&self) -> bool {
        self.engine.is_loud_allowed.load(Ordering::SeqCst)
    }

    async fn send(&self, command: Command) -> CommandOutcome {
        let result = if self.is_loud() {
            self.handle.send_allowing_loud(command).await
        } else {
            self.handle.send(command).await
        };
        result.into()
    }

    fn is_online(&self) -> bool {
        self.handle.snapshot().connection == ConnectionState::Online
    }

    async fn set_power(&self, zone: Zone, on: bool) -> CommandOutcome {
        self.tasks.volume(zone).discard();
        self.send(Command::ZonePower { zone, on }).await
    }

    /// The command for `decibels`, or why there is none.
    fn volume_command(&self, zone: Zone, decibels: f32) -> Result<Command, CommandOutcome> {
        let out_of_range = || CommandOutcome::refused(RefusalReason::OutOfRange);
        let decibels = on_step(decibels, zone.volume_step_decibels()).ok_or_else(out_of_range)?;
        check_volume(decibels, self.is_loud()).map_err(CommandOutcome::from)?;
        let volume = Volume::from_decibels(decibels).map_err(|_| out_of_range())?;
        Ok(Command::SetVolume { zone, volume })
    }

    async fn set_volume(&self, zone: Zone, decibels: f32) -> CommandOutcome {
        match self.volume_command(zone, decibels) {
            Ok(command) => {
                self.tasks.volume(zone).discard();
                self.send(command).await
            }
            Err(outcome) => outcome,
        }
    }

    /// A value that cannot be sent leaves the one before it waiting: the slider stops there.
    async fn drag_volume(&self, zone: Zone, decibels: f32) -> CommandOutcome {
        let command = match self.volume_command(zone, decibels) {
            Ok(command) => command,
            Err(outcome) => return outcome,
        };
        if !self.tasks.volume(zone).turn(decibels).await {
            return CommandOutcome::Superseded;
        }
        self.send(command).await
    }

    async fn step_volume(&self, zone: Zone, up: bool) -> CommandOutcome {
        self.tasks.volume(zone).discard();
        self.send(Command::StepVolume { zone, up }).await
    }

    /// A source or quick select for zone 2 switches it on, and a sleep timer needs something to end.
    fn zone_refusal(&self, zone: Zone) -> Option<CommandOutcome> {
        let snapshot = self.handle.snapshot();
        if zone == Zone::Main || !snapshot.takes_basic_commands(zone) {
            return None;
        }
        let is_on = snapshot.state.zone2.power == Some(true);
        (!is_on).then(|| CommandOutcome::refused(RefusalReason::Zone2Off))
    }

    pub(crate) async fn select_source(&self, zone: Zone, token: &str) -> CommandOutcome {
        let source = Source::from_token(token);
        let is_taken = match (&source, zone) {
            (Source::Unknown(_), _) => false,
            (Source::Known(known), Zone::Main) => *known != KnownSource::FollowMainZone,
            (Source::Known(known), Zone::Zone2) => *known != KnownSource::Tv,
        };
        if !is_taken {
            return CommandOutcome::refused(RefusalReason::NotSupported);
        }
        if let Some(refusal) = self.zone_refusal(zone) {
            return refusal;
        }
        let _switching = self.switching_curves(zone);
        self.send(Command::SelectSource { zone, source }).await
    }

    async fn quick_select(&self, zone: Zone, slot: u8) -> CommandOutcome {
        if let Some(refusal) = self.zone_refusal(zone) {
            return refusal;
        }
        self.tasks.volume(zone).discard();
        let _switching = self.switching_curves(zone);
        self.send(Command::QuickSelectRecall { zone, slot }).await
    }

    /// Held while the main zone changes to what it may have other curves for.
    fn switching_curves(&self, zone: Zone) -> Option<Switching<'_>> {
        (zone == Zone::Main).then(|| self.tasks.equalizer.switching())
    }

    async fn set_sleep(&self, zone: Zone, minutes: Option<u16>) -> CommandOutcome {
        if let Some(refusal) = self.zone_refusal(zone) {
            return refusal;
        }
        self.send(Command::Sleep { zone, minutes }).await
    }

    /// `command` is one of the remote control's.
    async fn press_key(&self, command: Command) -> CommandOutcome {
        if !self.is_online() {
            return CommandOutcome::NotConnected;
        }
        if !takes_remote_keys(&self.handle.snapshot()) {
            return CommandOutcome::refused(RefusalReason::MainZoneOff);
        }
        self.send(command).await
    }

    /// Why no sound mode can be chosen now.
    fn sound_mode_refusal(&self) -> Option<CommandOutcome> {
        if !self.is_online() {
            return Some(CommandOutcome::NotConnected);
        }
        all_zone_stereo_runs(&self.handle.snapshot().state)
            .then(|| CommandOutcome::refused(RefusalReason::AllZoneStereoRuns))
    }

    async fn select_category(&self, category: SoundCategory) -> CommandOutcome {
        let _turn = self.tasks.sound_mode.lock().await;
        if let Some(refusal) = self.sound_mode_refusal() {
            return refusal;
        }
        let category = core_category(category);
        let command = Command::SelectSoundModeCategory(category);
        let outcome = self.send(command).await;
        // The receiver answers nothing when the group's own mode is active already.
        let menu = self.handle.snapshot().state.audio.sound_mode_menu;
        let current = menu.and_then(|menu| menu.category);
        let is_active = current == Some(SoundModeCategory::Known(category));
        if outcome == CommandOutcome::NotConfirmed && is_active {
            return CommandOutcome::AlreadySet;
        }
        outcome
    }

    async fn select_mode(&self, category: Option<SoundCategory>, name: &str) -> CommandOutcome {
        let _turn = self.tasks.sound_mode.lock().await;
        if let Some(refusal) = self.sound_mode_refusal() {
            return refusal;
        }
        let Some(category) = category else {
            return self.select_mode_by_name(name).await;
        };
        let snapshot = self.handle.snapshot();
        let offered = sound(&snapshot).menu;
        let mut entries = offered.iter().filter(|entry| entry.name == name);
        let entry = entries.find(|entry| entry.category == Some(category));
        match entry {
            None => return CommandOutcome::refused(RefusalReason::SoundModeNotReached),
            // The receiver would answer nothing.
            Some(entry) if entry.active => return CommandOutcome::AlreadySet,
            Some(_) => {}
        }
        let category = core_category(category);
        match self.handle.select_sound_mode_entry(category, name).await {
            Ok(()) => CommandOutcome::Confirmed,
            Err(error) => error.into(),
        }
    }

    async fn select_mode_by_name(&self, name: &str) -> CommandOutcome {
        let mode = SoundMode::from_token(name);
        // The receiver would answer nothing.
        if self.handle.snapshot().state.audio.sound_mode.as_ref() == Some(&mode) {
            return CommandOutcome::AlreadySet;
        }
        self.send(Command::SelectSoundMode(mode)).await
    }

    pub(crate) async fn select_dirac_slot(&self, slot: Option<u8>) -> CommandOutcome {
        let slots = self.handle.snapshot().state.audio.dirac_slots;
        let chosen = slot.and_then(|slot| slots.get(&slot));
        if chosen.is_some_and(|chosen| chosen.filter_loaded == Some(false)) {
            return CommandOutcome::refused(RefusalReason::NoDiracFilter);
        }
        let _switching = self.switching_curves(Zone::Main);
        self.send(Command::DiracSlot(slot)).await
    }

    fn level(&self, control: LevelControl) -> Option<LevelView> {
        let sound = sound(&self.handle.snapshot());
        match control {
            LevelControl::Bass => Some(sound.bass),
            LevelControl::Treble => Some(sound.treble),
            LevelControl::Center => Some(sound.center),
            LevelControl::Subwoofer { number } => {
                let place = usize::from(number.checked_sub(1)?);
                sound.subwoofers.get(place).cloned()
            }
        }
    }

    async fn set_level(&self, control: LevelControl, decibels: f32) -> CommandOutcome {
        let Some(level) = self.level(control) else {
            return CommandOutcome::refused(RefusalReason::NotSupported);
        };
        if let Some(block) = level.block {
            return CommandOutcome::blocked(block);
        }
        let range = level.minimum..=level.maximum;
        let decibels = on_step(decibels, level.step).filter(|decibels| range.contains(decibels));
        let Some(decibels) = decibels else {
            return CommandOutcome::refused(RefusalReason::OutOfRange);
        };
        match level_command(control, decibels) {
            Some(command) => self.send(command).await,
            None => CommandOutcome::refused(RefusalReason::NotSupported),
        }
    }

    async fn step_level(&self, control: LevelControl, up: bool) -> CommandOutcome {
        let Some(level) = self.level(control) else {
            return CommandOutcome::refused(RefusalReason::NotSupported);
        };
        if let Some(block) = level.block {
            return CommandOutcome::blocked(block);
        }
        if level.steps_only {
            return self.step_speaker(KnownChannel::Center, &level, up).await;
        }
        let target = stepped(&level, up);
        if target.is_some_and(|target| !is_in_range(&level, target)) {
            return CommandOutcome::refused(RefusalReason::OutOfRange);
        }
        match target.and_then(|target| level_command(control, target)) {
            Some(command) => self.send(command).await,
            None => CommandOutcome::refused(RefusalReason::ValueUnknown),
        }
    }

    pub(crate) async fn step_channel_level(&self, name: &str, up: bool) -> CommandOutcome {
        let snapshot = self.handle.snapshot();
        let mut rows = channel_levels(&snapshot).into_iter();
        let row = rows.find(|row| row.channel == name);
        let (Some(row), Some(channel)) = (row, listed_channel(&snapshot, name)) else {
            return CommandOutcome::refused(RefusalReason::NotSupported);
        };
        self.step_speaker(channel, &row.level, up).await
    }

    /// `level` is the one of `channel`.
    async fn step_speaker(
        &self,
        channel: KnownChannel,
        level: &LevelView,
        up: bool,
    ) -> CommandOutcome {
        if let Some(block) = level.block {
            return CommandOutcome::blocked(block);
        }
        if stepped(level, up).is_some_and(|target| !is_in_range(level, target)) {
            return CommandOutcome::refused(RefusalReason::OutOfRange);
        }
        self.send(Command::StepChannelLevel { channel, up }).await
    }

    pub(crate) async fn set_setting(&self, id: SettingId, change: SettingChange) -> CommandOutcome {
        let command = match setting_command(&self.handle.snapshot(), id, change) {
            Ok(command) => command,
            Err(outcome) => return outcome,
        };
        let is_preset = id == SettingId::SpeakerPreset;
        let _switching = is_preset.then(|| self.tasks.equalizer.switching());
        self.send(command).await
    }

    pub(crate) async fn set_equalizer_band(
        &self,
        reading: u64,
        speakers: &EqualizerSpeakerChoice,
        band: u8,
        tenths: i32,
    ) -> CommandOutcome {
        let Some(change) = CurveChange::band(band, tenths) else {
            return CommandOutcome::refused(RefusalReason::OutOfRange);
        };
        self.change_curve(reading, speakers, change).await
    }

    pub(crate) async fn flatten_equalizer(
        &self,
        reading: u64,
        speakers: &EqualizerSpeakerChoice,
    ) -> CommandOutcome {
        self.change_curve(reading, speakers, CurveChange::Flatten)
            .await
    }

    async fn change_curve(
        &self,
        reading: u64,
        speakers: &EqualizerSpeakerChoice,
        change: CurveChange,
    ) -> CommandOutcome {
        let desk = &self.tasks.equalizer;
        desk.change(&self.handle, reading, speakers, change).await
    }

    async fn set_dialogue_enhancer(&self, value: u8) -> CommandOutcome {
        if let Some(block) = sound(&self.handle.snapshot()).dialogue_enhancer.block {
            return CommandOutcome::blocked(block);
        }
        let Some(intensity) = Intensity::ALL.get(usize::from(value)) else {
            return CommandOutcome::refused(RefusalReason::OutOfRange);
        };
        let detail = SoundDetail::DialogueEnhancer(*intensity);
        self.send(Command::SetSoundDetail(detail)).await
    }

    async fn load_more_queue(&self) -> CommandOutcome {
        let playback = self.handle.snapshot().state.playback;
        if playback.is_some_and(|playback| playback.queue_complete && !playback.queue_stale) {
            return CommandOutcome::AlreadySet;
        }
        match self.handle.extend_queue().await {
            Ok(_) => CommandOutcome::Confirmed,
            Err(error) => error.into(),
        }
    }
}

/// `decibels` lies on the control's step and within its range. `None` for the center, which takes
/// steps only.
fn level_command(control: LevelControl, decibels: f32) -> Option<Command> {
    match control {
        LevelControl::Bass => Some(Command::Bass(decibels as i8)),
        LevelControl::Treble => Some(Command::Treble(decibels as i8)),
        LevelControl::Center => None,
        LevelControl::Subwoofer { number } => Some(Command::SubwooferLevel {
            index: number,
            level: ChannelLevel::from_decibels(decibels).ok()?,
        }),
    }
}

#[cfg(test)]
mod tests;

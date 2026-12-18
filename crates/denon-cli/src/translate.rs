//! Pure translation of parsed arguments into receiver commands.

use crate::CliError;
use crate::arguments::{
    Action, HistoryArgument, MinutesOrOff, PlayItem, QueueEdit, RepeatArgument, SlotOrOff,
    VolumeSetting, ZoneArgument,
};
use denon_core::{
    BASS_TREBLE_DECIBELS, ChannelLevel, Command, DIRAC_SLOTS, HistoryKind, KnownSource,
    LEVEL_LIMIT_DECIBELS, LibrarySection, MAXIMUM_QUIET_DECIBELS, MAXIMUM_SET_DECIBELS,
    MINIMUM_VOLUME_DECIBELS, PlaybackCommand, ProtocolError, QUICK_SELECT_SLOTS, QueueCommand,
    QueueMode, QuietRefusal, ReceiverState, Repeat, SLEEP_MINUTES, SUBWOOFER_INDICES, SoundMode,
    Source, Volume, Zone, check_step, check_volume, is_directly_settable,
};
use std::fmt::Display;
use std::ops::RangeInclusive;

/// The commands of one action, and whether `--loud` lets them raise a zone above
/// `denon_core::MAXIMUM_QUIET_DECIBELS`.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub commands: Vec<Command>,
    pub loud: bool,
}

fn usage(error: impl ToString) -> CliError {
    CliError::Usage(error.to_string())
}

/// A value outside a settable range, worded like the encoder's own refusal. The range is checked
/// here, before the step: the conversion to a wire type checks its own wider range and would
/// report the step of a value that is out of range.
fn out_of_range(value: impl Display, minimum: impl Display, maximum: impl Display) -> CliError {
    let error = ProtocolError::OutOfRange {
        value: value.to_string(),
        minimum: minimum.to_string(),
        maximum: maximum.to_string(),
    };
    CliError::Refused(error.to_string())
}

/// A whole number the receiver takes, such as a slot.
fn whole_in_range<T>(value: i64, settable: RangeInclusive<T>) -> Result<T, CliError>
where
    T: TryFrom<i64> + PartialOrd + Display,
{
    T::try_from(value)
        .ok()
        .filter(|number| settable.contains(number))
        .ok_or_else(|| out_of_range(value, settable.start(), settable.end()))
}

fn decibels_in_range(decibels: f32, settable: RangeInclusive<f32>) -> Result<f32, CliError> {
    if !decibels.is_finite() {
        return Err(usage(format!("{decibels} is not a number of decibels")));
    }
    if settable.contains(&decibels) {
        return Ok(decibels);
    }
    Err(out_of_range(decibels, settable.start(), settable.end()))
}

fn require_whole_decibels(decibels: f32) -> Result<(), CliError> {
    if decibels.fract() == 0.0 {
        return Ok(());
    }
    Err(usage(format!(
        "{decibels} dB is not a whole number of decibels"
    )))
}

fn zone(argument: ZoneArgument) -> Zone {
    match argument {
        ZoneArgument::Main => Zone::Main,
        ZoneArgument::Zone2 => Zone::Zone2,
    }
}

/// Translates a receiver command action; reads and offline actions are not commands.
pub fn translate(action: &Action) -> Result<Request, CliError> {
    let command = match action {
        Action::Power {
            state,
            zone: selected,
        } => Command::ZonePower {
            zone: zone(*selected),
            on: state.is_on(),
        },
        Action::SystemPower { state } => Command::SystemPower { on: state.is_on() },
        Action::Volume {
            target,
            count,
            loud,
            zone: selected,
        } => {
            return Ok(Request {
                commands: volume(target, *count, *loud, zone(*selected))?,
                loud: *loud,
            });
        }
        Action::Mute {
            state,
            zone: selected,
        } => Command::Mute {
            zone: zone(*selected),
            muted: state.is_on(),
        },
        Action::Source { token } => Command::SelectSource {
            zone: Zone::Main,
            source: source(token)?,
        },
        Action::SoundMode { token } => Command::SelectSoundMode(sound_mode(token)?),
        Action::Tone { state } => Command::ToneControl(state.is_on()),
        Action::Bass { decibels } => Command::Bass(whole_decibels(*decibels)?),
        Action::Treble { decibels } => Command::Treble(whole_decibels(*decibels)?),
        Action::Subwoofer { index, decibels } => Command::SubwooferLevel {
            index: whole_in_range(*index, SUBWOOFER_INDICES)?,
            level: subwoofer_level(*decibels)?,
        },
        Action::SubwooferMode { state } => Command::SubwooferMode(state.is_on()),
        Action::Dirac { slot } => Command::DiracSlot(match slot {
            SlotOrOff::Off => None,
            SlotOrOff::Slot(number) => Some(whole_in_range(*number, DIRAC_SLOTS)?),
        }),
        Action::Quick { slot } => Command::QuickSelectRecall {
            zone: Zone::Main,
            slot: whole_in_range(*slot, QUICK_SELECT_SLOTS)?,
        },
        Action::Sleep {
            minutes,
            zone: selected,
        } => Command::Sleep {
            zone: zone(*selected),
            minutes: match minutes {
                MinutesOrOff::Off => None,
                MinutesOrOff::Minutes(count) => Some(whole_in_range(*count, SLEEP_MINUTES)?),
            },
        },
        Action::Status
        | Action::Watch { .. }
        | Action::Read(_)
        | Action::Devices
        | Action::Discover { .. }
        | Action::Favourite(_)
        | Action::Queue { .. }
        | Action::Search { .. }
        | Action::Play { .. }
        | Action::Pause
        | Action::Stop
        | Action::Next
        | Action::Previous
        | Action::Repeat { .. }
        | Action::Shuffle { .. } => return Err(usage("not a receiver command")),
    };
    Ok(Request {
        commands: vec![command],
        loud: false,
    })
}

/// The HEOS playback command of a playback action; `None` for every other action.
pub fn playback_command(action: &Action) -> Option<PlaybackCommand> {
    let command = match action {
        Action::Play { item: None } => PlaybackCommand::Play,
        Action::Pause => PlaybackCommand::Pause,
        Action::Stop => PlaybackCommand::Stop,
        Action::Next => PlaybackCommand::Next,
        Action::Previous => PlaybackCommand::Previous,
        Action::Repeat { mode } => PlaybackCommand::SetRepeat(repeat(*mode)),
        Action::Shuffle { state } => PlaybackCommand::SetShuffle(state.is_on()),
        _ => return None,
    };
    Some(command)
}

pub fn queue_command(edit: &QueueEdit) -> QueueCommand {
    match edit {
        QueueEdit::Play { number } => QueueCommand::Play { queue_id: *number },
        QueueEdit::Remove { number } => QueueCommand::Remove { queue_id: *number },
        QueueEdit::Move { number, to } => QueueCommand::Move {
            queue_id: *number,
            to: *to,
        },
        QueueEdit::Clear => QueueCommand::Clear,
        QueueEdit::Save { name } => QueueCommand::Save { name: name.clone() },
    }
}

/// Stations unless the tracks are named, as in the HEOS app.
pub fn history_kind(kind: Option<HistoryArgument>) -> HistoryKind {
    match kind {
        Some(HistoryArgument::Tracks) => HistoryKind::Tracks,
        Some(HistoryArgument::Stations) | None => HistoryKind::Stations,
    }
}

/// A search hit to play: the search is run again, so the CLI keeps nothing between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPlay<'a> {
    pub source: &'a str,
    pub text: &'a str,
    pub criterion: Option<&'a str>,
    pub number: usize,
    pub switch_to_net: bool,
    pub mode: QueueMode,
}

pub fn search_play_target(item: &PlayItem) -> Option<SearchPlay<'_>> {
    let PlayItem::Search {
        source,
        text,
        number,
        criterion,
        switch_to_net,
        next,
        end,
        replace,
    } = item
    else {
        return None;
    };
    let mode = match (*next, *end, *replace) {
        (true, _, _) => QueueMode::PlayNext,
        (_, true, _) => QueueMode::AddToEnd,
        (_, _, true) => QueueMode::ReplaceAndPlay,
        _ => QueueMode::PlayNow,
    };
    Some(SearchPlay {
        source,
        text,
        criterion: criterion.as_deref(),
        number: *number,
        switch_to_net: *switch_to_net,
        mode,
    })
}

/// The library list an item is numbered in, its 1-based number and whether to switch to NET;
/// `None` for a search hit (`search_play_target`).
pub fn play_target(item: &PlayItem) -> Option<(LibrarySection, usize, bool)> {
    let target = match item {
        PlayItem::Favourite {
            number,
            switch_to_net,
        } => (LibrarySection::Favourites, *number, *switch_to_net),
        PlayItem::History {
            kind,
            number,
            switch_to_net,
        } => (
            LibrarySection::History(history_kind(*kind)),
            *number,
            *switch_to_net,
        ),
        PlayItem::Playlist {
            number,
            switch_to_net,
        } => (LibrarySection::Playlists, *number, *switch_to_net),
        PlayItem::Search { .. } => return None,
    };
    Some(target)
}

fn repeat(mode: RepeatArgument) -> Repeat {
    match mode {
        RepeatArgument::Off => Repeat::Off,
        RepeatArgument::All => Repeat::All,
        RepeatArgument::One => Repeat::One,
    }
}

/// Applies the core guard before each send and words its refusal for the command line.
pub fn check_quiet(command: &Command, loud: bool, state: &ReceiverState) -> Result<(), CliError> {
    check_step(command, loud, state).map_err(quiet_refusal)
}

/// Words a refusal of the quiet guard, this one or the core's when the command's turn came.
pub fn quiet_refusal(refusal: QuietRefusal) -> CliError {
    match refusal {
        QuietRefusal::AboveQuiet => usage(format!(
            "volume above {MAXIMUM_QUIET_DECIBELS} dB needs --loud"
        )),
        QuietRefusal::UnknownVolume => usage(format!(
            "the current volume is not known, so a step up could pass {MAXIMUM_QUIET_DECIBELS} dB; add --loud to allow it"
        )),
        QuietRefusal::StepWouldPassQuiet { from_decibels } => usage(format!(
            "a step up from {from_decibels:.1} dB would pass {MAXIMUM_QUIET_DECIBELS} dB; add --loud to allow it"
        )),
    }
}

fn volume(
    target: &str,
    count: Option<u8>,
    loud: bool,
    selected: Zone,
) -> Result<Vec<Command>, CliError> {
    match VolumeSetting::from_words(target, count).map_err(usage)? {
        VolumeSetting::Up(steps) => Ok(steps_of(selected, true, steps)),
        VolumeSetting::Down(steps) => Ok(steps_of(selected, false, steps)),
        VolumeSetting::Decibels(decibels) => {
            let settable = MINIMUM_VOLUME_DECIBELS..=MAXIMUM_SET_DECIBELS;
            let decibels = decibels_in_range(decibels, settable)?;
            check_volume(decibels, loud).map_err(quiet_refusal)?;
            if selected == Zone::Zone2 {
                require_whole_decibels(decibels)?;
            }
            let volume = Volume::from_decibels(decibels).map_err(usage)?;
            Ok(vec![Command::SetVolume {
                zone: selected,
                volume,
            }])
        }
    }
}

fn steps_of(selected: Zone, up: bool, steps: u8) -> Vec<Command> {
    vec![Command::StepVolume { zone: selected, up }; usize::from(steps)]
}

fn source(token: &str) -> Result<Source, CliError> {
    match Source::from_token(&token.to_uppercase()) {
        Source::Known(KnownSource::FollowMainZone) => {
            Err(usage("the main zone cannot follow itself"))
        }
        Source::Unknown(unknown) => Err(usage(format!("unknown source `{unknown}`"))),
        known => Ok(known),
    }
}

fn sound_mode(token: &str) -> Result<SoundMode, CliError> {
    match SoundMode::from_token(&token.to_uppercase()) {
        SoundMode::Unknown(unknown) => Err(usage(format!("unknown sound mode `{unknown}`"))),
        SoundMode::Known(known) if !is_directly_settable(known) => Err(usage(format!(
            "the receiver does not take `{}` as a direct set; pick it in the desktop app",
            known.token()
        ))),
        known => Ok(known),
    }
}

fn subwoofer_level(decibels: f32) -> Result<ChannelLevel, CliError> {
    let settable = -LEVEL_LIMIT_DECIBELS..=LEVEL_LIMIT_DECIBELS;
    ChannelLevel::from_decibels(decibels_in_range(decibels, settable)?).map_err(usage)
}

/// Whole decibels, as the bass and treble knobs take them.
fn whole_decibels(decibels: f32) -> Result<i8, CliError> {
    let settable =
        f32::from(*BASS_TREBLE_DECIBELS.start())..=f32::from(*BASS_TREBLE_DECIBELS.end());
    let decibels = decibels_in_range(decibels, settable)?;
    require_whole_decibels(decibels)?;
    Ok(decibels as i8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arguments::parse;
    use denon_core::{ChannelLevel, KnownSoundMode, KnownSource, SoundMode, Source, Volume, Zone};

    fn requested(arguments: &[&str]) -> Result<Request, CliError> {
        let mut full = vec!["denon"];
        full.extend_from_slice(arguments);
        let cli = parse(full.into_iter().map(Into::into))
            .map_err(|error| CliError::Usage(error.to_string()))?;
        translate(&cli.action)
    }

    fn translated(arguments: &[&str]) -> Result<Vec<Command>, CliError> {
        requested(arguments).map(|request| request.commands)
    }

    fn state_with(zone: Zone, decibels: Option<f32>) -> ReceiverState {
        let volume = decibels.map(|value| Volume::from_decibels(value).unwrap());
        let mut state = ReceiverState::default();
        match zone {
            Zone::Main => state.main.volume = volume,
            Zone::Zone2 => state.zone2.volume = volume,
        }
        state
    }

    fn step_up(zone: Zone) -> Command {
        Command::StepVolume { zone, up: true }
    }

    fn quiet(zone: Zone, decibels: Option<f32>) -> Result<(), CliError> {
        check_quiet(&step_up(zone), false, &state_with(zone, decibels))
    }

    #[test]
    fn quiet_steps_end_at_zero_db() {
        assert!(quiet(Zone::Main, Some(-1.0)).is_ok());
        assert!(quiet(Zone::Main, Some(-0.5)).is_ok());
        assert!(matches!(
            quiet(Zone::Main, Some(0.0)),
            Err(CliError::Usage(_))
        ));
        assert!(quiet(Zone::Zone2, Some(-1.0)).is_ok());
        assert!(matches!(
            quiet(Zone::Zone2, Some(-0.5)),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            quiet(Zone::Zone2, Some(0.0)),
            Err(CliError::Usage(_))
        ));
    }

    #[test]
    fn quiet_step_from_unknown_volume_is_refused() {
        let result = quiet(Zone::Main, None);
        let Err(CliError::Usage(message)) = result else {
            panic!("expected a usage error: {result:?}");
        };
        assert!(message.contains("--loud"), "{message}");
    }

    #[test]
    fn loud_and_downward_steps_are_not_checked() {
        let at_zero = state_with(Zone::Main, Some(0.0));
        assert!(check_quiet(&step_up(Zone::Main), true, &at_zero).is_ok());
        let down = Command::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        assert!(check_quiet(&down, false, &state_with(Zone::Main, None)).is_ok());
    }

    #[test]
    fn a_step_refused_when_its_turn_came_keeps_the_guard_wording() {
        let refusal = QuietRefusal::StepWouldPassQuiet { from_decibels: 0.0 };
        let from_core = CliError::from(denon_core::Error::QuietLimit(refusal));
        assert_eq!(
            from_core.to_string(),
            "a step up from 0.0 dB would pass 0 dB; add --loud to allow it"
        );
    }

    #[test]
    fn refusal_messages_keep_their_exact_wording() {
        let unknown = quiet(Zone::Main, None);
        assert_eq!(
            unknown.unwrap_err().to_string(),
            "the current volume is not known, so a step up could pass 0 dB; add --loud to allow it"
        );
        let passing = quiet(Zone::Main, Some(0.0));
        assert_eq!(
            passing.unwrap_err().to_string(),
            "a step up from 0.0 dB would pass 0 dB; add --loud to allow it"
        );
        let above = translated(&["volume", "10"]);
        assert_eq!(
            above.unwrap_err().to_string(),
            "volume above 0 dB needs --loud"
        );
    }

    #[test]
    fn loud_flag_reaches_the_request() {
        assert!(requested(&["volume", "up", "--loud"]).unwrap().loud);
        assert!(!requested(&["volume", "up"]).unwrap().loud);
    }

    fn search_mode(flags: &[&str]) -> QueueMode {
        let mut arguments = vec!["denon", "play", "search", "tunein", "jazz", "1"];
        arguments.extend_from_slice(flags);
        let cli = crate::arguments::parse(arguments.into_iter().map(Into::into)).expect("parse");
        let Action::Play {
            item: Some(item), ..
        } = cli.action
        else {
            panic!("a play");
        };
        search_play_target(&item).expect("a search").mode
    }

    #[test]
    fn queue_flags_choose_the_add_to_queue_mode() {
        assert_eq!(search_mode(&[]), QueueMode::PlayNow);
        assert_eq!(search_mode(&["--next"]), QueueMode::PlayNext);
        assert_eq!(search_mode(&["--end"]), QueueMode::AddToEnd);
        assert_eq!(search_mode(&["--replace"]), QueueMode::ReplaceAndPlay);
    }

    fn assert_usage(arguments: &[&str]) {
        let result = translated(arguments);
        assert!(
            matches!(result, Err(CliError::Usage(_))),
            "{arguments:?}: {result:?}"
        );
    }

    fn set_volume(decibels: f32) -> Command {
        Command::SetVolume {
            zone: Zone::Main,
            volume: Volume::from_decibels(decibels).unwrap(),
        }
    }

    #[test]
    fn volume_accepts_negative_decibels() {
        assert_eq!(
            translated(&["volume", "-30"]).unwrap(),
            vec![set_volume(-30.0)]
        );
        assert_eq!(
            translated(&["volume", "-30.5"]).unwrap(),
            vec![set_volume(-30.5)]
        );
        assert_usage(&["volume", "-30.25"]);
    }

    #[test]
    fn volume_above_zero_needs_loud() {
        assert_usage(&["volume", "10"]);
        assert_eq!(
            translated(&["volume", "10", "--loud"]).unwrap(),
            vec![set_volume(10.0)]
        );
        assert_eq!(translated(&["volume", "0"]).unwrap(), vec![set_volume(0.0)]);
    }

    #[test]
    fn volume_up_repeats_steps() {
        let step = Command::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        assert_eq!(
            translated(&["volume", "up", "3"]).unwrap(),
            vec![step.clone(); 3]
        );
        assert_eq!(translated(&["volume", "up"]).unwrap(), vec![step]);
        let down = Command::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        assert_eq!(translated(&["volume", "down", "2"]).unwrap(), vec![down; 2]);
    }

    #[test]
    fn volume_step_count_needs_up_or_down() {
        assert_usage(&["volume", "-30", "3"]);
        assert_usage(&["volume", "loud"]);
    }

    #[test]
    fn volume_step_count_of_zero_is_refused() {
        assert_usage(&["volume", "up", "0"]);
        assert_usage(&["volume", "down", "0"]);
    }

    #[test]
    fn zone_two_selects_zone() {
        assert_eq!(
            translated(&["power", "on", "-z", "2"]).unwrap(),
            vec![Command::ZonePower {
                zone: Zone::Zone2,
                on: true
            }]
        );
        assert_eq!(
            translated(&["power", "off"]).unwrap(),
            vec![Command::ZonePower {
                zone: Zone::Main,
                on: false
            }]
        );
    }

    #[test]
    fn source_tokens_are_case_insensitive() {
        assert_eq!(
            translated(&["source", "sat/cbl"]).unwrap(),
            vec![Command::SelectSource {
                zone: Zone::Main,
                source: Source::Known(KnownSource::SatelliteCable)
            }]
        );
        assert_usage(&["source", "source"]);
        assert_usage(&["source", "xyz"]);
    }

    #[test]
    fn sound_mode_tokens_are_case_insensitive() {
        assert_eq!(
            translated(&["sound-mode", "mch stereo"]).unwrap(),
            vec![Command::SelectSoundMode(SoundMode::Known(
                KnownSoundMode::MultiChannelStereo
            ))]
        );
        assert_usage(&["sound-mode", "movie"]);
    }

    /// The receiver ignores these as a set or lands on another mode (`MULTI CH IN` recalls the
    /// variant used last); refused before connecting.
    #[test]
    fn sound_modes_the_receiver_cannot_set_directly_are_refused() {
        assert_usage(&["sound-mode", "multi ch in"]);
        assert_usage(&["sound-mode", "neural:x"]);
        assert_usage(&["sound-mode", "dolby audio-dd"]);
    }

    #[test]
    fn bass_needs_whole_decibels() {
        assert_eq!(
            translated(&["bass", "-6"]).unwrap(),
            vec![Command::Bass(-6)]
        );
        assert_usage(&["bass", "1.5"]);
        assert_usage(&["bass", "nan"]);
    }

    fn assert_refused_naming(arguments: &[&str], range: &str) {
        let result = translated(arguments);
        let Err(CliError::Refused(message)) = result else {
            panic!("{arguments:?}: expected a refusal, got {result:?}");
        };
        assert!(message.contains(range), "{arguments:?}: {message}");
    }

    /// `subwoofer 1 60` said the wire range (exit 2) while `subwoofer 1 40` said the settable
    /// range (exit 1): a number the wire cannot carry is a range error too.
    #[test]
    fn a_level_beyond_the_wire_range_is_refused_with_the_settable_range() {
        assert_refused_naming(&["subwoofer", "1", "60"], "-12..=12");
        assert_refused_naming(&["subwoofer", "1", "-60"], "-12..=12");
        assert_refused_naming(&["bass", "200"], "-6..=6");
        assert_refused_naming(&["treble", "1000"], "-6..=6");
        assert_refused_naming(&["bass", "-200"], "-6..=6");
    }

    /// `subwoofer 1 50.25` named the range while `subwoofer 1 12.25` named the step: whatever else
    /// is wrong with it, a value outside the range is told by the range.
    #[test]
    fn a_value_out_of_range_is_refused_before_its_step_is_checked() {
        assert_refused_naming(&["subwoofer", "1", "12.25"], "-12..=12");
        assert_refused_naming(&["subwoofer", "1", "50.25"], "-12..=12");
        assert_refused_naming(&["subwoofer", "9", "0.25"], "1..=4");
        assert_refused_naming(&["bass", "6.5"], "-6..=6");
        assert_refused_naming(&["treble", "1000.5"], "-6..=6");
        assert_refused_naming(&["volume", "18.25", "--loud"], "-80..=18");
        assert_refused_naming(&["volume", "-80.25"], "-80..=18");
        assert_refused_naming(&["volume", "18.5", "--loud", "-z", "2"], "-80..=18");
        assert_refused_naming(&["volume", "50"], "-80..=18");
    }

    #[test]
    fn a_value_in_range_off_its_step_is_a_usage_error() {
        assert_usage(&["subwoofer", "1", "11.75"]);
        assert_usage(&["bass", "5.5"]);
        assert_usage(&["treble", "-5.5"]);
        assert_usage(&["volume", "17.75", "--loud"]);
        assert_usage(&["volume", "-30.5", "-z", "2"]);
    }

    /// `volume 20 --loud` said 19.5 and `19.5` was then refused at 18.
    #[test]
    fn a_volume_beyond_the_wire_range_is_refused_with_the_settable_range() {
        assert_refused_naming(&["volume", "20", "--loud"], "-80..=18");
        assert_refused_naming(&["volume", "-100"], "-80..=18");
    }

    #[test]
    fn a_number_beyond_the_slot_type_is_refused_with_the_slot_range() {
        assert_refused_naming(&["dirac", "300"], "1..=3");
        assert_refused_naming(&["quick", "300"], "1..=5");
        assert_refused_naming(&["subwoofer", "300", "1"], "1..=4");
        assert_refused_naming(&["sleep", "70000"], "1..=120");
    }

    /// Numbers below zero or too long for the argument's type were usage errors.
    #[test]
    fn a_whole_number_out_of_range_is_refused_however_it_is_written() {
        for number in ["0", "-1", "5000000000", "99999999999999999999"] {
            assert_refused_naming(&["dirac", number], "1..=3");
            assert_refused_naming(&["quick", number], "1..=5");
            assert_refused_naming(&["subwoofer", number, "1"], "1..=4");
            assert_refused_naming(&["sleep", number], "1..=120");
        }
    }

    #[test]
    fn a_value_that_is_not_a_number_stays_a_usage_error() {
        assert_usage(&["volume", "nan", "--loud"]);
        assert_usage(&["subwoofer", "1", "inf"]);
    }

    #[test]
    fn bass_accepts_negative_decibels() {
        assert_eq!(
            translated(&["treble", "-4"]).unwrap(),
            vec![Command::Treble(-4)]
        );
    }

    #[test]
    fn subwoofer_level_uses_the_level_scale() {
        assert_eq!(
            translated(&["subwoofer", "2", "-3.5"]).unwrap(),
            vec![Command::SubwooferLevel {
                index: 2,
                level: ChannelLevel::from_decibels(-3.5).unwrap()
            }]
        );
        assert_usage(&["subwoofer", "1", "0.3"]);
    }

    #[test]
    fn dirac_off_and_slot() {
        assert_eq!(
            translated(&["dirac", "off"]).unwrap(),
            vec![Command::DiracSlot(None)]
        );
        assert_eq!(
            translated(&["dirac", "2"]).unwrap(),
            vec![Command::DiracSlot(Some(2))]
        );
    }

    #[test]
    fn sleep_off_and_minutes() {
        assert_eq!(
            translated(&["sleep", "off"]).unwrap(),
            vec![Command::Sleep {
                zone: Zone::Main,
                minutes: None
            }]
        );
        assert_eq!(
            translated(&["sleep", "30"]).unwrap(),
            vec![Command::Sleep {
                zone: Zone::Main,
                minutes: Some(30)
            }]
        );
    }

    #[test]
    fn quick_recalls_the_slot() {
        assert_eq!(
            translated(&["quick", "3"]).unwrap(),
            vec![Command::QuickSelectRecall {
                zone: Zone::Main,
                slot: 3
            }]
        );
        assert_eq!(
            translated(&["quick", "5"]).unwrap(),
            vec![Command::QuickSelectRecall {
                zone: Zone::Main,
                slot: 5
            }]
        );
    }
}

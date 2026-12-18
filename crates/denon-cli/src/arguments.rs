use std::ffi::OsString;
use std::num::{IntErrorKind, ParseIntError};
use std::path::PathBuf;
use std::str::FromStr;

use clap::{Parser, Subcommand, ValueEnum};

/// `--device` value that selects every configured device.
pub const ALL_DEVICES: &str = "all";

const VOLUME_UP_WORD: &str = "up";
const VOLUME_DOWN_WORD: &str = "down";
const OFF_WORD: &str = "off";

#[derive(Debug, Parser)]
#[command(name = "denon", version = env!("APP_VERSION"), about = "Control Denon receivers")]
pub struct Cli {
    /// Device name from the configuration, or `all`; defaults to the first configured device
    #[arg(short = 'd', long = "device", global = true)]
    pub device: Option<String>,
    /// Print machine-readable JSON instead of text
    #[arg(long, global = true)]
    pub json: bool,
    /// Configuration file; defaults to config.toml next to the executable
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,
    /// Log at debug level
    #[arg(short, long, global = true)]
    pub verbose: bool,
    #[command(subcommand)]
    pub action: Action,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

impl OnOff {
    pub fn is_on(self) -> bool {
        self == Self::On
    }
}

/// HEOS repeat of `repeat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RepeatArgument {
    Off,
    All,
    One,
}

/// Zone selector of `--zone`: `main` (default) or `2`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum ZoneArgument {
    #[default]
    Main,
    #[value(name = "2")]
    Zone2,
}

/// Any whole number, so that the range check and not the parser words the refusal of one out of
/// range. One too long for the type is out of every range and stays so at the type's end.
fn whole_number(text: &str) -> Result<i64, ParseIntError> {
    text.parse()
        .or_else(|error: ParseIntError| match error.kind() {
            IntErrorKind::PosOverflow => Ok(i64::MAX),
            IntErrorKind::NegOverflow => Ok(i64::MIN),
            _ => Err(error),
        })
}

/// Dirac slot number or `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotOrOff {
    Off,
    Slot(i64),
}

impl FromStr for SlotOrOff {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.eq_ignore_ascii_case(OFF_WORD) {
            return Ok(Self::Off);
        }
        whole_number(text)
            .map(Self::Slot)
            .map_err(|_| format!("expected a slot number or `{OFF_WORD}`"))
    }
}

/// Sleep timer minutes or `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinutesOrOff {
    Off,
    Minutes(i64),
}

impl FromStr for MinutesOrOff {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.eq_ignore_ascii_case(OFF_WORD) {
            return Ok(Self::Off);
        }
        whole_number(text)
            .map(Self::Minutes)
            .map_err(|_| format!("expected a number of minutes or `{OFF_WORD}`"))
    }
}

/// What the `volume` subcommand asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VolumeSetting {
    Decibels(f32),
    Up(u8),
    Down(u8),
}

impl VolumeSetting {
    /// `target` is a decibel value, `up` or `down`; `count` only applies to the steps (default 1).
    pub fn from_words(target: &str, count: Option<u8>) -> Result<Self, String> {
        let steps = count.unwrap_or(1);
        let stepping = target.eq_ignore_ascii_case(VOLUME_UP_WORD)
            || target.eq_ignore_ascii_case(VOLUME_DOWN_WORD);
        if stepping && steps == 0 {
            return Err("a step count must be at least 1".to_owned());
        }
        if target.eq_ignore_ascii_case(VOLUME_UP_WORD) {
            return Ok(Self::Up(steps));
        }
        if target.eq_ignore_ascii_case(VOLUME_DOWN_WORD) {
            return Ok(Self::Down(steps));
        }
        if count.is_some() {
            return Err(format!(
                "a step count only follows `{VOLUME_UP_WORD}` or `{VOLUME_DOWN_WORD}`"
            ));
        }
        target
            .parse()
            .map(Self::Decibels)
            .map_err(|_| format!("expected decibels, `{VOLUME_UP_WORD}` or `{VOLUME_DOWN_WORD}`"))
    }
}

#[derive(Debug, Subcommand)]
pub enum Action {
    /// Switch the power of one zone
    Power {
        #[arg(value_enum)]
        state: OnOff,
        #[arg(short = 'z', long, value_enum, default_value_t)]
        zone: ZoneArgument,
    },
    /// Switch the whole receiver on or to standby
    SystemPower {
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Set the volume in dB (main zone in 0.5 dB steps, zone 2 in whole dB), or step it with
    /// `up` / `down` and an optional count
    Volume {
        /// Decibels (for example -30, or -30.5 in the main zone), `up` or `down`
        #[arg(allow_negative_numbers = true)]
        target: String,
        /// Number of steps after `up` / `down`, 1 to 255; defaults to 1
        count: Option<u8>,
        /// Allow a volume above 0 dB
        #[arg(long)]
        loud: bool,
        #[arg(short = 'z', long, value_enum, default_value_t)]
        zone: ZoneArgument,
    },
    /// Mute or unmute a zone
    Mute {
        #[arg(value_enum)]
        state: OnOff,
        #[arg(short = 'z', long, value_enum, default_value_t)]
        zone: ZoneArgument,
    },
    /// Select the input source of the main zone, for example `SAT/CBL`
    Source { token: String },
    /// Select one of the sound modes the receiver takes as a direct set, for example `MCH STEREO`
    SoundMode { token: String },
    /// Switch the tone control on or off
    Tone {
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Set the bass in whole dB
    Bass {
        #[arg(allow_negative_numbers = true)]
        decibels: f32,
    },
    /// Set the treble in whole dB
    Treble {
        #[arg(allow_negative_numbers = true)]
        decibels: f32,
    },
    /// Set the level of one subwoofer relative to its calibration
    Subwoofer {
        #[arg(allow_negative_numbers = true, value_parser = whole_number)]
        index: i64,
        #[arg(allow_negative_numbers = true)]
        decibels: f32,
    },
    /// Switch the subwoofer output in the 2-channel modes
    SubwooferMode {
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Select a Dirac filter slot, or `off`
    Dirac {
        #[arg(allow_negative_numbers = true)]
        slot: SlotOrOff,
    },
    /// Recall a quick select slot
    Quick {
        #[arg(allow_negative_numbers = true, value_parser = whole_number)]
        slot: i64,
    },
    /// Set the sleep timer in minutes, or `off`
    Sleep {
        #[arg(allow_negative_numbers = true)]
        minutes: MinutesOrOff,
        #[arg(short = 'z', long, value_enum, default_value_t)]
        zone: ZoneArgument,
    },
    /// Play the HEOS source (network audio), or an entry of the HEOS library
    Play {
        #[command(subcommand)]
        item: Option<PlayItem>,
    },
    /// Pause the HEOS source; HEOS stops a station instead
    Pause,
    /// Stop the HEOS source
    Stop,
    /// Skip to the next title of the HEOS source (not for a station)
    Next,
    /// Go back to the previous title of the HEOS source (not for a station)
    Previous,
    /// Set the repeat mode of the HEOS source
    Repeat {
        #[arg(value_enum)]
        mode: RepeatArgument,
    },
    /// Switch shuffle of the HEOS source on or off
    Shuffle {
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Show an overview of power, volume, source and signal; `read snapshot` has more
    Status,
    /// Print state changes as they happen
    Watch {
        /// Also print lines the receiver sent that this program does not recognise
        #[arg(long)]
        unrecognised: bool,
    },
    /// Search a HEOS music source by its name, for example `search tunein jazz`
    Search {
        source: String,
        text: String,
        /// The search criterion by name; the source's first one otherwise
        #[arg(long)]
        criterion: Option<String>,
    },
    /// Save the playing station as a HEOS favourite, or remove one
    #[command(subcommand)]
    Favourite(FavouriteAction),
    /// Show the HEOS queue, or play, remove, move, clear or save it
    Queue {
        #[command(subcommand)]
        action: Option<QueueEdit>,
    },
    /// Read-only queries
    #[command(subcommand)]
    Read(ReadAction),
    /// List the configured devices
    Devices,
    /// Find receivers: through HEOS from a known host, or by searching the local network
    Discover { host: Option<String> },
}

#[derive(Debug, Subcommand)]
pub enum ReadAction {
    /// Read a setup page of the receiver. On the older Web Control (HTTPS, such as the
    /// AVR-X3600H) a page type it may not offer can stop its web interface for many minutes, so
    /// such a page is only read after a warning and a yes
    Setup {
        area: String,
        kind: u16,
        /// Read the page without the warning and the question, also when no terminal can answer
        #[arg(long)]
        anyway: bool,
    },
    /// Names and filter details of all Dirac slots
    DiracSlots,
    /// Run read-only AppCommand queries (`Get…` names only)
    AppCommand {
        #[arg(required = true)]
        commands: Vec<String>,
    },
    /// What the receiver is playing
    NowPlaying,
    /// The speaker configuration
    SpeakerMap,
    /// Speaker setup: level, distance and crossover per speaker, tactile transducer
    SpeakerSetup,
    /// A selection of the state and the capabilities; the speaker setup is in `read speaker-setup`
    Snapshot,
    /// The HEOS favourites, numbered for `play favourite`
    Favourites,
    /// The recently played HEOS stations or tracks, numbered for `play history`
    History {
        #[arg(value_enum)]
        kind: Option<HistoryArgument>,
    },
    /// The HEOS playlists, numbered for `play playlist`
    Playlists,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum HistoryArgument {
    Stations,
    Tracks,
}

/// The numbers are those `read favourites`, `read history` and `read playlists` print. Without
/// `--switch-to-net` the main zone must already play the HEOS source.
#[derive(Debug, Subcommand)]
pub enum PlayItem {
    /// Play favourite <NUMBER>
    Favourite {
        number: usize,
        /// Switch the main zone to NET first
        #[arg(long)]
        switch_to_net: bool,
    },
    /// Play entry <NUMBER> of the station history, or of the track history with `tracks`
    #[command(allow_missing_positional = true)]
    History {
        #[arg(value_enum)]
        kind: Option<HistoryArgument>,
        number: usize,
        /// Switch the main zone to NET first
        #[arg(long)]
        switch_to_net: bool,
    },
    /// Play playlist <NUMBER>
    Playlist {
        number: usize,
        /// Switch the main zone to NET first
        #[arg(long)]
        switch_to_net: bool,
    },
    /// Search <SOURCE> for <TEXT> again and play hit <NUMBER>
    Search {
        source: String,
        text: String,
        number: usize,
        /// The search criterion by name; the source's first one otherwise
        #[arg(long)]
        criterion: Option<String>,
        /// Switch the main zone to NET first
        #[arg(long)]
        switch_to_net: bool,
        /// Play it after the current title
        #[arg(long, conflicts_with_all = ["end", "replace"])]
        next: bool,
        /// Add it to the end of the queue
        #[arg(long, conflicts_with = "replace")]
        end: bool,
        /// Replace the queue with it
        #[arg(long)]
        replace: bool,
    },
}

/// The numbers are those `queue` lists; they change after every move or removal.
#[derive(Debug, Subcommand)]
pub enum QueueEdit {
    /// Play entry <NUMBER>
    Play {
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        number: i64,
    },
    /// Remove entry <NUMBER>
    Remove {
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        number: i64,
    },
    /// Move entry <NUMBER> so it becomes entry <TO>
    Move {
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        number: i64,
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        to: i64,
    },
    /// Remove every entry; playback stops
    Clear,
    /// Save the queue as a HEOS playlist named <NAME>
    Save {
        #[arg(value_parser = non_blank)]
        name: String,
    },
}

/// A playlist needs a name the HEOS app can show; the desktop app refuses a blank one too.
fn non_blank(name: &str) -> Result<String, String> {
    if name.trim().is_empty() {
        return Err("the name must not be empty".to_owned());
    }
    Ok(name.to_owned())
}

#[derive(Debug, Subcommand)]
pub enum FavouriteAction {
    /// Save the station playing now as a favourite
    Add,
    /// Remove favourite <NUMBER> of `read favourites`
    Remove { number: usize },
}

impl ReadAction {
    /// Whether the read needs the full synchronisation instead of the quick start: the
    /// snapshot reports values from the whole synchronised state, and now playing follows HEOS
    /// only once the main zone's source is known.
    pub fn needs_full_state(&self) -> bool {
        match self {
            Self::Snapshot | Self::NowPlaying => true,
            Self::Setup { .. }
            | Self::DiracSlots
            | Self::AppCommand { .. }
            | Self::SpeakerMap
            | Self::SpeakerSetup
            | Self::Favourites
            | Self::History { .. }
            | Self::Playlists => false,
        }
    }
}

pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Cli, clap::Error> {
    Cli::try_parse_from(arguments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_of(arguments: &[&str]) -> ReadAction {
        let mut full = vec!["denon", "read"];
        full.extend_from_slice(arguments);
        let action = parse(full.into_iter().map(Into::into)).unwrap().action;
        let Action::Read(read) = action else {
            panic!("expected a read");
        };
        read
    }

    #[test]
    fn help_claims_only_what_was_verified() {
        use clap::CommandFactory;
        let mut command = Cli::command();
        let help = command.render_long_help().to_string();
        assert!(!help.contains("Marantz"), "{help}");
        let status_line = help
            .lines()
            .find(|line| line.trim_start().starts_with("status"))
            .expect("status is listed");
        assert!(status_line.contains("overview"), "{status_line}");
    }

    #[test]
    fn read_setup_takes_anyway_to_skip_the_question() {
        let ReadAction::Setup { anyway, .. } = read_of(&["setup", "audio", "15", "--anyway"])
        else {
            panic!("expected a setup read");
        };
        assert!(anyway);
        let ReadAction::Setup { anyway, .. } = read_of(&["setup", "audio", "15"]) else {
            panic!("expected a setup read");
        };
        assert!(!anyway);
    }

    #[test]
    fn reads_that_need_the_source_or_everything_use_the_full_start() {
        assert!(read_of(&["snapshot"]).needs_full_state());
        assert!(read_of(&["now-playing"]).needs_full_state());
        assert!(!read_of(&["dirac-slots"]).needs_full_state());
        assert!(!read_of(&["speaker-map"]).needs_full_state());
        assert!(!read_of(&["setup", "info", "2"]).needs_full_state());
        assert!(!read_of(&["app-command", "GetAllZoneVolume"]).needs_full_state());
    }
}

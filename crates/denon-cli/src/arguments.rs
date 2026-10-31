use std::ffi::OsString;
use std::path::PathBuf;
use std::str::FromStr;

use clap::{Parser, Subcommand, ValueEnum};

/// `--device` value that selects every configured device.
pub const ALL_DEVICES: &str = "all";

const VOLUME_UP_WORD: &str = "up";
const VOLUME_DOWN_WORD: &str = "down";
const OFF_WORD: &str = "off";

#[derive(Debug, Parser)]
#[command(name = "denon", version, about = "Control Denon receivers")]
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

/// Dirac slot number or `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotOrOff {
    Off,
    Slot(u8),
}

impl FromStr for SlotOrOff {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.eq_ignore_ascii_case(OFF_WORD) {
            return Ok(Self::Off);
        }
        text.parse()
            .map(Self::Slot)
            .map_err(|_| format!("expected a slot number or `{OFF_WORD}`"))
    }
}

/// Sleep timer minutes or `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinutesOrOff {
    Off,
    Minutes(u16),
}

impl FromStr for MinutesOrOff {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.eq_ignore_ascii_case(OFF_WORD) {
            return Ok(Self::Off);
        }
        text.parse()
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
    /// Set the volume in dB, or step it with `up` / `down` and an optional count
    Volume {
        /// Decibels (for example -30 or -30.5), `up` or `down`
        #[arg(allow_negative_numbers = true)]
        target: String,
        /// Number of steps after `up` / `down`; defaults to 1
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
        index: u8,
        #[arg(allow_negative_numbers = true)]
        decibels: f32,
    },
    /// Switch the subwoofer output in the 2-channel modes
    SubwooferMode {
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Select a Dirac filter slot, or `off`
    Dirac { slot: SlotOrOff },
    /// Recall a quick select slot
    Quick { slot: u8 },
    /// Set the sleep timer in minutes, or `off`
    Sleep {
        minutes: MinutesOrOff,
        #[arg(short = 'z', long, value_enum, default_value_t)]
        zone: ZoneArgument,
    },
    /// Play the HEOS source (network audio)
    Play,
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
    /// Show an overview of power, volume, source and signal; `read snapshot` has everything
    Status,
    /// Print state changes as they happen
    Watch {
        /// Also print lines the receiver sent that this program does not recognise
        #[arg(long)]
        unrecognised: bool,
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
    /// Read a setup page of the receiver
    Setup { area: String, kind: u16 },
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
    /// Complete state and capabilities
    Snapshot,
}

impl ReadAction {
    /// Whether the read needs the full synchronisation instead of the quick start: the
    /// snapshot reports everything, and now playing follows HEOS only once the main zone's
    /// source is known.
    pub fn needs_full_state(&self) -> bool {
        match self {
            Self::Snapshot | Self::NowPlaying => true,
            Self::Setup { .. }
            | Self::DiracSlots
            | Self::AppCommand { .. }
            | Self::SpeakerMap
            | Self::SpeakerSetup => false,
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
    fn reads_that_need_the_source_or_everything_use_the_full_start() {
        assert!(read_of(&["snapshot"]).needs_full_state());
        assert!(read_of(&["now-playing"]).needs_full_state());
        assert!(!read_of(&["dirac-slots"]).needs_full_state());
        assert!(!read_of(&["speaker-map"]).needs_full_state());
        assert!(!read_of(&["setup", "info", "2"]).needs_full_state());
        assert!(!read_of(&["app-command", "GetAllZoneVolume"]).needs_full_state());
    }
}

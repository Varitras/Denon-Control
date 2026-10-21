use std::ffi::OsString;
use std::path::PathBuf;
use std::str::FromStr;

use clap::{Parser, Subcommand, ValueEnum};

/// `--device` value that selects every configured device.
pub const ALL_DEVICES: &str = "all";

/// Number of quick select slots on the receiver.
const QUICK_SELECT_SLOTS: i64 = 4;
/// Number of subwoofer outputs addressable by the protocol.
const SUBWOOFER_COUNT: i64 = 4;
const VOLUME_UP_WORD: &str = "up";
const VOLUME_DOWN_WORD: &str = "down";
const OFF_WORD: &str = "off";

#[derive(Debug, Parser)]
#[command(name = "denon", version, about = "Control Denon and Marantz receivers")]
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
    /// Select the sound mode, for example `MULTI CH IN`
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
        #[arg(value_parser = clap::value_parser!(u8).range(1..=SUBWOOFER_COUNT))]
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
    Quick {
        #[arg(value_parser = clap::value_parser!(u8).range(1..=QUICK_SELECT_SLOTS))]
        slot: u8,
    },
    /// Set the sleep timer in minutes, or `off`
    Sleep {
        minutes: MinutesOrOff,
        #[arg(short = 'z', long, value_enum, default_value_t)]
        zone: ZoneArgument,
    },
    /// Show the complete receiver state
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
    /// Find receivers through HEOS, starting from a known host
    Discover { host: String },
}

#[derive(Debug, Subcommand)]
pub enum ReadAction {
    /// Read a setup page of the receiver
    Setup { area: String, kind: u16 },
    /// Names and filter details of all Dirac slots
    DiracSlots,
    /// Run read-only AppCommand queries
    AppCommand {
        #[arg(required = true)]
        commands: Vec<String>,
    },
    /// What the receiver is playing
    NowPlaying,
    /// The speaker configuration
    SpeakerMap,
    /// Complete state and capabilities
    Snapshot,
}

/// How much of the receiver state a run has to learn before it acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Command,
    Read {
        needs_full_state: bool,
    },
    /// Needs no receiver connection from the configuration (device list, HEOS discovery).
    Offline,
}

impl Action {
    pub fn kind(&self) -> ActionKind {
        match self {
            Self::Status | Self::Watch { .. } | Self::Read(ReadAction::Snapshot) => {
                ActionKind::Read {
                    needs_full_state: true,
                }
            }
            Self::Read(_) => ActionKind::Read {
                needs_full_state: false,
            },
            Self::Devices | Self::Discover { .. } => ActionKind::Offline,
            _ => ActionKind::Command,
        }
    }
}

pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Cli, clap::Error> {
    Cli::try_parse_from(arguments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(arguments: &[&str]) -> ActionKind {
        let mut full = vec!["denon"];
        full.extend_from_slice(arguments);
        parse(full.into_iter().map(Into::into))
            .unwrap()
            .action
            .kind()
    }

    #[test]
    fn action_kinds_decide_how_much_state_is_needed() {
        assert_eq!(kind_of(&["volume", "-30"]), ActionKind::Command);
        assert_eq!(
            kind_of(&["status"]),
            ActionKind::Read {
                needs_full_state: true
            }
        );
        assert_eq!(
            kind_of(&["read", "snapshot"]),
            ActionKind::Read {
                needs_full_state: true
            }
        );
        assert_eq!(
            kind_of(&["read", "now-playing"]),
            ActionKind::Read {
                needs_full_state: false
            }
        );
        assert_eq!(kind_of(&["devices"]), ActionKind::Offline);
        assert_eq!(kind_of(&["discover", "192.0.2.10"]), ActionKind::Offline);
    }
}

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// `--device` value that selects every configured device.
pub const ALL_DEVICES: &str = "all";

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

#[derive(Debug, Subcommand)]
pub enum Action {
    /// List the configured devices
    Devices,
}

pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Cli, clap::Error> {
    Cli::try_parse_from(arguments)
}

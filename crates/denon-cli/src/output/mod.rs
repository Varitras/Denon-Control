//! What the commands print: one file per report family, each mapping core types to a
//! serialisable report and rendering it as text or JSON.

mod command;
mod device_detail;
mod devices;
mod dirac;
mod discovery;
mod layout;
mod media;
mod players;
mod printable;
mod snapshot;
mod sound_detail;
mod speaker;
mod speaker_setup;
mod status;
mod watch;
mod xml;
mod zone2_setting;

pub use command::{CommandResult, describe, write_command_results};
pub use devices::{DeviceLine, DevicesReport};
pub use dirac::write_dirac_slots;
pub use discovery::{FoundReceiverReport, write_found_receivers};
pub use layout::write_json;
pub use media::{NowPlayingReport, write_now_playing, write_playback_result};
pub use players::{PlayerReport, write_players};
pub use printable::Printable;
pub use snapshot::SnapshotReport;
pub use speaker::{SpeakerMapReport, write_speaker_map};
pub use speaker_setup::write_speaker_setup;
pub use status::{SignalReport, StatusReport, ZoneReport, write_status};
pub use watch::{WatchLine, describe_event};
pub use xml::{XmlReport, write_xml_tree, write_xml_trees};

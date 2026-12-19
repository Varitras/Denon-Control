//! What the commands print: one file per report family, each mapping core types to a
//! serialisable report and rendering it as text or JSON.

mod browse;
mod command;
mod device_detail;
mod devices;
mod dirac;
mod discovery;
mod layout;
mod library;
mod media;
mod players;
mod printable;
mod queue;
mod receiver_names;
mod setup_value;
mod snapshot;
mod sound_detail;
mod speaker;
mod speaker_setup;
mod status;
mod watch;
mod xml;
mod zone2_setting;

pub use browse::write_browse_page;
pub use command::{CommandResult, describe, write_command_results};
pub use devices::{DeviceLine, DevicesReport};
pub use dirac::write_dirac_slots;
pub use discovery::{FoundReceiverReport, write_found_receivers};
pub use layout::write_json;
pub use library::{write_library_page, write_library_result};
pub use media::{NowPlayingReport, write_now_playing, write_playback_result};
pub use players::{PlayerReport, write_players};
pub use printable::Printable;
pub use queue::{write_queue, write_queue_result};
pub use snapshot::SnapshotReport;
pub use speaker::{SpeakerMapReport, write_speaker_map};
pub use speaker_setup::write_speaker_setup;
pub use status::{SignalReport, StatusReport, ZoneReport, write_status};
pub use watch::{WatchLine, describe_event};
pub use xml::{XmlReport, write_xml_tree, write_xml_trees};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use denon_core::{DiracSlot, FoundReceiver, HeosPlayer, XmlElement};

    use super::*;

    /// A line break from the receiver would start a line of its own.
    const INJECTED: &str = "NAME\nINJECTED";

    fn starts_no_line(written: Vec<u8>) {
        let text = String::from_utf8(written).unwrap();
        assert!(
            !text.lines().any(|line| line.starts_with("INJECTED")),
            "{text:?}"
        );
    }

    /// Every text writer that prints a value from the receiver keeps
    /// it on its line.
    #[test]
    fn values_from_the_receiver_stay_on_their_line() {
        let mut written = Vec::new();
        let receiver = FoundReceiver {
            name: "Den".to_owned(),
            model: INJECTED.to_owned(),
            host: "192.0.2.10".to_owned(),
            mac: None,
        };
        write_found_receivers(&mut written, &[receiver], false).unwrap();
        starts_no_line(written);

        let mut written = Vec::new();
        let player = HeosPlayer {
            pid: 1,
            name: INJECTED.to_owned(),
            model: INJECTED.to_owned(),
            ip: INJECTED.to_owned(),
            version: INJECTED.to_owned(),
        };
        write_players(&mut written, &[player], false).unwrap();
        starts_no_line(written);

        let mut written = Vec::new();
        let slot = DiracSlot {
            index: 1,
            name: INJECTED.to_owned(),
            filter_type: INJECTED.to_owned(),
            gains_delays: Vec::new(),
        };
        write_dirac_slots(&mut written, &[slot], false).unwrap();
        starts_no_line(written);

        let mut written = Vec::new();
        let element = XmlElement {
            name: "Entry".to_owned(),
            attributes: BTreeMap::from([("name".to_owned(), INJECTED.to_owned())]),
            text: Some(INJECTED.to_owned()),
            children: Vec::new(),
        };
        write_xml_tree(&mut written, &element, false).unwrap();
        starts_no_line(written);
    }
}

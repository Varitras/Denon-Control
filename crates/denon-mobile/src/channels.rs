//! Which channels arrive and which speakers play, from the receiver's two channel grids.

use denon_core::{ChannelCell, ChannelPresence, SpeakerMap};

use crate::types::{Reading, SpeakerView};
use crate::view::is_placeholder;

const LFE_CHANNEL: &str = "LFE";
const SUBWOOFER: &str = "SW";
/// Everything else on the grids, apart from the bass, is above the listener.
const EAR_LEVEL: [&str; 11] = [
    "FL", "FR", "C", "SL", "SR", "SBL", "SBR", "SB", "FWL", "FWR", "EXT",
];
/// Speakers above that can stand for a channel under another name. The receiver shows one speaker
/// per place, and the signal knows only the first name of each.
const HEIGHT_PLACES: [(&str, [&str; 2]); 4] = [
    ("FHL", ["TFL", "FDL"]),
    ("FHR", ["TFR", "FDR"]),
    ("SHL", ["TML", "SDL"]),
    ("SHR", ["TMR", "SDR"]),
];
const LAYOUT_SEPARATOR: char = '/';
const NOTHING_IN_LAYOUT: &str = " /";
const LFE_MARK: char = '.';

fn is_active(cell: &&ChannelCell) -> bool {
    cell.presence == ChannelPresence::Active
}

fn active_labels(cells: &[ChannelCell]) -> Vec<&'static str> {
    cells.iter().filter(is_active).map(|c| c.label).collect()
}

fn counted(ear_level: usize, bass: usize, above: usize) -> Reading {
    if ear_level + bass + above == 0 {
        return Reading::NoSignal;
    }
    if above == 0 {
        return Reading::value(format!("{ear_level}.{bass}"));
    }
    Reading::value(format!("{ear_level}.{bass}.{above}"))
}

fn count(cells: &[ChannelCell]) -> Reading {
    let labels = active_labels(cells);
    let counts = |wanted: fn(&str) -> bool| labels.iter().filter(|label| wanted(label)).count();
    let is_bass = |label: &str| label == LFE_CHANNEL || label == SUBWOOFER;
    let ear_level = counts(|label| EAR_LEVEL.contains(&label));
    let bass = counts(is_bass);
    counted(ear_level, bass, labels.len() - ear_level - bass)
}

/// The arriving channels as the receiver writes them; without a signal it sends ` / /.0`.
pub(crate) fn layout_reading(layout: Option<&str>) -> Reading {
    let tells_nothing =
        |layout: &str| is_placeholder(layout) || layout.starts_with(NOTHING_IN_LAYOUT);
    match layout {
        None => Reading::Unknown,
        Some(layout) if tells_nothing(layout) => Reading::NoSignal,
        Some(layout) => Reading::value(layout),
    }
}

/// `3/2/.1` as `5.1`. `None` for any other form.
fn count_layout(layout: &str) -> Option<Reading> {
    if layout_reading(Some(layout)) == Reading::NoSignal {
        return Some(Reading::NoSignal);
    }
    let mut parts = layout.split(LAYOUT_SEPARATOR);
    let front: usize = parts.next()?.parse().ok()?;
    let surround: usize = parts.next()?.parse().ok()?;
    let bass: usize = parts.next()?.strip_prefix(LFE_MARK)?.parse().ok()?;
    parts
        .next()
        .is_none()
        .then(|| counted(front + surround, bass, 0))
}

/// The arriving channels. The layout stands in on models without the grids, and while the
/// X3800H leaves its grid empty although it plays, as it does with network music (recorded
/// 2026-12-19 and 2026-12-26).
pub(crate) fn channels_in(
    map: Option<&SpeakerMap>,
    layout: Option<&str>,
    has_sound: bool,
) -> Reading {
    let counted = map.map(|map| count(&map.input_signal));
    let of_layout = || layout.and_then(count_layout);
    match counted {
        None => of_layout().unwrap_or(Reading::Unknown),
        Some(Reading::NoSignal) if has_sound => of_layout().unwrap_or(Reading::NoSignal),
        Some(counted) => counted,
    }
}

pub(crate) fn channels_out(map: Option<&SpeakerMap>) -> Reading {
    map.map_or(Reading::Unknown, |map| count(&map.active_speakers))
}

/// Whether the arriving channel `channel` belongs to the speaker `speaker`.
fn is_for(channel: &str, speaker: &str) -> bool {
    let stands_above = HEIGHT_PLACES
        .iter()
        .any(|(place, others)| *place == channel && others.contains(&speaker));
    let shares_back = match channel {
        "SB" => matches!(speaker, "SBL" | "SBR"),
        "SBL" | "SBR" => speaker == "SB",
        _ => false,
    };
    let is_bass = channel == LFE_CHANNEL && speaker == SUBWOOFER;
    channel == speaker || stands_above || shares_back || is_bass
}

/// The speakers of the setup, then the arriving channels that have none.
pub(crate) fn speakers(map: Option<&SpeakerMap>) -> Vec<SpeakerView> {
    let Some(map) = map else {
        return Vec::new();
    };
    let arriving = active_labels(&map.input_signal);
    let present = map.active_speakers.iter().map(|cell| SpeakerView {
        label: cell.label.to_owned(),
        plays: is_active(&cell),
        present: true,
    });
    let has_speaker = |channel: &str| {
        let mut speakers = map.active_speakers.iter();
        speakers.any(|cell| is_for(channel, cell.label))
    };
    let without_speaker = arriving.iter().filter(|channel| !has_speaker(channel));
    let absent = without_speaker.map(|channel| SpeakerView {
        label: (*channel).to_owned(),
        plays: false,
        present: false,
    });
    present.chain(absent).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(active: &[&'static str], idle: &[&'static str]) -> Vec<ChannelCell> {
        let cell = |label: &&'static str, presence| ChannelCell {
            label,
            index: 0,
            row: 0,
            column: 0,
            presence,
        };
        let active = active.iter().map(|l| cell(l, ChannelPresence::Active));
        let idle = idle.iter().map(|l| cell(l, ChannelPresence::Inactive));
        active.chain(idle).collect()
    }

    fn map(input: Vec<ChannelCell>, speakers: Vec<ChannelCell>) -> SpeakerMap {
        SpeakerMap {
            input_signal: input,
            active_speakers: speakers,
            skipped_entries: 0,
        }
    }

    const FIVE_ONE: [&str; 6] = ["FL", "FR", "C", "LFE", "SL", "SR"];

    #[test]
    fn heights_are_counted_behind_the_subwoofer() {
        let speakers = [
            "FL", "FR", "C", "SW", "SL", "SR", "TFL", "TFR", "TRL", "TRR",
        ];
        let map = map(cells(&FIVE_ONE, &["FHL"]), cells(&speakers, &["SBL"]));
        assert_eq!(channels_in(Some(&map), None, true), Reading::value("5.1"));
        assert_eq!(channels_out(Some(&map)), Reading::value("5.1.4"));
    }

    #[test]
    fn stereo_has_no_subwoofer_channel() {
        let map = map(
            cells(&["FL", "FR"], &["LFE"]),
            cells(&["FL", "FR", "SW"], &[]),
        );
        assert_eq!(channels_in(Some(&map), None, true), Reading::value("2.0"));
        assert_eq!(channels_out(Some(&map)), Reading::value("2.1"));
    }

    #[test]
    fn a_grid_without_an_active_channel_is_no_signal_and_no_grid_is_unknown() {
        let silent = map(cells(&[], &["FL"]), cells(&[], &["FL"]));
        assert_eq!(
            channels_in(Some(&silent), Some("3/2/.1"), false),
            Reading::NoSignal
        );
        assert_eq!(channels_out(Some(&silent)), Reading::NoSignal);
        assert_eq!(channels_in(None, None, true), Reading::Unknown);
        assert_eq!(channels_out(None), Reading::Unknown);
    }

    #[test]
    fn without_grids_the_layout_is_counted() {
        for (layout, wanted) in [
            ("3/2/.1", Reading::value("5.1")),
            ("2/0/.0", Reading::value("2.0")),
            ("0/0/.0", Reading::NoSignal),
            ("---", Reading::NoSignal),
            (" / /.0", Reading::NoSignal),
            ("3/2/2/.1", Reading::Unknown),
        ] {
            assert_eq!(channels_in(None, Some(layout), true), wanted, "{layout}");
        }
    }

    #[test]
    fn a_channel_finds_its_speaker_under_another_name() {
        let input = cells(&["FL", "LFE", "FHL", "SBL"], &[]);
        let speakers = cells(&["FL", "SW", "TFL"], &["SB", "SL"]);
        let plan = super::speakers(Some(&map(input, speakers)));
        let part = |label: &str| {
            let place = plan.iter().find(|place| place.label == label).unwrap();
            (place.plays, place.present)
        };
        assert_eq!(part("SW"), (true, true));
        assert_eq!(part("TFL"), (true, true));
        assert_eq!(part("SB"), (false, true));
        assert_eq!(part("SL"), (false, true));
        assert_eq!(plan.len(), 5, "no channel is listed twice: {plan:?}");
    }

    #[test]
    fn a_channel_without_a_speaker_is_listed_as_absent() {
        let plan = super::speakers(Some(&map(cells(&["FL", "SL"], &[]), cells(&["FL"], &[]))));
        let absent = SpeakerView {
            label: "SL".to_owned(),
            plays: false,
            present: false,
        };
        assert_eq!(plan.last(), Some(&absent));
    }
}

//! Which channels arrive and which speakers play, from the receiver's two channel grids.

use denon_core::{ChannelCell, ChannelPresence, SpeakerMap};

use crate::types::{GridCellView, Reading};
use crate::view::is_placeholder;

const LFE_CHANNEL: &str = "LFE";
const SUBWOOFER: &str = "SW";
/// Everything else on the grids, apart from the bass, is above the listener.
const EAR_LEVEL: [&str; 11] = [
    "FL", "FR", "C", "SL", "SR", "SBL", "SBR", "SB", "FWL", "FWR", "EXT",
];
/// As wide are both grids of the info screen.
const GRID_COLUMNS: u8 = 5;
const LAYOUT_SEPARATOR: char = '/';
const NOTHING_IN_LAYOUT: &str = " /";
const STEREO_LAYOUT: &str = "2/0/.0";
const STEREO_CHANNELS: [&str; 2] = ["FL", "FR"];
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

/// The grid of arriving channels. Where the receiver marks none although it plays stereo, as with
/// network music, both front channels are the ones that arrive.
pub(crate) fn arriving(
    map: &SpeakerMap,
    layout: Option<&str>,
    has_sound: bool,
) -> Vec<GridCellView> {
    let mut arriving = grid(&map.input_signal);
    let names_none = !arriving.iter().any(|cell| cell.is_active);
    if names_none && has_sound && layout == Some(STEREO_LAYOUT) {
        for cell in &mut arriving {
            cell.is_active = STEREO_CHANNELS.contains(&cell.label.as_str());
        }
    }
    arriving
}

/// The cells as the info screen lays them out, line by line.
pub(crate) fn grid(cells: &[ChannelCell]) -> Vec<GridCellView> {
    let mut grid: Vec<GridCellView> = cells
        .iter()
        .filter(|cell| cell.column < GRID_COLUMNS)
        .map(|cell| GridCellView {
            label: cell.label.to_owned(),
            row: cell.row,
            column: cell.column,
            is_active: is_active(&cell),
        })
        .collect();
    grid.sort_by_key(|cell| (cell.row, cell.column));
    grid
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
    fn a_grid_keeps_the_places_of_the_info_screen() {
        let cell = |label, row, column, presence| ChannelCell {
            label,
            index: 0,
            row,
            column,
            presence,
        };
        let cells = [
            cell("SL", 2, 1, ChannelPresence::Inactive),
            cell("FR", 1, 3, ChannelPresence::Active),
            cell("FL", 1, 1, ChannelPresence::Active),
            cell("X", 1, GRID_COLUMNS, ChannelPresence::Active),
        ];
        let shown: Vec<_> = grid(&cells)
            .into_iter()
            .map(|cell| (cell.label, cell.row, cell.column, cell.is_active))
            .collect();
        let wanted = [
            ("FL".to_owned(), 1, 1, true),
            ("FR".to_owned(), 1, 3, true),
            ("SL".to_owned(), 2, 1, false),
        ];
        assert_eq!(shown, wanted);
    }
}

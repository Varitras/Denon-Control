//! The receiver's info screen ("input signal" / "active speakers"): a grid of channel boxes,
//! read from Web Control `/ajax/info/get_config?type=2`.

use std::collections::BTreeMap;

use crate::error::ProtocolError;
use crate::xml_tree::{XmlElement, parse_xml_tree};

/// Columns of both grids; cells are laid out row by row.
const GRID_COLUMNS: u8 = 5;
const INPUT_SIGNAL_ELEMENT: &str = "InputSignal";
const ACTIVE_SPEAKER_ELEMENT: &str = "ActiveSpeaker";
const LIST_ELEMENT: &str = "List";
const SPEAKER_ELEMENT: &str = "Speaker";
const INDEX_ATTRIBUTE: &str = "index";
const NOT_SHOWN: &str = "0";
const PRESENT: &str = "1";
const ACTIVE: &str = "2";
/// On the active-speaker grid every index from front height on is a height or top speaker.
const FIRST_HEIGHT_INDEX: u8 = 12;

/// One grid position: the device index and label of each channel that can be shown there, in
/// the receiver's order; empty for an empty cell (index 99 in Web Control).
type GridCell = &'static [(u8, &'static str)];

/// Input-signal grid `ke` of the receiver's Web Control app (`/assets/index.js`).
const INPUT_SIGNAL_GRID: [GridCell; 19] = [
    &[(12, "FHL")],
    &[(3, "LFE")],
    &[(30, "CH")],
    &[(35, "EXT")],
    &[(13, "FHR")],
    &[(10, "FWL")],
    &[(0, "FL")],
    &[(2, "C")],
    &[(1, "FR")],
    &[(11, "FWR")],
    &[(24, "SHL")],
    &[(5, "SL")],
    &[(31, "TS")],
    &[(6, "SR")],
    &[(25, "SHR")],
    &[],
    &[(7, "SBL")],
    &[(9, "SB")],
    &[(8, "SBR")],
];

/// Active-speaker grid `Ke` of the receiver's Web Control app (`/assets/index.js`). Before laying
/// it out in five columns the app merges each group of three height alternatives (front height,
/// top front, front Dolby and their side and rear peers) into one cell showing the first one the
/// receiver reports; this table holds the merged layout.
const ACTIVE_SPEAKER_GRID: [GridCell; 20] = [
    &[(12, "FHL"), (16, "TFL"), (14, "FDL")],
    &[(3, "SW")],
    &[(30, "CH")],
    &[],
    &[(13, "FHR"), (17, "TFR"), (15, "FDR")],
    &[(10, "FWL")],
    &[(0, "FL")],
    &[(2, "C")],
    &[(1, "FR")],
    &[(11, "FWR")],
    &[(24, "SHL"), (18, "TML"), (20, "SDL")],
    &[(5, "SL")],
    &[(31, "TS")],
    &[(6, "SR")],
    &[(25, "SHR"), (19, "TMR"), (21, "SDR")],
    &[(26, "RHL"), (22, "TRL"), (28, "BDL")],
    &[(7, "SBL")],
    &[(9, "SB")],
    &[(8, "SBR")],
    &[(27, "RHR"), (23, "TRR"), (29, "BDR")],
];

/// How the info screen draws a channel box: red when active, grey when present but idle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelPresence {
    Active,
    Inactive,
}

/// One channel box of the info screen; `row` and `column` count from 0 at the top left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelCell {
    pub label: &'static str,
    /// The channel's index in the info page.
    pub index: u8,
    pub row: u8,
    pub column: u8,
    pub presence: ChannelPresence,
}

/// The two grids of the info screen, each in grid order; channels the receiver does not show
/// have no cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerMap {
    pub input_signal: Vec<ChannelCell>,
    pub active_speakers: Vec<ChannelCell>,
    /// Entries left out because their index is not on the grid, their value is unknown or
    /// they repeat an index; a firmware with more channels shows up here, not as a guess.
    pub skipped_entries: usize,
}

impl SpeakerMap {
    /// Whether the receiver is set up with a speaker above ear height.
    pub fn has_height_speakers(&self) -> bool {
        self.active_speakers
            .iter()
            .any(|cell| cell.index >= FIRST_HEIGHT_INDEX)
    }
}

pub fn parse_speaker_map(info_xml: &str) -> Result<SpeakerMap, ProtocolError> {
    let root = parse_xml_tree(info_xml)?;
    let mut skipped_entries = 0;
    let input_signal = decode_grid(
        speaker_list(&root, INPUT_SIGNAL_ELEMENT)?,
        &INPUT_SIGNAL_GRID,
        &mut skipped_entries,
    );
    let active_speakers = decode_grid(
        speaker_list(&root, ACTIVE_SPEAKER_ELEMENT)?,
        &ACTIVE_SPEAKER_GRID,
        &mut skipped_entries,
    );
    Ok(SpeakerMap {
        input_signal,
        active_speakers,
        skipped_entries,
    })
}

fn speaker_list<'tree>(
    root: &'tree XmlElement,
    section: &str,
) -> Result<&'tree XmlElement, ProtocolError> {
    root.child(section)
        .and_then(|element| element.child(LIST_ELEMENT))
        .ok_or_else(|| ProtocolError::Malformed {
            reason: format!("info page lacks the {section} list"),
        })
}

fn decode_grid(
    list: &XmlElement,
    grid: &[GridCell],
    skipped_entries: &mut usize,
) -> Vec<ChannelCell> {
    let mut presence_by_index: BTreeMap<u8, Option<ChannelPresence>> = BTreeMap::new();
    for speaker in list
        .children
        .iter()
        .filter(|child| child.name == SPEAKER_ELEMENT)
    {
        let Some((index, presence)) = decode_entry(speaker, grid) else {
            *skipped_entries += 1;
            continue;
        };
        if presence_by_index.contains_key(&index) {
            *skipped_entries += 1;
            continue;
        }
        presence_by_index.insert(index, presence);
    }
    (0_u8..)
        .zip(grid)
        .filter_map(|(position, alternatives)| {
            let (index, label, presence) = alternatives.iter().find_map(|(index, label)| {
                let presence = (*presence_by_index.get(index)?)?;
                Some((*index, *label, presence))
            })?;
            Some(ChannelCell {
                label,
                index,
                row: position / GRID_COLUMNS,
                column: position % GRID_COLUMNS,
                presence,
            })
        })
        .collect()
}

/// `None` when the entry cannot be placed; `Some((index, None))` for a channel not shown.
fn decode_entry(speaker: &XmlElement, grid: &[GridCell]) -> Option<(u8, Option<ChannelPresence>)> {
    let index: u8 = speaker.attributes.get(INDEX_ATTRIBUTE)?.parse().ok()?;
    let on_grid = grid
        .iter()
        .copied()
        .flatten()
        .any(|(known, _)| *known == index);
    if !on_grid {
        return None;
    }
    let presence = match speaker.text.as_deref()? {
        NOT_SHOWN => None,
        PRESENT => Some(ChannelPresence::Inactive),
        ACTIVE => Some(ChannelPresence::Active),
        _ => return None,
    };
    Some((index, presence))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn indices(grid: &[GridCell]) -> Vec<u8> {
        grid.iter()
            .copied()
            .flatten()
            .map(|(index, _)| *index)
            .collect()
    }

    #[test]
    fn grids_name_each_index_once() {
        for grid in [&INPUT_SIGNAL_GRID[..], &ACTIVE_SPEAKER_GRID[..]] {
            let indices = indices(grid);
            let unique: HashSet<&u8> = indices.iter().collect();
            assert_eq!(unique.len(), indices.len(), "{indices:?}");
        }
    }

    #[test]
    fn empty_cells_keep_their_grid_position() {
        let page = "<Audio><InputSignal><List><Speaker index=\"7\">2</Speaker></List>\
                    </InputSignal><ActiveSpeaker><List><Speaker index=\"13\">1</Speaker>\
                    </List></ActiveSpeaker></Audio>";
        let map = parse_speaker_map(page).expect("decodes");
        let back_left = &map.input_signal[0];
        assert_eq!(
            (back_left.label, back_left.row, back_left.column),
            ("SBL", 3, 1)
        );
        let height_right = &map.active_speakers[0];
        assert_eq!(
            (height_right.label, height_right.row, height_right.column),
            ("FHR", 0, 4)
        );
        assert_eq!(height_right.presence, ChannelPresence::Inactive);
    }
}

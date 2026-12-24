//! The receiver's info screen ("input signal" / "active speakers"): a grid of channel boxes, told
//! by the Telnet digits `OPINFINS` and `OPINFASP` and by Web Control
//! `/ajax/info/get_config?type=2`.

use std::collections::BTreeMap;

use crate::Capabilities;
use crate::error::ProtocolError;
use crate::menu_mask::COMPARED_MODELS;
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

/// The indices of the digits in `OPINFINS`: the order in which the info page lists its entries.
/// Compared on the X3800H: five recordings hold both, the channel layout (`SSINFAISFOR`) fits up to
/// the back speakers and an Auro-3D signal up to the top. Wide channels were never active.
const INPUT_SIGNAL_DIGITS: [u8; 18] = [
    0, 1, 2, 3, 5, 6, 7, 8, 9, 12, 13, 10, 11, 35, 30, 24, 25, 31,
];
/// The same for `OPINFASP`; on the X3600H the digits fit its speaker configuration.
const ACTIVE_SPEAKER_DIGITS: [u8; 31] = [
    0, 1, 2, 3, 5, 6, 7, 8, 9, 12, 13, 10, 11, 24, 25, 26, 27, 14, 15, 20, 21, 28, 29, 16, 17, 18,
    19, 22, 23, 31, 30,
];
const INPUT_SIGNAL_LENGTH: usize = 20;
const ACTIVE_SPEAKER_LENGTH: usize = 32;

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

/// Whether the digits of this model were compared with its speakers.
pub fn tells_speaker_digits(capabilities: Option<&Capabilities>) -> bool {
    capabilities.is_some_and(|capabilities| COMPARED_MODELS.contains(&capabilities.model.as_str()))
}

/// The grids from the digits of `OPINFINS` and `OPINFASP`; `None` for digits of an unknown shape.
pub fn speaker_map_from_digits(input_signal: &str, active_speakers: &str) -> Option<SpeakerMap> {
    let input = presence_by_index(input_signal, &INPUT_SIGNAL_DIGITS, INPUT_SIGNAL_LENGTH)?;
    let active = presence_by_index(
        active_speakers,
        &ACTIVE_SPEAKER_DIGITS,
        ACTIVE_SPEAKER_LENGTH,
    )?;
    Some(SpeakerMap {
        input_signal: lay_out(&input, &INPUT_SIGNAL_GRID),
        active_speakers: lay_out(&active, &ACTIVE_SPEAKER_GRID),
        skipped_entries: 0,
    })
}

fn presence_by_index(digits: &str, order: &[u8], length: usize) -> Option<PresenceByIndex> {
    let (known, unused) = digits.split_at_checked(order.len())?;
    let is_empty = |digit: char| digit.to_string() == NOT_SHOWN;
    if digits.len() != length || !unused.chars().all(is_empty) {
        return None;
    }
    order
        .iter()
        .zip(known.chars())
        .map(|(index, digit)| Some((*index, presence(&digit.to_string())?)))
        .collect()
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
    let mut presence_by_index = PresenceByIndex::new();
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
    lay_out(&presence_by_index, grid)
}

/// `None` for a channel not shown.
type PresenceByIndex = BTreeMap<u8, Option<ChannelPresence>>;

fn lay_out(presence_by_index: &PresenceByIndex, grid: &[GridCell]) -> Vec<ChannelCell> {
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
    Some((index, presence(speaker.text.as_deref()?)?))
}

/// `None` for an unknown value; `Some(None)` for a channel not shown.
fn presence(value: &str) -> Option<Option<ChannelPresence>> {
    match value {
        NOT_SHOWN => Some(None),
        PRESENT => Some(Some(ChannelPresence::Inactive)),
        ACTIVE => Some(Some(ChannelPresence::Active)),
        _ => None,
    }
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

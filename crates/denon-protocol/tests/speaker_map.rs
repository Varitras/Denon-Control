//! The info page (`/ajax/info/get_config?type=2`) decoded into the receiver's channel grids,
//! checked against the receiver's own info screen for the recorded signal (3/2/.1 PCM, no
//! centre speaker).

use std::collections::BTreeSet;

use denon_protocol::{ChannelCell, ChannelPresence, ProtocolError, SpeakerMap, parse_speaker_map};

const INFO_PAGE: &str = include_str!("fixtures/http/ajax_info_2_x3800h.xml");
/// Never part of a real payload; must not show up in an error.
const PAYLOAD_MARKER: &str = "PAYLOAD_MARKER";

fn labels(cells: &[ChannelCell], presence: ChannelPresence) -> BTreeSet<&'static str> {
    cells
        .iter()
        .filter(|cell| cell.presence == presence)
        .map(|cell| cell.label)
        .collect()
}

fn cell<'map>(cells: &'map [ChannelCell], label: &str) -> Option<&'map ChannelCell> {
    cells.iter().find(|cell| cell.label == label)
}

fn position(cells: &[ChannelCell], label: &str) -> (u8, u8) {
    let cell = cell(cells, label).unwrap_or_else(|| panic!("{label} missing"));
    (cell.row, cell.column)
}

fn info_page(input_signal: &str, active_speakers: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Audio><InputSignal mode=\"channel_icon\">\
         <List>{input_signal}</List></InputSignal><ActiveSpeaker><List>{active_speakers}</List>\
         </ActiveSpeaker></Audio>"
    )
}

fn decoded() -> SpeakerMap {
    parse_speaker_map(INFO_PAGE).expect("recorded info page decodes")
}

#[test]
fn input_signal_matches_info_screen() {
    let map = decoded();
    let cells = &map.input_signal;
    assert_eq!(
        labels(cells, ChannelPresence::Active),
        BTreeSet::from(["FL", "FR", "C", "LFE", "SL", "SR"])
    );
    assert_eq!(
        labels(cells, ChannelPresence::Inactive),
        BTreeSet::from(["SBL", "SBR", "SB", "FWL", "FWR", "FHL", "FHR", "EXT"])
    );
    assert_eq!(position(cells, "FL"), (1, 1));
    assert_eq!(position(cells, "C"), (1, 2));
    assert_eq!(position(cells, "FR"), (1, 3));
    assert_eq!(position(cells, "LFE"), (0, 1));
    assert_eq!(cell(cells, "LFE").map(|cell| cell.index), Some(3));
    assert_eq!(map.skipped_entries, 0);
}

#[test]
fn active_speakers_match_info_screen() {
    let map = decoded();
    let cells = &map.active_speakers;
    assert_eq!(
        labels(cells, ChannelPresence::Active),
        BTreeSet::from(["SW", "FL", "FR", "SL", "SR"])
    );
    assert!(labels(cells, ChannelPresence::Inactive).is_empty());
    assert!(cell(cells, "C").is_none(), "centre is reported as 0");
    // The receiver's Web Control app lays them out in five columns after merging each group of
    // three height alternatives into one cell; without that merge FR sat in the middle.
    assert_eq!(position(cells, "SW"), (0, 1));
    assert_eq!(position(cells, "FL"), (1, 1));
    assert_eq!(position(cells, "FR"), (1, 3));
    assert_eq!(position(cells, "SL"), (2, 1));
    assert_eq!(position(cells, "SR"), (2, 3));
}

/// Front height, top front and front Dolby share one cell, like the other height groups; the
/// cell shows the alternative the receiver reports, the first of the group when it reports
/// several.
#[test]
fn height_alternatives_share_one_cell() {
    let page = info_page(
        "",
        r#"<Speaker index="12">0</Speaker><Speaker index="16">1</Speaker><Speaker index="14">0</Speaker><Speaker index="27">2</Speaker><Speaker index="23">1</Speaker>"#,
    );
    let map = parse_speaker_map(&page).expect("decodes");
    let cells = &map.active_speakers;
    assert_eq!(position(cells, "TFL"), (0, 0));
    assert_eq!(position(cells, "RHR"), (3, 4));
    assert!(cell(cells, "TRR").is_none(), "one cell per group");
    assert_eq!(cells.len(), 2);
}

#[test]
fn cells_follow_the_grid_order() {
    let map = decoded();
    let order: Vec<(u8, u8)> = map
        .input_signal
        .iter()
        .map(|cell| (cell.row, cell.column))
        .collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(order, sorted);
}

#[test]
fn unknown_index_is_skipped_not_guessed() {
    let page = info_page(
        r#"<Speaker index="77">2</Speaker><Speaker index="0">2</Speaker>"#,
        r#"<Speaker index="77">1</Speaker>"#,
    );
    let map = parse_speaker_map(&page).expect("decodes");
    assert_eq!(map.input_signal.len(), 1);
    assert_eq!(map.input_signal[0].label, "FL");
    assert!(map.active_speakers.is_empty());
    assert_eq!(map.skipped_entries, 2);
}

#[test]
fn unreadable_entries_are_skipped_and_counted() {
    let page = info_page(
        r#"<Speaker index="0">7</Speaker><Speaker index="x">2</Speaker><Speaker>2</Speaker><Speaker index="99">2</Speaker>"#,
        r#"<Speaker index="0">2</Speaker><Speaker index="0">1</Speaker>"#,
    );
    let map = parse_speaker_map(&page).expect("decodes");
    assert!(map.input_signal.is_empty(), "{:?}", map.input_signal);
    assert_eq!(map.active_speakers.len(), 1);
    assert_eq!(map.active_speakers[0].presence, ChannelPresence::Active);
    assert_eq!(map.skipped_entries, 5);
}

#[test]
fn malformed_info_is_reported_without_payload() {
    let truncated = format!("<Audio><InputSignal><List><Speaker index=\"0\">{PAYLOAD_MARKER}");
    let without_lists = format!("<Audio><Volume>{PAYLOAD_MARKER}</Volume></Audio>");
    let without_active_speakers = format!(
        "<Audio><InputSignal><List><Speaker index=\"0\">2</Speaker></List></InputSignal>\
         <Name>{PAYLOAD_MARKER}</Name></Audio>"
    );
    for page in [truncated, without_lists, without_active_speakers] {
        let error = parse_speaker_map(&page).expect_err("not an info page");
        assert!(
            matches!(&error, ProtocolError::Malformed { .. }),
            "{error:?}"
        );
        assert!(!error.to_string().contains(PAYLOAD_MARKER), "{error}");
    }
}

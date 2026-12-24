//! The info page (`/ajax/info/get_config?type=2`) decoded into the receiver's channel grids,
//! checked against the receiver's own info screen for the recorded signal (3/2/.1 PCM, no
//! centre speaker).

use std::collections::BTreeSet;

use denon_protocol::{
    ChannelCell, ChannelPresence, ProtocolError, SpeakerMap, parse_speaker_map,
    speaker_map_from_digits,
};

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

/// The page's own entries in their order, as the receiver writes them into its digit lines.
fn digits_of(section: &str, length: usize) -> String {
    let start = INFO_PAGE.find(&format!("<{section}")).expect("section");
    let end = INFO_PAGE
        .find(&format!("</{section}>"))
        .expect("section end");
    let mut digits: String = INFO_PAGE[start..end]
        .split("</Speaker>")
        .filter_map(|entry| entry.rsplit_once('>'))
        .filter(|(entry, _)| entry.contains("<Speaker "))
        .map(|(_, value)| value)
        .collect();
    while digits.len() < length {
        digits.push('0');
    }
    digits
}

const INPUT_DIGITS: &str = "22222211111111000000";
const ACTIVE_DIGITS: &str = "22022200000000000000000000000000";

/// Page and digits were recorded in the same state (X3800H, 2026-10-19).
#[test]
fn the_telnet_digits_give_the_same_map_as_the_page() {
    assert_eq!(digits_of("InputSignal", 20), INPUT_DIGITS);
    assert_eq!(digits_of("ActiveSpeaker", 32), ACTIVE_DIGITS);
    let page = parse_speaker_map(INFO_PAGE).expect("decodes");
    assert_eq!(
        speaker_map_from_digits(INPUT_DIGITS, ACTIVE_DIGITS),
        Some(page)
    );
}

/// Each digit on its own lands on the entry of the page at the same place.
#[test]
fn every_digit_stands_for_the_page_entry_at_its_place() {
    let indices = |section: &str| -> Vec<u8> {
        let start = INFO_PAGE.find(&format!("<{section}")).expect("section");
        let end = INFO_PAGE
            .find(&format!("</{section}>"))
            .expect("section end");
        INFO_PAGE[start..end]
            .split("index=\"")
            .skip(1)
            .map(|entry| entry.split('"').next().unwrap().parse().unwrap())
            .collect()
    };
    let one_at = |place: usize, length: usize| -> String {
        (0..length)
            .map(|at| if at == place { '2' } else { '0' })
            .collect()
    };
    let (none_in, none_active) = ("0".repeat(20), "0".repeat(32));
    for (place, index) in indices("InputSignal").into_iter().enumerate() {
        let map = speaker_map_from_digits(&one_at(place, 20), &none_active).expect("known");
        let shown: Vec<u8> = map.input_signal.iter().map(|cell| cell.index).collect();
        assert_eq!(shown, [index], "place {place}");
    }
    for (place, index) in indices("ActiveSpeaker").into_iter().enumerate() {
        let map = speaker_map_from_digits(&none_in, &one_at(place, 32)).expect("known");
        let shown: Vec<u8> = map.active_speakers.iter().map(|cell| cell.index).collect();
        assert_eq!(shown, [index], "place {place}");
    }
}

/// An X3600H with front, center and surround speakers and no subwoofer (`SSSPC`, 2026-12-18).
#[test]
fn the_older_receivers_digits_fit_its_speakers() {
    let map = speaker_map_from_digits("22111111111111000000", "22101100000000000000000000000000");
    let map = map.expect("known");
    let speakers: Vec<&str> = map.active_speakers.iter().map(|cell| cell.label).collect();
    assert_eq!(speakers, ["FL", "C", "FR", "SL", "SR"]);
}

/// Auro-3D Music (X3800H, 2026-11-14): the height channels, the height centre and the top play.
#[test]
fn an_auro_signal_fills_the_height_channels() {
    let map = speaker_map_from_digits("22222211122111222200", ACTIVE_DIGITS).expect("known");
    let active: Vec<&str> = map
        .input_signal
        .iter()
        .filter(|cell| cell.presence == ChannelPresence::Active)
        .map(|cell| cell.label)
        .collect();
    let expected = [
        "FHL", "LFE", "CH", "FHR", "FL", "C", "FR", "SHL", "SL", "TS", "SR", "SHR",
    ];
    assert_eq!(active, expected);
}

#[test]
fn digits_of_an_unknown_shape_give_no_map() {
    for (input, active) in [
        ("", ACTIVE_DIGITS),
        (&INPUT_DIGITS[..19], ACTIVE_DIGITS),
        (INPUT_DIGITS, &ACTIVE_DIGITS[..31]),
        ("32222211111111000000", ACTIVE_DIGITS),
        ("22222211111111000001", ACTIVE_DIGITS),
        (INPUT_DIGITS, "22022200000000000000000000000001"),
        ("2222221111111100000ä", ACTIVE_DIGITS),
    ] {
        assert_eq!(
            speaker_map_from_digits(input, active),
            None,
            "{input} {active}"
        );
    }
}

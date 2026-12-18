//! The overview pages of the X3800H (read 2026-12-15, reduced, without identifiers).

use denon_protocol::{
    OverviewArea, OverviewEntry, OverviewGroup, OverviewPage, ProtocolError, parse_overview_page,
};

fn recorded(area: OverviewArea) -> OverviewPage {
    let (name, kind) = area.page();
    let path = format!(
        "{}/tests/fixtures/http/ajax_{name}_{kind}_x3800h.xml",
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
    );
    parse_overview_page(&std::fs::read_to_string(path).expect("fixture")).expect("overview page")
}

/// The group at the end of `titles`, followed from the page's top groups.
fn group<'page>(page: &'page OverviewPage, titles: &[&str]) -> &'page OverviewGroup {
    let (last, parents) = titles.split_last().expect("a title");
    let mut groups = &page.groups;
    for title in parents {
        groups = &named(groups, title).groups;
    }
    named(groups, last)
}

fn named<'page>(groups: &'page [OverviewGroup], title: &str) -> &'page OverviewGroup {
    groups
        .iter()
        .find(|group| group.title == title)
        .unwrap_or_else(|| panic!("no group {title:?}"))
}

/// Entries as `label = value | value`, because their `Debug` shows nothing.
fn lines(entries: &[OverviewEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| format!("{} = {}", entry.label, entry.values.join(" | ")))
        .collect()
}

fn count_entries(groups: &[OverviewGroup]) -> usize {
    groups
        .iter()
        .map(|group| group.entries.len() + count_entries(&group.groups))
        .sum()
}

#[test]
fn every_recorded_page_keeps_all_its_entries() {
    for area in OverviewArea::ALL {
        let (name, kind) = area.page();
        let path = format!(
            "{}/tests/fixtures/http/ajax_{name}_{kind}_x3800h.xml",
            std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
        );
        let printed = std::fs::read_to_string(path)
            .expect("fixture")
            .matches("<Param ")
            .count();
        assert_eq!(count_entries(&recorded(area).groups), printed, "{area:?}");
    }
}

#[test]
fn a_named_entry_has_its_text_as_value() {
    let page = recorded(OverviewArea::Audio);
    assert_eq!(
        lines(&group(&page, &["Audio", "Lautstärke"]).entries),
        [
            "Anzeige = 0 - 98",
            "Begrenzung = Aus",
            "Einschaltlautstärke = Letzte Einstellung",
            "Muting-Pegel = Stumm",
        ]
    );
}

/// The speaker layout prints the label as text and two values beside it, with their headings
/// in brackets.
#[test]
fn an_entry_with_two_values_keeps_both_under_their_headings() {
    let page = recorded(OverviewArea::Speakers);
    let preset = group(
        &page,
        &[
            "Lautsprecher",
            "Manuelle Konfiguration",
            "Lautsprecherkonfiguration",
            "LS-Konfig.-Preset 1",
        ],
    );
    assert_eq!(preset.value_headings, ["Konfiguration", "Verbindung"]);
    assert_eq!(
        lines(&preset.groups[0].entries),
        ["Endstufen-Zuweisung = Vorverstärker"]
    );
    assert_eq!(
        lines(&preset.groups[1].entries),
        [
            "Front = Ja | Pre-Out",
            "Center = Nein | ---",
            "Surround = Ja | Pre-Out",
            "Subwoofer = 2 Lautsprecher | ",
            "Subwoofer Modus = Standard | ",
        ]
    );
}

/// The first value would stand under the heading of the second otherwise, or the second under
/// none.
#[test]
fn a_heading_of_one_side_stays_on_its_side() {
    for (label, headings) in [
        ("right=\"[ Connection ]\"", ["", "Connection"]),
        ("left=\"[ Setup ]\"", ["Setup", ""]),
    ] {
        let page = parse_overview_page(&format!(
            "<Print><Area layer1=\"Area\"><Label {label}/>\
             <Param left=\"Yes\" right=\"Pre-out\">Front</Param></Area></Print>"
        ))
        .expect("overview page");
        assert_eq!(group(&page, &["Area"]).value_headings, headings);
    }
}

#[test]
fn leading_spaces_of_a_label_are_its_indentation() {
    let page = recorded(OverviewArea::General);
    let eco = group(&page, &["Allgemein", "ECO", "ECO-Modus"]);
    let indented: Vec<(&str, usize)> = eco
        .entries
        .iter()
        .map(|entry| (entry.label.as_str(), entry.indentation))
        .collect();
    assert_eq!(
        indented,
        [
            ("Modus", 0),
            ("Einschalt-Standard", 4),
            ("Bildschirmmenü (OSD)", 4)
        ]
    );
}

#[test]
fn titles_lose_their_trailing_space_and_may_be_empty() {
    let page = recorded(OverviewArea::Video);
    group(&page, &["Video", "HDMI-Konfiguration"]);
    let output = group(&page, &["Video", "Ausgabe-Einstellungen"]);
    assert_eq!(output.groups[0].title, "");
    assert_eq!(
        lines(&output.groups[0].entries),
        ["HDMI-Videoausgang = Auto (Dual)"]
    );
}

/// The receiver pads the name of a Dirac filter to a fixed width.
#[test]
fn runs_of_spaces_in_a_title_become_one() {
    let xml = include_str!("fixtures/http/ajax_speakers_21_filters_x3800h.xml");
    let page = parse_overview_page(xml).expect("overview page");
    let parents = ["Lautsprecher", "Manuelle Konfiguration", "Abstände"];
    let preset = named(&group(&page, &parents).groups, "LS-Konfig.-Preset 1");
    let titles: Vec<&str> = preset
        .groups
        .iter()
        .map(|slot| slot.title.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Dirac Live : Aus",
            "Dirac Live : Filter_Main (Slot1) - Active Room Treatment",
            "Dirac Live : Filter_Main (Slot2) - Active Room Treatment",
        ]
    );
}

#[test]
fn unknown_elements_and_attributes_do_not_stop_the_page() {
    let page = parse_overview_page(
        "<Print version=\"2\"><Area layer1=\"Area\" colour=\"red\"><Picture src=\"x\"/>\
         <Note>text</Note><New><Param name=\"Inside\" unit=\"dB\">1</Param></New>\
         <Param name=\"Empty\"/><Param>Bare</Param><Param left=\"One\">Half</Param></Area></Print>",
    )
    .expect("overview page");
    let area = group(&page, &["Area"]);
    assert_eq!(
        lines(&area.entries),
        ["Empty = ", "Bare = ", "Half = One | "]
    );
    assert_eq!(count_entries(&page.groups), 4);
}

#[test]
fn another_page_is_no_overview() {
    for other in [
        "<listGlobals><Zone>1</Zone></listGlobals>",
        "<html><body>Not found</body></html>",
        "",
    ] {
        let result = parse_overview_page(other);
        assert!(
            matches!(result, Err(ProtocolError::Malformed { .. })),
            "{other:?}: {result:?}"
        );
    }
}

#[test]
fn a_damaged_page_fails_without_its_content_in_the_error() {
    const SECRET: &str = "ACCOUNT_REDACTED";
    for damaged in [
        format!("<Print><HEOS layer1=\"HEOS\"><Param name=\"{SECRET}\">{SECRET}</Print>"),
        format!("<Print><HEOS layer1=\"{SECRET}\"><Param name=\"Account\">{SECRET}</Param>"),
        format!("<Print><HEOS layer1=\"{SECRET}"),
        format!("<Print><HEOS layer1=\"HEOS\"><Param name=\"&{SECRET};\">1</Param></HEOS></Print>"),
        format!("<Print><HEOS layer1=\"HEOS\"><Param name=\"A\">&{SECRET};</Param></HEOS></Print>"),
    ] {
        let Err(error) = parse_overview_page(&damaged) else {
            panic!("{damaged} was accepted");
        };
        assert!(!error.to_string().contains(SECRET), "{error}");
        assert!(!format!("{error:?}").contains(SECRET), "{error:?}");
    }
}

#[test]
fn debug_prints_nothing_of_a_page() {
    let page = recorded(OverviewArea::Account);
    let entry = &group(&page, &["HEOS"]).entries[0];
    assert_eq!(entry.values, ["ACCOUNT_REDACTED"]);
    for printed in [
        format!("{page:?}"),
        format!("{:?}", page.groups[0]),
        format!("{entry:?}"),
    ] {
        assert!(!printed.contains("REDACTED"), "{printed}");
        assert!(!printed.contains("HEOS"), "{printed}");
    }
}

//! The Web Control Inputs pages of the X3800H (read 2026-10-19): what Telnet does not tell.

use std::collections::BTreeSet;

use denon_protocol::{
    Connector, ConnectorKind, HDMI_SETTING_SOURCES, InputDefaults, InputField, InputSetupPage,
    KnownSource, Source, SourceInputMode, input_defaults_request, parse_input_setup,
    parse_xml_tree, web_source_index,
};

fn page() -> InputSetupPage {
    let read = |name: &str| {
        let path = format!(
            "{}/tests/fixtures/http/{name}",
            std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
        );
        parse_xml_tree(&std::fs::read_to_string(path).expect("fixture")).expect("xml")
    };
    parse_input_setup(
        &read("ajax_inputs_2_x3800h.xml"),
        &read("ajax_inputs_3_x3800h.xml"),
        &read("ajax_inputs_4_x3800h.xml"),
    )
    .expect("the recorded pages parse")
}

fn source(page: &InputSetupPage, token: &str) -> denon_protocol::InputPageSource {
    page.sources
        .iter()
        .find(|entry| entry.source == Source::from_token(token))
        .cloned()
        .unwrap_or_else(|| panic!("{token} missing"))
}

#[test]
fn the_recorded_pages_give_every_source_in_the_rename_order() {
    let tokens: Vec<String> = page()
        .sources
        .iter()
        .map(|entry| entry.source.to_string())
        .collect();
    assert_eq!(
        tokens,
        [
            "SAT/CBL", "MPLAY", "BD", "GAME1", "AUX1", "AUX2", "TV", "CD", "PHONO", "TUNER"
        ]
    );
}

#[test]
fn the_pages_give_columns_limit_and_default_names() {
    let page = page();
    assert_eq!(
        page.columns,
        [
            ConnectorKind::Hdmi,
            ConnectorKind::Digital,
            ConnectorKind::Analog
        ]
        .into()
    );
    assert_eq!(page.name_limit, 16);
    assert_eq!(
        source(&page, "MPLAY").default_name.as_deref(),
        Some("Media Player")
    );
}

#[test]
fn a_missing_or_empty_default_name_stays_unknown() {
    let assign = parse_xml_tree("<InputAssign></InputAssign>").unwrap();
    let hide = parse_xml_tree("<HideSources></HideSources>").unwrap();
    let rename = parse_xml_tree(
        "<SourceRename><Source index=\"8\"><Rename>AUX2</Rename></Source><Source index=\"9\"><Default> </Default><Rename>CD</Rename></Source></SourceRename>",
    )
    .unwrap();
    let page = parse_input_setup(&assign, &rename, &hide).unwrap();
    assert_eq!(source(&page, "AUX2").default_name, None);
    assert_eq!(source(&page, "CD").default_name, None);
}

#[test]
fn web_list_items_map_to_connectors() {
    let page = page();
    assert_eq!(
        page.choices[&ConnectorKind::Hdmi],
        [
            Connector::Off,
            Connector::Hdmi(1),
            Connector::Hdmi(2),
            Connector::Hdmi(3),
            Connector::Hdmi(4),
            Connector::Hdmi(5),
            Connector::Hdmi(6)
        ]
    );
    assert_eq!(
        page.choices[&ConnectorKind::Digital],
        [
            Connector::Off,
            Connector::Coaxial(1),
            Connector::Coaxial(2),
            Connector::Optical(1),
            Connector::Optical(2)
        ]
    );
    assert_eq!(page.choices[&ConnectorKind::Analog].len(), 6);
}

/// TV Audio's HDMI, input mode and hiding are shown only (`display="2"`, hide `3`).
#[test]
fn fields_the_receiver_shows_only_are_not_changeable() {
    let page = page();
    let tv = source(&page, "TV");
    assert!(
        !tv.changeable
            .contains(&InputField::Connector(ConnectorKind::Hdmi))
    );
    assert!(!tv.changeable.contains(&InputField::InputMode));
    assert!(!tv.changeable.contains(&InputField::Usage));
    assert!(tv.changeable.contains(&InputField::Name));
    let aux2 = source(&page, "AUX2");
    assert!(
        aux2.changeable
            .contains(&InputField::Connector(ConnectorKind::Hdmi))
    );
    assert!(aux2.changeable.contains(&InputField::Usage));
}

/// Phono and Tuner are on the rename and hide pages but not on the assignment page: a name and a
/// level, no connector and no input mode.
#[test]
fn sources_off_the_assignment_page_have_no_connectors_or_input_mode() {
    let page = page();
    for token in ["PHONO", "TUNER"] {
        let entry = source(&page, token);
        assert!(entry.input_modes.is_empty(), "{token}");
        assert!(entry.changeable.contains(&InputField::Name), "{token}");
        assert!(entry.changeable.contains(&InputField::Level), "{token}");
        assert!(
            !entry.changeable.contains(&InputField::InputMode),
            "{token}"
        );
        for kind in [
            ConnectorKind::Hdmi,
            ConnectorKind::Digital,
            ConnectorKind::Analog,
        ] {
            let connector = InputField::Connector(kind);
            assert!(!entry.changeable.contains(&connector), "{token} {kind:?}");
        }
    }
}

#[test]
fn allowed_input_modes_come_from_the_page() {
    let page = page();
    assert_eq!(source(&page, "BD").input_modes, [SourceInputMode::Hdmi]);
    assert!(
        source(&page, "AUX2")
            .input_modes
            .contains(&SourceInputMode::Auto)
    );
}

#[test]
fn unknown_web_index_is_left_out() {
    let assign = parse_xml_tree(
        "<InputAssign><Contents><HDMI>3</HDMI></Contents><Source index=\"99\"><Name>X</Name></Source></InputAssign>",
    )
    .unwrap();
    let rename = parse_xml_tree(
        "<SourceRename><CharacterMax>16</CharacterMax><Source index=\"99\"><Default>X</Default><Rename>X</Rename></Source><Source index=\"9\"><Default>CD</Default><Rename>CD</Rename></Source></SourceRename>",
    )
    .unwrap();
    let hide = parse_xml_tree("<HideSources></HideSources>").unwrap();
    let tokens: Vec<String> = parse_input_setup(&assign, &rename, &hide)
        .unwrap()
        .sources
        .iter()
        .map(|entry| entry.source.to_string())
        .collect();
    assert_eq!(tokens, ["CD"]);
}

/// The X3600H's rename page leaves out Phono and Tuner, which its hide page lists as hideable:
/// both vanished from the window although the receiver lets them be hidden.
#[test]
fn hidden_sources_off_the_rename_page_keep_a_row() {
    let assign = parse_xml_tree(
        "<InputAssign><Contents><HDMI>3</HDMI></Contents><Source index=\"9\"><Name>CD</Name><HDMI display=\"3\">1</HDMI></Source><Source index=\"7\"><Name>AUX1</Name><HDMI display=\"3\">7</HDMI></Source></InputAssign>",
    )
    .unwrap();
    let rename = parse_xml_tree(
        "<SourceRename><CharacterMax>16</CharacterMax><Source index=\"9\"><Default>CD</Default><Rename>CD</Rename></Source></SourceRename>",
    )
    .unwrap();
    let hide = parse_xml_tree(
        "<HideSources><Source display=\"3\" index=\"9\"><Hide>1</Hide><Name>CD</Name></Source><Source display=\"3\" index=\"10\"><Hide>2</Hide><Name>Phono</Name></Source></HideSources>",
    )
    .unwrap();
    let page = parse_input_setup(&assign, &rename, &hide).unwrap();
    let tokens: Vec<String> = page
        .sources
        .iter()
        .map(|entry| entry.source.to_string())
        .collect();
    assert_eq!(tokens, ["CD", "PHONO", "AUX1"]);
    let hdmi = InputField::Connector(ConnectorKind::Hdmi);
    let phono = source(&page, "PHONO");
    assert!(phono.changeable.contains(&InputField::Usage));
    assert!(!phono.changeable.contains(&InputField::Name));
    assert!(!phono.changeable.contains(&hdmi));
    assert_eq!(phono.default_name, None);
    let aux1 = source(&page, "AUX1");
    assert!(aux1.changeable.contains(&hdmi));
    assert!(!aux1.changeable.contains(&InputField::Name));
    assert!(!aux1.changeable.contains(&InputField::Usage));
    let cd = source(&page, "CD");
    assert!(cd.changeable.contains(&InputField::Name));
    assert!(cd.changeable.contains(&hdmi));
}

/// A rename page under the right root without one known source counted as a page with no
/// sources, so the window lost the names Telnet had given.
#[test]
fn a_rename_page_without_a_known_source_is_not_an_inputs_page() {
    let assign = parse_xml_tree("<InputAssign></InputAssign>").unwrap();
    let hide = parse_xml_tree("<HideSources></HideSources>").unwrap();
    for rename in [
        "<SourceRename/>",
        "<SourceRename><CharacterMax>16</CharacterMax></SourceRename>",
        "<SourceRename><Source index=\"99\"><Default>X</Default><Rename>X</Rename></Source></SourceRename>",
    ] {
        let rename = parse_xml_tree(rename).unwrap();
        assert!(
            parse_input_setup(&assign, &rename, &hide).is_err(),
            "{rename:?}"
        );
    }
}

#[test]
fn defaults_requests_are_the_scripts_form() {
    assert_eq!(
        input_defaults_request(InputDefaults::Assignment),
        "type=2&data=%3CSetDefaults%3E%3C%2FSetDefaults%3E"
    );
    assert_eq!(
        input_defaults_request(InputDefaults::Names),
        "type=3&data=%3CSetDefaults%3E%3C%2FSetDefaults%3E"
    );
}

/// An HTTP 200 answer with an error document counted as an empty page, so the window lost its
/// Telnet fallback.
#[test]
fn an_unrelated_document_is_not_an_inputs_page() {
    let read = |name: &str| {
        let path = format!(
            "{}/tests/fixtures/http/{name}",
            std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
        );
        parse_xml_tree(&std::fs::read_to_string(path).expect("fixture")).expect("xml")
    };
    let error = parse_xml_tree("<Error/>").unwrap();
    let assign = read("ajax_inputs_2_x3800h.xml");
    let rename = read("ajax_inputs_3_x3800h.xml");
    let hide = read("ajax_inputs_4_x3800h.xml");
    assert!(parse_input_setup(&error, &rename, &hide).is_err());
    assert!(parse_input_setup(&assign, &error, &hide).is_err());
    assert!(parse_input_setup(&assign, &rename, &error).is_err());
}

/// The user can give two sources the same name, so the pages are matched by index only.
#[test]
fn every_hdmi_source_has_a_web_index_of_its_own() {
    let indices: BTreeSet<&str> = HDMI_SETTING_SOURCES
        .into_iter()
        .filter_map(web_source_index)
        .collect();
    assert_eq!(indices.len(), HDMI_SETTING_SOURCES.len());
    assert_eq!(web_source_index(KnownSource::MediaPlayer), Some("5"));
    assert_eq!(web_source_index(KnownSource::Network), None);
}

//! Zone and quick select names as the X3800H answered AppCommand on 2026-10-24 (factory names;
//! values padded with spaces).

use denon_protocol::{
    QuickSelectName, ReceiverNames, Zone, parse_app_command_response, parse_receiver_names,
    receiver_names_request,
};

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/http/{name}",
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).expect("fixture")
}

fn names_from(bodies: &[&str]) -> ReceiverNames {
    let commands: Vec<_> = bodies
        .iter()
        .flat_map(|body| parse_app_command_response(&fixture(body)).expect("answer"))
        .collect();
    parse_receiver_names(&commands)
}

fn measured() -> ReceiverNames {
    names_from(&[
        "appcommand_GetZoneName.xml",
        "appcommand_GetQuickSelectName.xml",
    ])
}

#[test]
fn zone_and_quick_select_names_are_read_without_padding() {
    let names = measured();
    assert_eq!(names.zone(Zone::Main), Some("MAIN ZONE"));
    assert_eq!(names.zone(Zone::Zone2), Some("ZONE2"));
    assert_eq!(names.quick_selects.len(), 4);
    assert_eq!(
        names.quick_selects.get(&1),
        Some(&QuickSelectName {
            name: "Quick Select 1".to_owned(),
            source: Some("CBL/SAT".to_owned()),
        })
    );
    assert_eq!(
        names.quick_selects[&4].source.as_deref(),
        Some("HEOS Music")
    );
}

/// Factory names say nothing the app's own labels do not say better, in either language.
#[test]
fn factory_names_are_not_custom() {
    let names = measured();
    assert_eq!(names.custom_zone(Zone::Main), None);
    assert_eq!(names.custom_zone(Zone::Zone2), None);
    assert_eq!(names.custom_quick_select(1), None);
}

#[test]
fn renamed_zones_and_slots_are_custom() {
    let renamed = r#"<?xml version="1.0" encoding="utf-8" ?>
<rx>
<cmd>
<zone1>Living room </zone1>
<zone2>ZONE2     </zone2>
</cmd>
<cmd>
<Name1>Film            </Name1>
<Source1>Blu-ray         </Source1>
</cmd>
</rx>"#;
    let commands = parse_app_command_response(renamed).expect("answer");
    let names = parse_receiver_names(&commands);
    assert_eq!(names.custom_zone(Zone::Main), Some("Living room"));
    assert_eq!(names.custom_zone(Zone::Zone2), None);
    assert_eq!(names.custom_quick_select(1), Some("Film"));
}

#[test]
fn an_answer_without_names_leaves_them_unknown() {
    let empty = r#"<?xml version="1.0" encoding="utf-8" ?>
<rx>
<cmd>
<value>10</value>
</cmd>
</rx>"#;
    let commands = parse_app_command_response(empty).expect("answer");
    assert_eq!(parse_receiver_names(&commands), ReceiverNames::default());
}

#[test]
fn the_request_asks_for_both_lists() {
    let request = receiver_names_request();
    assert!(
        request.contains(r#"<cmd id="1">GetZoneName</cmd>"#),
        "{request}"
    );
    assert!(
        request.contains(r#"<cmd id="1">GetQuickSelectName</cmd>"#),
        "{request}"
    );
}

//! Decoders for the HTTP, HEOS and Dirac payloads, driven by sanitised device recordings.

use std::fs;
use std::path::PathBuf;

use denon_protocol::{
    DeviceIdentifier, HeosMessage, HeosResult, MediaKind, NowPlaying, ProtocolError, VolumeDisplay,
    app_command_0300_request, app_command_request, heos_music_sources, heos_now_playing,
    heos_players, parse_app_command_response, parse_audyssey_setup, parse_device_info,
    parse_dirac_slots, parse_heos_line, parse_status_lite, parse_xml_tree,
};

fn fixture(name: &str) -> String {
    let path =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/http")
            .join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn status_lite_reads_volume_display() {
    let absolute = parse_status_lite(&fixture("statuslite_x3800h.xml")).expect("x3800h");
    assert_eq!(absolute.volume_display, Some(VolumeDisplay::Absolute));
    assert_eq!(absolute.power, Some(true));
    assert_eq!(absolute.source.as_deref(), Some("TV"));
    assert_eq!(absolute.mute, Some(false));

    let relative = parse_status_lite(&fixture("statuslite_x3600h.xml")).expect("x3600h");
    assert_eq!(relative.volume_display, Some(VolumeDisplay::Relative));
    assert_eq!(relative.mute, Some(true));
}

#[test]
fn status_lite_keeps_unknown_values_unknown() {
    let xml = "<item><Power><value>BOGUS</value></Power>\
               <VolumeDisplay><value>Sideways</value></VolumeDisplay></item>";
    let status = parse_status_lite(xml).expect("well-formed");
    assert_eq!(status.power, None);
    assert_eq!(status.volume_display, None);
    assert_eq!(status.source, None);
    assert_eq!(status.mute, None);
}

#[test]
fn x3800h_capabilities() {
    let capabilities = parse_device_info(&fixture("deviceinfo_x3800h.xml")).expect("x3800h");
    assert_eq!(capabilities.model, "AVC-X3800H");
    assert_eq!(
        capabilities.mac.as_ref().map(DeviceIdentifier::as_str),
        Some("MAC_REDACTED")
    );
    assert_eq!(capabilities.zones, 2);
    assert!(capabilities.has_dirac);
    assert!(capabilities.has_audyssey);
    assert_eq!(capabilities.maximum_volume, None);
    assert!(capabilities.supported_commands.contains("GetAllZoneStereo"));
    assert!(capabilities.supported_commands.contains("GetRenameSource"));
    assert!(capabilities.supported_commands.contains("GetSourceRename"));
    assert!(!capabilities.supported_commands.contains("Setup"));
    assert!(capabilities.sources.contains(&"CBL/SAT".to_owned()));
    let mut deduplicated = capabilities.sources.clone();
    deduplicated.sort();
    deduplicated.dedup();
    assert_eq!(deduplicated.len(), capabilities.sources.len());
}

#[test]
fn feature_names_are_not_listed_as_sources() {
    let capabilities = parse_device_info(&fixture("deviceinfo_x3800h.xml")).expect("x3800h");
    assert_eq!(
        capabilities.sources.first().map(String::as_str),
        Some("CBL/SAT")
    );
    assert!(!capabilities.sources.contains(&"SourceRename".to_owned()));
}

#[test]
fn x3600h_capabilities() {
    let capabilities = parse_device_info(&fixture("deviceinfo_x3600h.xml")).expect("x3600h");
    assert_eq!(capabilities.model, "AVR-X3600H");
    assert!(!capabilities.has_dirac);
    assert!(capabilities.has_audyssey);
    assert!(!capabilities.sources.is_empty());
}

#[test]
fn device_info_without_model_is_rejected() {
    let result = parse_device_info("<Device_Info><DeviceZones>2</DeviceZones></Device_Info>");
    assert!(matches!(result, Err(ProtocolError::Malformed { .. })));
}

#[test]
fn app_command_body_is_multiline() {
    let body = app_command_request(&["GetAllZonePowerStatus", "GetAllZoneVolume"]);
    assert!(body.contains("\n<cmd id=\"1\">GetAllZonePowerStatus</cmd>\n"));
    assert!(body.contains("\n<cmd id=\"1\">GetAllZoneVolume</cmd>\n"));
    assert!(body.ends_with("</tx>\n"));
}

#[test]
fn app_command_0300_body_lists_parameters() {
    let body = app_command_0300_request("GetSourceRename", &["CBL/SAT", "TV AUDIO"]);
    assert!(body.contains("\n<cmd id=\"3\">\n<name>GetSourceRename</name>\n<list>\n"));
    assert!(body.contains("\n<param name=\"CBL/SAT\"/>\n<param name=\"TV AUDIO\"/>\n"));
    assert!(body.ends_with("</list>\n</cmd>\n</tx>\n"));
}

#[test]
fn error_reply_is_device_reported() {
    let result = parse_app_command_response(&fixture("appcommand_error.xml"));
    assert_eq!(result, Err(ProtocolError::DeviceReported { code: 2 }));
}

#[test]
fn app_command_reply_yields_command_elements() {
    let commands = parse_app_command_response(&fixture("appcommand_GetAllZonePowerStatus.xml"))
        .expect("reply");
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].name, "cmd");
    let zone_one = &commands[0].children[0];
    assert_eq!(
        (zone_one.name.as_str(), zone_one.text.as_deref()),
        ("zone1", Some("ON"))
    );
}

#[test]
fn app_command_0300_reply_keeps_attributes_and_trims_text() {
    let commands =
        parse_app_command_response(&fixture("appcommand_GetSourceRename.xml")).expect("reply");
    let list = &commands[0].children[1];
    let first = &list.children[0];
    assert_eq!(
        first.attributes.get("name").map(String::as_str),
        Some("CBL/SAT")
    );
    assert_eq!(first.text.as_deref(), Some("CBL/SAT"));
}

#[test]
fn malformed_xml_is_rejected() {
    let error = parse_xml_tree("<a><b></a>").expect_err("mismatched tags");
    assert!(matches!(error, ProtocolError::Malformed { .. }));
}

#[test]
fn ajax_tree_keeps_raw_codes() {
    let root = parse_xml_tree(&fixture("ajax_globals_12_x3800h.xml")).expect("globals");
    assert_eq!(root.name, "listGlobals");
    let volume = root
        .child("MainZone")
        .and_then(|zone| zone.child("Volume"))
        .expect("MainZone/Volume");
    assert_eq!(volume.text.as_deref(), Some("550"));
}

#[test]
fn xml_entities_are_resolved_in_text_and_attributes() {
    let root = parse_xml_tree("<a k=\"x&amp;y\">1 &lt; 2<![CDATA[ & 3]]></a>").expect("entities");
    assert_eq!(root.attributes.get("k").map(String::as_str), Some("x&y"));
    assert_eq!(root.text.as_deref(), Some("1 < 2 & 3"));
}

#[test]
fn heos_players_listed() {
    let message = parse_heos_line(&fixture("heos_get_players.json")).expect("reply");
    let players = heos_players(&message).expect("players");
    assert_eq!(players.len(), 2);
    assert_eq!(players[0].model, "Denon AVC-X3800H");
    assert_eq!(players[1].model, "Denon AVR-X3600H");
    assert_eq!(players[0].pid, 1);
    assert_eq!(players[0].version, "3.139.173");
}

#[test]
fn heos_event_detected() {
    let message = parse_heos_line(
        r#"{"heos":{"command":"event/player_volume_changed","message":"pid=1&level=10"}}"#,
    )
    .expect("event");
    let HeosMessage::Event { event, message } = message else {
        panic!("expected an event");
    };
    assert_eq!(event, "event/player_volume_changed");
    assert_eq!(message.get("level").map(String::as_str), Some("10"));
    assert_eq!(message.get("pid").map(String::as_str), Some("1"));
}

#[test]
fn heos_failure_reply_keeps_result() {
    let line = r#"{"heos":{"command":"player/get_volume","result":"fail","message":"eid=2&text=ID Not Valid"}}"#;
    let HeosMessage::Reply {
        result, message, ..
    } = parse_heos_line(line).expect("reply")
    else {
        panic!("expected a reply");
    };
    assert_eq!(result, HeosResult::Failure);
    assert_eq!(message.get("eid").map(String::as_str), Some("2"));
}

#[test]
fn heos_message_values_are_percent_decoded() {
    let line = r#"{"heos":{"command":"event/x","message":"name=a%26b%3Dc%25"}}"#;
    let HeosMessage::Event { message, .. } = parse_heos_line(line).expect("event") else {
        panic!("expected an event");
    };
    assert_eq!(message.get("name").map(String::as_str), Some("a&b=c%"));
}

#[test]
fn heos_players_rejects_other_messages() {
    let message = parse_heos_line(&fixture("heos_event.json")).expect("event");
    assert!(matches!(
        heos_players(&message),
        Err(ProtocolError::Malformed { .. })
    ));
}

#[test]
fn heos_garbage_is_rejected_without_panic() {
    assert!(matches!(
        parse_heos_line("not json"),
        Err(ProtocolError::Malformed { .. })
    ));
    assert!(matches!(
        parse_heos_line("{}"),
        Err(ProtocolError::Malformed { .. })
    ));
}

#[test]
fn dirac_slots_parsed() {
    let slots = parse_dirac_slots(&fixture("dirac_slots.json"))
        .expect("readable")
        .expect("slots");
    assert_eq!(slots[0].name, "SLOT_A");
    assert_eq!(slots[0].index, 0);
    assert_eq!(slots[0].gains_delays.len(), 6);
    assert_eq!(slots[0].gains_delays[2].index, 2);
    assert!(slots[0].filter_type.contains("Dirac"));
}

#[test]
fn a_missing_dirac_slot_list_differs_from_an_empty_and_a_damaged_one() {
    assert_eq!(parse_dirac_slots("null"), Ok(None));
    assert_eq!(parse_dirac_slots("[]"), Ok(Some(Vec::new())));
    assert!(matches!(
        parse_dirac_slots("<html>"),
        Err(ProtocolError::Malformed { .. })
    ));
}

#[test]
fn one_broken_heos_player_does_not_drop_the_others() {
    let line = r#"{"heos":{"command":"player/get_players","result":"success","message":""},"payload":[{"name":"A","pid":1,"model":"M","version":"1","ip":"H"},{"name":"B","pid":2,"model":"M"},{"name":"C","pid":3,"model":"M","version":"1","ip":"H"}]}"#;
    let players = heos_players(&parse_heos_line(line).expect("reply")).expect("players");
    let pids: Vec<i64> = players.iter().map(|player| player.pid).collect();
    assert_eq!(pids, vec![1, 3]);
}

#[test]
fn excessively_nested_xml_is_rejected() {
    let depth = 10_000;
    let xml = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    assert!(matches!(
        parse_xml_tree(&xml),
        Err(ProtocolError::Malformed { .. })
    ));
}

#[test]
fn moderately_nested_xml_is_accepted() {
    let depth = 50;
    let xml = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    let root = parse_xml_tree(&xml).expect("within the depth cap");
    assert_eq!(root.descendants().len(), depth);
}

#[test]
fn heos_now_playing_read_from_fixture() {
    let message = parse_heos_line(&fixture("heos_now_playing.json")).expect("reply");
    assert_eq!(
        heos_now_playing(&message),
        Ok(Some(NowPlaying {
            song: Some("SONG_TITLE".to_owned()),
            artist: Some("ARTIST_NAME".to_owned()),
            album: Some("ALBUM_TITLE".to_owned()),
            station: Some("STATION_NAME".to_owned()),
            source_id: Some(3),
            source_name: None,
            kind: Some(MediaKind::Station),
            queue_id: Some(1),
            image_url: None,
        }))
    );
}

#[test]
fn heos_music_sources_name_their_ids() {
    let message = parse_heos_line(&fixture("heos_get_music_sources.json")).expect("reply");
    let sources = heos_music_sources(&message).expect("music sources");
    assert_eq!(sources.len(), 11);
    assert_eq!(sources.get(&3).map(String::as_str), Some("TuneIn"));
    assert_eq!(sources.get(&1028).map(String::as_str), Some("Favorites"));
}

#[test]
fn heos_music_sources_reject_other_replies() {
    let message = parse_heos_line(&fixture("heos_get_players.json")).expect("reply");
    assert!(heos_music_sources(&message).is_err());
}

#[test]
fn heos_now_playing_without_media_is_none() {
    let empty = r#"{"heos":{"command":"player/get_now_playing_media","result":"success","message":"pid=1"},"payload":{}}"#;
    let message = parse_heos_line(empty).expect("reply");
    assert_eq!(heos_now_playing(&message), Ok(None));
    let blank = r#"{"heos":{"command":"player/get_now_playing_media","result":"success","message":"pid=1"},"payload":{"song":"","artist":"","album":"","station":""}}"#;
    let message = parse_heos_line(blank).expect("reply");
    assert_eq!(heos_now_playing(&message), Ok(None));
}

#[test]
fn heos_now_playing_with_a_single_field_is_kept() {
    let song_only = r#"{"heos":{"command":"player/get_now_playing_media","result":"success","message":"pid=1"},"payload":{"song":"SONG_TITLE","artist":"","album":"","station":""}}"#;
    let message = parse_heos_line(song_only).expect("reply");
    assert_eq!(
        heos_now_playing(&message),
        Ok(Some(NowPlaying {
            song: Some("SONG_TITLE".to_owned()),
            ..NowPlaying::default()
        }))
    );
    let station_only = r#"{"heos":{"command":"player/get_now_playing_media","result":"success","message":"pid=1"},"payload":{"station":"STATION_NAME"}}"#;
    let message = parse_heos_line(station_only).expect("reply");
    assert_eq!(
        heos_now_playing(&message),
        Ok(Some(NowPlaying {
            station: Some("STATION_NAME".to_owned()),
            ..NowPlaying::default()
        }))
    );
}

#[test]
fn heos_decode_error_names_only_the_error_category() {
    let reason = |line: &str| match parse_heos_line(line) {
        Err(ProtocolError::Malformed { reason }) => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(reason("not json"), "not a HEOS message: syntax");
    let cut_off = r#"{"heos":{"command":"player/get_players","message":"PRIVATE_VALUE"#;
    assert_eq!(reason(cut_off), "not a HEOS message: end of input");
}

#[test]
fn heos_now_playing_rejects_other_messages() {
    let message = parse_heos_line(&fixture("heos_get_players.json")).expect("reply");
    assert!(matches!(
        heos_now_playing(&message),
        Err(ProtocolError::Malformed { .. })
    ));
    let failed = r#"{"heos":{"command":"player/get_now_playing_media","result":"fail","message":"eid=2&text=ID Not Valid"}}"#;
    let message = parse_heos_line(failed).expect("reply");
    assert!(matches!(
        heos_now_playing(&message),
        Err(ProtocolError::DeviceReported { code: 2 })
    ));
}

#[test]
fn audyssey_setup_tells_whether_audyssey_is_calibrated() {
    assert_eq!(
        parse_audyssey_setup(&fixture("ajax_audio_9_x3600h.xml")),
        Ok(true)
    );
    assert_eq!(
        parse_audyssey_setup(&fixture("ajax_audio_9_x3800h.xml")),
        Ok(false)
    );
    assert!(parse_audyssey_setup("<Audyssey><Setup>7</Setup></Audyssey>").is_err());
    assert!(parse_audyssey_setup("<Audyssey/>").is_err());
}

/// The protocol sheet lists `MSQUICK1`-`5` for the model family; the receiver itself names 4.
#[test]
fn device_info_names_the_quick_select_slots() {
    for model in ["deviceinfo_x3800h.xml", "deviceinfo_x3600h.xml"] {
        let capabilities = parse_device_info(&fixture(model)).expect(model);
        assert_eq!(capabilities.quick_select_slots, Some(4), "{model}");
    }
}

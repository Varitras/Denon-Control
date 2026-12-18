//! The TV and HDMI signal lines over Telnet, as measured on the X3800H (2026-12-12).

use denon_protocol::{
    Colorimetry, ColourSpace, Command, FrameRate, HdmiOutput, HdmiSignalField, HdmiTelevisionField,
    InOut, PixelDepth, QueryTarget, ReceiverState, ResolutionEntry, StateChange, encode,
    parse_hdmi_resolutions, parse_line, split_resolution,
};

fn state_after(lines: &[&str]) -> ReceiverState {
    let mut state = ReceiverState::default();
    for line in lines {
        state.apply(parse_line(line.as_bytes()));
    }
    state
}

/// The answers of the X3800H with a TV on output 1 and nothing on output 2.
const MEASURED: &[&str] = &[
    "SSINFMO1INT HDM",
    "SSINFMO1HDR HDR10/Dolby Vision/HLG",
    "SSINFMO1RES 480p  ",
    "SSINFMO1RES 576i/p",
    "SSINFMO1RES 1080i50/60",
    "SSINFMO1RES 720p50/60",
    "SSINFMO1RES 1080p24/25/30/50/60/100/120",
    "SSINFMO1RES 4K24/25/30/50/60/100AB/120AB",
    "SSINFMO1RES END",
    "SSINFMO1FEA eARC/ALLM/VRR",
    "SSINFMO1MFR 40Gbps",
    "SSINFMO2INT NON",
    "SSINFMO2HDR ---",
    "SSINFMO2RES END",
    "SSINFMO2FEA ---",
    "SSINFMO2MFR ---",
];

fn rate(hertz: u16) -> FrameRate {
    FrameRate {
        hertz,
        suffix: String::new(),
    }
}

fn family_of(entry: &ResolutionEntry) -> (&str, Vec<u16>) {
    match entry {
        ResolutionEntry::Family(resolution) => (
            resolution.family.as_str(),
            resolution.rates.iter().map(|rate| rate.hertz).collect(),
        ),
        ResolutionEntry::Unread(text) => panic!("unread {text}"),
    }
}

#[test]
fn the_measured_tv_lines_fill_output_one() {
    let state = state_after(MEASURED);
    let one = &state.hdmi.televisions[&HdmiOutput::One];
    assert_eq!(one.connected, Some(true));
    assert_eq!(one.hdr, ["HDR10", "Dolby Vision", "HLG"]);
    assert_eq!(one.features, ["eARC", "ALLM", "VRR"]);
    assert_eq!(one.max_frl.as_deref(), Some("40Gbps"));
    assert_eq!(one.resolutions.len(), 6);
    assert!(one.unread.is_empty());
    let two = &state.hdmi.televisions[&HdmiOutput::Two];
    assert_eq!(two.connected, Some(false));
    assert!(two.resolutions.is_empty());
    assert!(two.hdr.is_empty());
    assert!(two.features.is_empty());
    assert_eq!(two.max_frl, None);
}

#[test]
fn resolutions_split_into_family_and_rates() {
    assert_eq!(
        family_of(&split_resolution("1080p24/25/30/50/60/100/120")),
        ("1080p", vec![24, 25, 30, 50, 60, 100, 120])
    );
    let ResolutionEntry::Family(four_k) = split_resolution("4K24/25/30/50/60/100AB/120AB") else {
        panic!("4K not split");
    };
    assert_eq!(four_k.family, "4K");
    assert_eq!(four_k.rates[0], rate(24));
    assert_eq!(
        four_k.rates[5],
        FrameRate {
            hertz: 100,
            suffix: "AB".to_owned()
        }
    );
    assert_eq!(family_of(&split_resolution("480p  ")), ("480p", vec![]));
    assert_eq!(family_of(&split_resolution("576i/p")), ("576i/p", vec![]));
    assert_eq!(
        family_of(&split_resolution("1080i50/60")),
        ("1080i", vec![50, 60])
    );
}

#[test]
fn an_unknown_resolution_value_is_kept_as_text() {
    let mut lines: Vec<&str> = MEASURED[..8].to_vec();
    lines.extend([
        "SSINFMO1RES 8K maybe",
        "SSINFMO1RES 1440p",
        "SSINFMO1RES END",
    ]);
    let state = state_after(&lines);
    let one = &state.hdmi.televisions[&HdmiOutput::One];
    assert_eq!(one.resolutions.len(), 6);
    assert_eq!(one.unread, ["8K maybe", "1440p"]);
    for text in ["4K", "p60", "1080p24//25", "1080p24/x"] {
        assert!(
            matches!(split_resolution(text), ResolutionEntry::Unread(_)),
            "{text}"
        );
    }
}

#[test]
fn a_resolution_list_counts_only_at_its_end() {
    let old = state_after(MEASURED);
    let mut lines: Vec<&str> = MEASURED.to_vec();
    lines.extend(["SSINFMO1RES 720p50/60", "SSINFMO1RES 1080i50/60"]);
    let unfinished = state_after(&lines);
    assert_eq!(unfinished.hdmi, old.hdmi);

    lines.push("SSINFMO1RES END");
    let replaced = state_after(&lines);
    let one = &replaced.hdmi.televisions[&HdmiOutput::One];
    assert_eq!(one.resolutions.len(), 2);
    assert_eq!(
        family_of(&ResolutionEntry::Family(one.resolutions[0].clone())).0,
        "720p"
    );

    let empty = state_after(&["SSINFMO2RES END"]);
    let two = &empty.hdmi.televisions[&HdmiOutput::Two];
    assert!(two.resolutions.is_empty());

    let interrupted = state_after(&[
        "SSINFMO1RES 720p50/60",
        "SSINFMO1RES 1080i50/60",
        "SSINFMO1RES 720p50/60",
        "SSINFMO1RES END",
    ]);
    let one = &interrupted.hdmi.televisions[&HdmiOutput::One];
    assert_eq!(one.resolutions.len(), 1);
}

/// Unplugged and replaced, the output showed the old TV's list and formats under the new one,
/// and a list the old TV had begun ran on into the new one's.
#[test]
fn hdmi_a_replaced_tv_does_not_show_the_old_resolutions() {
    let mut lines: Vec<&str> = MEASURED.to_vec();
    lines.extend([
        "SSINFMO1RES 720p50/60",
        "SSINFMO1INT NON",
        "SSINFMO1INT HDM",
    ]);
    let replaced = state_after(&lines);
    let one = &replaced.hdmi.televisions[&HdmiOutput::One];
    assert_eq!(one.connected, Some(true));
    assert!(one.resolutions.is_empty(), "{:?}", one.resolutions);
    assert!(one.unread.is_empty());
    assert!(one.hdr.is_empty());
    assert!(one.features.is_empty());
    assert_eq!(one.max_frl, None);

    lines.extend(["SSINFMO1RES 1080i50/60", "SSINFMO1RES END"]);
    let listed = state_after(&lines);
    let one = &listed.hdmi.televisions[&HdmiOutput::One];
    let families: Vec<&str> = one
        .resolutions
        .iter()
        .map(|resolution| resolution.family.as_str())
        .collect();
    assert_eq!(families, ["1080i"]);
}

#[test]
fn an_unknown_interface_still_shows_the_tv() {
    let state = state_after(&["SSINFMO1INT DVI"]);
    assert_eq!(
        state.hdmi.televisions[&HdmiOutput::One].connected,
        Some(true)
    );
    for line in ["SSINFMO3INT HDM", "SSINFMOXINT HDM", "SSINFMO1XYZ HDM"] {
        assert!(
            matches!(parse_line(line.as_bytes()), StateChange::Unrecognised(_)),
            "{line}"
        );
    }
}

#[test]
fn signal_codes_read_input_and_output() {
    let signal = |line: &str| state_after(&[line]).hdmi.signal;
    let cos = signal("SSINFSIGCOS 03").colour_space;
    assert_eq!((cos.input, cos.output), (None, Some(ColourSpace::Rgb)));
    let cos = signal("SSINFSIGCOS 88").colour_space;
    assert_eq!(
        (cos.input, cos.output),
        (Some(ColourSpace::YCbCr420), Some(ColourSpace::YCbCr420))
    );
    let cos = signal("SSINFSIGCOS 22").colour_space;
    assert_eq!(cos.output, Some(ColourSpace::YCbCr444));
    let pix = signal("SSINFSIGPIX 01").depth;
    assert_eq!((pix.input, pix.output), (None, Some(PixelDepth::Bits8)));
    assert_eq!(
        signal("SSINFSIGPIX 33").depth.output,
        Some(PixelDepth::Bits12)
    );
    let eci = signal("SSINFSIGECI 55").colorimetry;
    assert_eq!(
        (eci.input, eci.output),
        (Some(Colorimetry::Bt2020), Some(Colorimetry::Bt2020))
    );
    let eci = signal("SSINFSIGECI 00").colorimetry;
    assert_eq!((eci.input, eci.output), (None, None));
    let cos = signal("SSINFSIGCOS 47").colour_space;
    assert_eq!(
        (cos.input, cos.output),
        (Some(ColourSpace::Other(4)), Some(ColourSpace::Other(7)))
    );
    for line in [
        "SSINFSIGCOS 3",
        "SSINFSIGCOS 0x3",
        "SSINFSIGCOS AB",
        "SSINFSIGCOS 033",
    ] {
        assert!(
            matches!(parse_line(line.as_bytes()), StateChange::Unrecognised(_)),
            "{line}"
        );
    }
}

#[test]
fn signal_hdr_and_rate_take_one_side_per_line() {
    let state = state_after(&["SSINFSIGHDR IHDR10", "SSINFSIGHDR O---"]);
    let hdr = &state.hdmi.signal.hdr;
    assert_eq!(hdr.input.as_deref(), Some("HDR10"));
    assert_eq!(hdr.output, None);
    let state = state_after(&["SSINFSIGFRL O---", "SSINFSIGFRL I24Gbps"]);
    let frl = &state.hdmi.signal.frl;
    assert_eq!(frl.input.as_deref(), Some("24Gbps"));
    assert_eq!(frl.output, None);
    let after = state_after(&["SSINFSIGHDR OHDR10", "SSINFSIGHDR O---"]);
    assert_eq!(after.hdmi.signal.hdr.output, None);
}

#[test]
fn the_field_queries_keep_the_space() {
    let television = [
        (HdmiTelevisionField::Interface, "INT"),
        (HdmiTelevisionField::Hdr, "HDR"),
        (HdmiTelevisionField::Resolutions, "RES"),
        (HdmiTelevisionField::Features, "FEA"),
        (HdmiTelevisionField::MaxFrl, "MFR"),
    ];
    for output in HdmiOutput::ALL {
        for (field, key) in television {
            let target = QueryTarget::HdmiTelevision(output, field);
            let line = format!("SSINFMO{}{key} ?", output.number());
            assert_eq!(encode(&Command::Query(target), None).unwrap(), line);
        }
    }
    let signal = [
        (HdmiSignalField::Hdr, "SSINFSIGHDR ?"),
        (HdmiSignalField::ColourSpace, "SSINFSIGCOS ?"),
        (HdmiSignalField::PixelDepth, "SSINFSIGPIX ?"),
        (HdmiSignalField::Colorimetry, "SSINFSIGECI ?"),
        (HdmiSignalField::Frl, "SSINFSIGFRL ?"),
    ];
    for (field, line) in signal {
        let target = QueryTarget::HdmiSignal(field);
        assert_eq!(encode(&Command::Query(target), None).unwrap(), line);
    }
    let one = Command::Query(QueryTarget::HdmiTelevision(
        HdmiOutput::One,
        HdmiTelevisionField::Interface,
    ));
    assert!(
        one.confirmation()
            .is_confirmed_by(&parse_line(b"SSINFMO1INT HDM"))
    );
    assert!(
        !one.confirmation()
            .is_confirmed_by(&parse_line(b"SSINFMO2INT NON"))
    );
    let resolutions = Command::Query(QueryTarget::HdmiTelevision(
        HdmiOutput::One,
        HdmiTelevisionField::Resolutions,
    ));
    assert!(
        !resolutions
            .confirmation()
            .is_confirmed_by(&parse_line(b"SSINFMO1RES 720p50/60"))
    );
    assert!(
        resolutions
            .confirmation()
            .is_confirmed_by(&parse_line(b"SSINFMO1RES END"))
    );
}

fn families(entries: &[ResolutionEntry]) -> Vec<String> {
    let family = |entry: &ResolutionEntry| match entry {
        ResolutionEntry::Family(resolution) => {
            let rates = resolution.rates.iter().map(|rate| rate.hertz.to_string());
            let rates: Vec<String> = rates.collect();
            format!("{} {}", resolution.family, rates.join("/"))
        }
        ResolutionEntry::Unread(value) => format!("unread {value}"),
    };
    entries.iter().map(family).collect()
}

/// The X3600H writes a colon and a unit that the Telnet list of the X3800H lacks; an output
/// without a TV has no list.
#[test]
fn the_information_page_lists_the_resolutions_per_output() {
    let page = include_str!("fixtures/http/ajax_general_12_x3600h.xml");
    let resolutions = parse_hdmi_resolutions(page).expect("information page");
    assert_eq!(
        families(&resolutions[&HdmiOutput::One]),
        [
            "1080i 50/60",
            "720p 50/60",
            "1080p 24/25/30/50/60",
            "4K 24/25/30/50/60",
        ]
    );
    assert!(!resolutions.contains_key(&HdmiOutput::Two));
}

/// A page read still running when the TV was unplugged wrote the old TV's list onto the
/// output; a read finished before the connection is known adds no TV either.
#[test]
fn hdmi_a_page_read_after_the_tv_was_unplugged_shows_no_list() {
    let page = include_str!("fixtures/http/ajax_general_12_x3600h.xml");
    let resolutions = parse_hdmi_resolutions(page).expect("information page");
    let mut unplugged = state_after(&["SSINFMO1INT HDM", "SSINFMO1INT NON"]);
    let before = unplugged.hdmi.clone();
    let entries = resolutions[&HdmiOutput::One].clone();
    assert_eq!(
        unplugged.set_hdmi_resolutions(HdmiOutput::One, entries),
        None
    );
    assert_eq!(unplugged.hdmi, before);

    let mut unknown = ReceiverState::default();
    let entries = resolutions[&HdmiOutput::One].clone();
    assert_eq!(unknown.set_hdmi_resolutions(HdmiOutput::One, entries), None);
    assert!(unknown.hdmi.televisions.is_empty());

    let mut connected = state_after(&["SSINFMO1INT HDM"]);
    let entries = resolutions[&HdmiOutput::One].clone();
    assert!(
        connected
            .set_hdmi_resolutions(HdmiOutput::One, entries)
            .is_some()
    );
    assert_eq!(
        connected.hdmi.televisions[&HdmiOutput::One]
            .resolutions
            .len(),
        4
    );
}

/// The X3800H prints the values like its Telnet list, with spaces after some.
#[test]
fn the_information_page_of_a_newer_model_reads_the_same() {
    let page = "<Information><Video><HDMIMonitor2><Resolutions><Value>480p  </Value>\
        <Value>4K24/60</Value><Value>later</Value></Resolutions></HDMIMonitor2></Video></Information>";
    let resolutions = parse_hdmi_resolutions(page).expect("information page");
    assert_eq!(
        families(&resolutions[&HdmiOutput::Two]),
        ["480p ", "4K 24/60", "unread later"]
    );
    for other in ["<Information/>", "<html/>"] {
        assert!(parse_hdmi_resolutions(other).is_err(), "{other}");
    }
}

/// `YCbCr 4:2:2 -> YCbCr 4:2:2` on the information page while Telnet told 11 (X3600H,
/// 2026-12-17).
#[test]
fn colour_space_one_is_ycbcr_422() {
    let cos = state_after(&["SSINFSIGCOS 11"]).hdmi.signal.colour_space;
    assert_eq!(cos.input, Some(ColourSpace::YCbCr422));
    assert_eq!(cos.output, Some(ColourSpace::YCbCr422));
}

/// The X3600H puts spaces around the dashes, which then showed as a value.
#[test]
fn dashes_between_spaces_are_no_hdr() {
    let state = state_after(&["SSINFSIGHDR I --- ", "SSINFSIGHDR O --- "]);
    assert_eq!(state.hdmi.signal.hdr, InOut::default());
}

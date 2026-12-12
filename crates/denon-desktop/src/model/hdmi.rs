#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use denon_core::{
        Capabilities, Colorimetry, ColourSpace, ConnectionState, Event, FrameRate, HdcpSetting,
        HdmiOffered, HdmiOutput, HdmiRead, HdmiSignal, HdmiState, HdmiTelevision, InOut,
        KnownSource, PixelDepth, ReceiverState, Resolution, SignalFormat, Snapshot, Source,
        SourceInfo,
    };

    use super::*;
    use crate::model::action::Action;
    use crate::model::dashboard::DashboardTab;
    use crate::model::device::DeviceModel;
    use crate::model::layout::{ItemId, Section, SectionId, dashboard_layout};
    use crate::text::{Language, hdmi_change_question};

    fn resolution(family: &str, rates: &[(u16, &str)]) -> Resolution {
        Resolution {
            family: family.to_owned(),
            rates: rates
                .iter()
                .map(|(hertz, suffix)| FrameRate {
                    hertz: *hertz,
                    suffix: (*suffix).to_owned(),
                })
                .collect(),
        }
    }

    /// The TV the X3800H reported on output 1 (2026-12-12), in the receiver's order.
    fn measured_television() -> HdmiTelevision {
        let all = [24, 25, 30, 50, 60, 100, 120].map(|hertz| (hertz, ""));
        HdmiTelevision {
            connected: Some(true),
            hdr: ["HDR10", "Dolby Vision", "HLG"].map(str::to_owned).to_vec(),
            resolutions: vec![
                resolution("480p", &[]),
                resolution("576i/p", &[]),
                resolution("1080i", &[(50, ""), (60, "")]),
                resolution("720p", &[(50, ""), (60, "")]),
                resolution("1080p", &all),
                resolution(
                    "4K",
                    &[
                        (24, ""),
                        (25, ""),
                        (30, ""),
                        (50, ""),
                        (60, ""),
                        (100, "AB"),
                        (120, "AB"),
                    ],
                ),
            ],
            unread: Vec::new(),
            features: ["eARC", "ALLM", "VRR"].map(str::to_owned).to_vec(),
            max_frl: Some("40Gbps".to_owned()),
        }
    }

    fn not_connected() -> HdmiTelevision {
        HdmiTelevision {
            connected: Some(false),
            ..HdmiTelevision::default()
        }
    }

    fn capabilities() -> Capabilities {
        Capabilities {
            model: "AVR-X3800H".to_owned(),
            mac: None,
            zones: 2,
            has_dirac: true,
            has_audyssey: false,
            maximum_volume: None,
            supported_commands: Default::default(),
            sources: Vec::new(),
            quick_select_slots: None,
        }
    }

    fn snapshot(state: ReceiverState, hdmi_read: HdmiRead) -> Snapshot {
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(capabilities()),
            speaker_map_expected: false,
            hdmi_read,
        }
    }

    fn offered() -> HdmiRead {
        HdmiRead {
            offered: HdmiOffered::Offered,
            failed: false,
            read_at: Some(SystemTime::UNIX_EPOCH),
        }
    }

    fn source_info(
        name: &str,
        hdcp: Option<HdcpSetting>,
        format: Option<SignalFormat>,
    ) -> SourceInfo {
        SourceInfo {
            name: Some(name.to_owned()),
            hdcp,
            signal_format: format,
            ..SourceInfo::default()
        }
    }

    /// The main zone plays `playing`; Blu-ray and TV Audio have both values read.
    fn playing(playing: &str) -> ReceiverState {
        let mut state = ReceiverState::default();
        state.main.source = Some(Source::from_token(playing));
        state.sources.insert(
            "BD".to_owned(),
            source_info(
                "Blu-ray",
                Some(HdcpSetting::Auto),
                Some(SignalFormat::Enhanced),
            ),
        );
        state.sources.insert(
            "TV".to_owned(),
            source_info(
                "TV Audio",
                Some(HdcpSetting::Auto),
                Some(SignalFormat::Enhanced),
            ),
        );
        state
            .sources
            .insert("TUNER".to_owned(), source_info("Tuner", None, None));
        state
    }

    fn model(state: ReceiverState, hdmi_read: HdmiRead) -> DeviceModel {
        DeviceModel::from_snapshot("Living room", snapshot(state, hdmi_read))
    }

    fn hdmi_section(model: &DeviceModel) -> Option<Section> {
        let tabs = dashboard_layout(model);
        let signal = tabs.iter().find(|tab| tab.tab == DashboardTab::Signal)?;
        signal.columns[0]
            .iter()
            .find(|section| section.id == SectionId::Hdmi)
            .cloned()
    }

    #[test]
    fn the_raster_has_a_column_per_rate() {
        let (columns, rows) = raster(&measured_television());
        assert_eq!(columns, [24, 25, 30, 50, 60, 100, 120]);
        let families: Vec<&str> = rows.iter().map(|row| row.family.as_str()).collect();
        assert_eq!(families, ["4K", "1080p", "1080i", "720p", "576i/p", "480p"]);
        let row = |family: &str| rows.iter().find(|row| row.family == family).unwrap();
        let four_k = row("4K");
        assert_eq!(four_k.marks[0], Some(String::new()));
        assert_eq!(four_k.marks[5], Some("AB".to_owned()));
        assert_eq!(four_k.marks[6], Some("AB".to_owned()));
        let marked = |family: &str| -> Vec<usize> {
            row(family)
                .marks
                .iter()
                .enumerate()
                .filter(|(_, mark)| mark.is_some())
                .map(|(index, _)| index)
                .collect()
        };
        assert_eq!(marked("480p"), [4]);
        assert_eq!(marked("576i/p"), [3]);
        assert_eq!(marked("1080i"), [3, 4]);
        assert_eq!(
            row("1080p").spoken,
            "1080p: 24, 25, 30, 50, 60, 100, 120 Hz"
        );
        assert_eq!(
            row("4K").spoken,
            "4K: 24, 25, 30, 50, 60, 100 AB, 120 AB Hz"
        );
        assert_eq!(row("480p").spoken, "480p: 60 Hz");
    }

    #[test]
    fn only_connected_outputs_are_shown() {
        let mut state = HdmiState::default();
        assert_eq!(television_block(&state), TelevisionBlock::Unread);
        state
            .televisions
            .insert(HdmiOutput::One, measured_television());
        state.televisions.insert(HdmiOutput::Two, not_connected());
        let TelevisionBlock::Shown(shown) = television_block(&state) else {
            panic!("no TV shown");
        };
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, HdmiOutput::One);
        state.televisions.insert(HdmiOutput::One, not_connected());
        assert_eq!(television_block(&state), TelevisionBlock::NoneConnected);
        state
            .televisions
            .insert(HdmiOutput::Two, measured_television());
        let TelevisionBlock::Shown(shown) = television_block(&state) else {
            panic!("no TV shown");
        };
        assert_eq!(shown[0].0, HdmiOutput::Two);
    }

    #[test]
    fn signal_codes_read_as_words() {
        let signal = HdmiSignal {
            colour_space: InOut {
                input: Some(ColourSpace::Other(7)),
                output: Some(ColourSpace::Rgb),
            },
            depth: InOut {
                input: None,
                output: Some(PixelDepth::Bits12),
            },
            colorimetry: InOut {
                input: Some(Colorimetry::Bt2020),
                output: Some(Colorimetry::Bt2020),
            },
            ..HdmiSignal::default()
        };
        let text = |language, row| signal_value_text(language, row, &signal);
        assert_eq!(
            text(Language::English, HdmiSignalRow::ColourSpace),
            (Some("code 7".to_owned()), Some("RGB".to_owned()))
        );
        assert_eq!(
            text(Language::German, HdmiSignalRow::ColourSpace).0,
            Some("Code 7".to_owned())
        );
        assert_eq!(
            text(Language::German, HdmiSignalRow::PixelDepth),
            (None, Some("12 Bit".to_owned()))
        );
        assert_eq!(
            text(Language::English, HdmiSignalRow::PixelDepth).1,
            Some("12 bits".to_owned())
        );
        assert_eq!(
            text(Language::English, HdmiSignalRow::Colorimetry).1,
            Some("BT.2020".to_owned())
        );
        assert!(signal_rows(&signal).contains(&HdmiSignalRow::Colorimetry));
        let without = HdmiSignal::default();
        assert_eq!(
            signal_rows(&without),
            [
                HdmiSignalRow::Hdr,
                HdmiSignalRow::ColourSpace,
                HdmiSignalRow::PixelDepth,
                HdmiSignalRow::FrlRate,
            ]
        );
        let spaces = HdmiSignal {
            colour_space: InOut {
                input: Some(ColourSpace::YCbCr444),
                output: Some(ColourSpace::YCbCr420),
            },
            ..HdmiSignal::default()
        };
        assert_eq!(
            signal_value_text(Language::English, HdmiSignalRow::ColourSpace, &spaces),
            (
                Some("YCbCr 4:4:4".to_owned()),
                Some("YCbCr 4:2:0".to_owned())
            )
        );
    }

    #[test]
    fn setting_values_read_as_words() {
        assert_eq!(
            value_text(Language::German, HdmiSettingKind::SignalFormat, "ENH"),
            "Erweitert"
        );
        assert_eq!(
            value_text(Language::English, HdmiSettingKind::Hdcp, "1P4"),
            "1.4"
        );
        assert_eq!(
            value_text(Language::English, HdmiSettingKind::Hdcp, "2P3"),
            "2P3"
        );
        assert_eq!(
            value_text(Language::English, HdmiSettingKind::Hdcp, "AUT"),
            "Auto"
        );
    }

    #[test]
    fn setting_rows_follow_the_playing_source() {
        let rows = setting_rows(&model(playing("BD"), offered()));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, HdmiSettingKind::Hdcp);
        assert_eq!(rows[0].source, KnownSource::BluRay);
        assert_eq!(rows[0].source_name, "Blu-ray");
        assert_eq!(rows[0].current, "AUT");
        assert_eq!(rows[0].choices, ["AUT", "1P4"]);
        assert!(rows[0].editable);
        assert_eq!(rows[1].kind, HdmiSettingKind::SignalFormat);
        assert_eq!(rows[1].choices, ["STD", "ENH"]);

        assert!(setting_rows(&model(playing("TUNER"), offered())).is_empty());
        let television = setting_rows(&model(playing("TV"), offered()));
        assert_eq!(television.len(), 2);
        assert!(television.iter().all(|row| !row.editable));

        let mut zone2 = playing("TUNER");
        zone2.zone2.source = Some(Source::from_token("BD"));
        assert!(setting_rows(&model(zone2, offered())).is_empty());

        let mut half = playing("BD");
        half.sources.get_mut("BD").unwrap().signal_format = None;
        let rows = setting_rows(&model(half, offered()));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, HdmiSettingKind::Hdcp);
    }

    #[test]
    fn a_pick_is_an_action_only_for_another_choice() {
        let rows = setting_rows(&model(playing("BD"), offered()));
        assert_eq!(
            rows[0].pick("1P4"),
            Some(Action::SetHdcp {
                source: KnownSource::BluRay,
                setting: HdcpSetting::Hdcp14,
            })
        );
        assert_eq!(
            rows[1].pick("STD"),
            Some(Action::SetSignalFormat {
                source: KnownSource::BluRay,
                format: SignalFormat::Standard,
            })
        );
        assert_eq!(rows[0].pick("AUT"), None);
        assert_eq!(rows[0].pick("2P3"), None);
        let television = setting_rows(&model(playing("TV"), offered()));
        for row in &television {
            for choice in ["AUT", "1P4", "STD", "ENH"] {
                assert_eq!(row.pick(choice), None);
            }
        }
    }

    #[test]
    fn the_question_names_source_and_value() {
        assert!(
            hdmi_change_question(Language::English, HdmiSettingKind::Hdcp, "Blu-ray", "1.4")
                .starts_with("Change HDCP of Blu-ray to 1.4?")
        );
        assert!(
            hdmi_change_question(Language::German, HdmiSettingKind::Hdcp, "Blu-ray", "1.4")
                .starts_with("HDCP von Blu-ray auf 1.4 ändern?")
        );
        let format = hdmi_change_question(
            Language::English,
            HdmiSettingKind::SignalFormat,
            "Blu-ray",
            "Standard",
        );
        assert!(format.starts_with("Change the 4K/8K format of Blu-ray to Standard?"));
    }

    #[test]
    fn a_failed_read_marks_the_values_stale() {
        let read_at = SystemTime::UNIX_EPOCH + Duration::from_secs(60);
        let failed = HdmiRead {
            offered: HdmiOffered::Offered,
            failed: true,
            read_at: Some(read_at),
        };
        let mut model = model(playing("BD"), failed);
        assert_eq!(model.hdmi_stale_since(), Some(read_at));
        let answered = snapshot(playing("BD"), offered());
        model.apply(&Event::HdmiRead, || answered);
        assert_eq!(model.hdmi_stale_since(), None);
    }

    #[test]
    fn not_offered_hides_the_blocks() {
        let not_offered = HdmiRead {
            offered: HdmiOffered::NotOffered,
            failed: false,
            read_at: None,
        };
        let model = model(playing("BD"), not_offered);
        assert!(!model.shows_hdmi_blocks());
        assert_eq!(model.hdmi_stale_since(), None);
        let section = hdmi_section(&model).unwrap();
        assert_eq!(
            section.items,
            [
                ItemId::HdmiSetting(HdmiSettingKind::Hdcp),
                ItemId::HdmiSetting(HdmiSettingKind::SignalFormat),
            ]
        );
    }

    #[test]
    fn the_hdmi_card_follows_the_signal_card() {
        let mut state = playing("BD");
        state
            .hdmi
            .televisions
            .insert(HdmiOutput::One, measured_television());
        let model = model(state, offered());
        let tabs = dashboard_layout(&model);
        let signal = tabs
            .iter()
            .find(|tab| tab.tab == DashboardTab::Signal)
            .unwrap();
        let ids: Vec<SectionId> = signal.columns[0].iter().map(|section| section.id).collect();
        assert_eq!(ids, [SectionId::Signal, SectionId::Hdmi]);
        let section = hdmi_section(&model).unwrap();
        assert_eq!(section.items[0], ItemId::HdmiTelevision);
        assert!(
            section
                .items
                .contains(&ItemId::HdmiSignal(HdmiSignalRow::Hdr))
        );
        assert!(
            !section
                .items
                .contains(&ItemId::HdmiSignal(HdmiSignalRow::Colorimetry))
        );
        assert!(
            section
                .items
                .contains(&ItemId::HdmiSetting(HdmiSettingKind::SignalFormat))
        );
    }

    #[test]
    fn hdmi_sets_need_confirmation() {
        let hdcp = Action::SetHdcp {
            source: KnownSource::BluRay,
            setting: HdcpSetting::Hdcp14,
        };
        let format = Action::SetSignalFormat {
            source: KnownSource::BluRay,
            format: SignalFormat::Standard,
        };
        assert!(hdcp.needs_confirmation());
        assert!(format.needs_confirmation());
        assert!(!Action::RefreshHdmi.needs_confirmation());
    }

    #[test]
    fn the_periodic_read_waits_thirty_seconds() {
        let mut model = model(playing("BD"), offered());
        assert!(model.wants_hdmi_refresh(0.0));
        assert!(!model.wants_hdmi_refresh(0.0));
        assert!(!model.wants_hdmi_refresh(29.9));
        assert!(model.wants_hdmi_refresh(HDMI_PERIODIC));

        let mut answered = self::model(playing("BD"), offered());
        assert!(answered.wants_hdmi_refresh(0.0));
        let snapshot = snapshot(playing("BD"), offered());
        answered.apply(&Event::HdmiRead, || snapshot);
        assert!(!answered.wants_hdmi_refresh(10.0));
        assert!(!answered.wants_hdmi_refresh(39.9));
        assert!(answered.wants_hdmi_refresh(40.0));

        let mut offline = DeviceModel::from_snapshot(
            "Living room",
            Snapshot {
                connection: ConnectionState::Disconnected,
                ..self::snapshot(playing("BD"), offered())
            },
        );
        assert!(!offline.wants_hdmi_refresh(0.0));
        let not_offered = HdmiRead {
            offered: HdmiOffered::NotOffered,
            failed: false,
            read_at: None,
        };
        let mut silent = self::model(playing("BD"), not_offered);
        assert!(!silent.wants_hdmi_refresh(0.0));
    }

    #[test]
    fn the_periodic_read_sets_a_deadline_only_while_drawn() {
        let mut model = model(playing("BD"), offered());
        assert!(model.wants_hdmi_refresh(0.0));
        model.tick(1.0, false);
        assert_eq!(model.next_deadline(), Some(HDMI_PERIODIC));
        model.tick(2.0, false);
        assert_eq!(model.next_deadline(), None);
    }
}

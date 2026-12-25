//! The window of the HDMI diagnostics: the way of the signal, hints, the receiver's own tests and
//! the inputs with their limits, as shown and as the report to copy.

use std::collections::BTreeMap;

use denon_core::{Error, HdmiOutput, HdmiTest, HdmiTestRefusal, HdmiTestRun, KnownSource};

use super::device::DeviceModel;
use super::window_reads::WindowReads;
use crate::text::{Language, Text};

#[cfg(test)]
/// The inputs of the table, with the names the receiver gives them by default. The lists hold one
/// more entry, `AUD`, which is no input.
const INPUTS: [(KnownSource, &str); 8] = [
    (KnownSource::SatelliteCable, "CBL/SAT"),
    (KnownSource::MediaPlayer, "Media Player"),
    (KnownSource::BluRay, "Blu-ray"),
    (KnownSource::Game1, "Game"),
    (KnownSource::Aux1, "AUX1"),
    (KnownSource::Aux2, "AUX2"),
    (KnownSource::Tv, "TV Audio"),
    (KnownSource::Cd, "CD"),
];

/// What came of asking for a test; one that was not started may have no known reason.
type Attempt = Result<HdmiTestRun, Option<HdmiTestRefusal>>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct TestRecord {
    test: HdmiTest,
    source: KnownSource,
    attempt: Attempt,
}

/// The reads of the open window and the tests of this session.
#[derive(Debug, Clone, Default)]
pub struct HdmiDiagnostics {
    pub reads: WindowReads,
    running: Option<(HdmiTest, KnownSource)>,
    /// One per test and source, the newest last.
    records: Vec<TestRecord>,
    /// Told by the last input test only.
    television_hdcp: BTreeMap<HdmiOutput, String>,
}

impl HdmiDiagnostics {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn start(&mut self, test: HdmiTest, source: KnownSource) {
        self.running = Some((test, source));
    }

    /// Keeps what came of the running test; the receiver's lists may tell something else now.
    pub fn finish(&mut self, result: Result<HdmiTestRun, Error>) {
        // Another receiver answered meanwhile.
        let Some((test, source)) = self.running.take() else {
            return;
        };
        let attempt = match result {
            Ok(run) => Ok(run),
            Err(Error::HdmiTestRefused(refusal)) => Err(Some(refusal)),
            Err(_) => Err(None),
        };
        if let Ok(run) = &attempt
            && !run.television_hdcp.is_empty()
        {
            self.television_hdcp.clone_from(&run.television_hdcp);
        }
        self.records
            .retain(|record| (record.test, record.source) != (test, source));
        self.records.push(TestRecord {
            test,
            source,
            attempt,
        });
        self.reads.repeat();
    }

    /// The results without what belongs to the window or the connection of the model they are
    /// taken from.
    pub fn into_results(self) -> Self {
        Self {
            reads: WindowReads::default(),
            running: None,
            ..self
        }
    }

    /// Another receiver answers: nothing known is about it.
    pub fn forget_results(&mut self) {
        self.running = None;
        self.records.clear();
        self.television_hdcp.clear();
    }
}

/// How a text is meant, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// Nothing to look at: not known, not tested, no limit.
    Quiet,
    Good,
    Warning,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toned {
    pub text: String,
    pub tone: Tone,
}

impl Toned {
    fn new(tone: Tone, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// The player, the receiver or the TV; the same line in each says the same thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub heading: Text,
    pub name: String,
    pub values: [Toned; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestRow {
    pub test: HdmiTest,
    pub result: Toned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRow {
    pub name: String,
    pub is_playing: bool,
    pub format: Toned,
    pub hdcp: Toned,
    pub maximum: Toned,
    pub limits: Toned,
    pub last_test: Toned,
}

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticsView {
    /// The receiver's token of the source playing.
    pub source: Option<String>,
    pub steps: [Step; 3],
    pub hints: Vec<Toned>,
    /// What the tests do, or why none can be started.
    pub tests_note: Toned,
    pub tests_usable: bool,
    pub tests: [TestRow; 3],
    pub inputs: Vec<InputRow>,
    /// A test runs: nothing in the window can be used, nor the window closed.
    pub is_locked: bool,
}

pub fn is_offered(_model: &DeviceModel) -> bool {
    false
}

pub fn test_name(test: HdmiTest) -> Text {
    match test {
        HdmiTest::Video => Text::HdmiVideoTest,
        HdmiTest::Audio => Text::HdmiAudioTest,
        HdmiTest::Input => Text::HdmiInputTest,
    }
}

pub fn view(model: &DeviceModel, _language: Language) -> DiagnosticsView {
    let nothing = || Toned::new(Tone::Plain, "");
    let step = |heading| Step {
        heading,
        name: String::new(),
        values: [nothing(), nothing(), nothing()],
    };
    DiagnosticsView {
        source: None,
        steps: [
            Text::HdmiPlayerSends,
            Text::HdmiReceiverOutputs,
            Text::HdmiTelevisionTakes,
        ]
        .map(step),
        hints: Vec::new(),
        tests_note: nothing(),
        tests_usable: false,
        tests: [HdmiTest::Video, HdmiTest::Audio, HdmiTest::Input].map(|test| TestRow {
            test,
            result: nothing(),
        }),
        inputs: Vec::new(),
        is_locked: model.hdmi_diagnostics.is_running(),
    }
}

pub fn report(_model: &DeviceModel, _language: Language) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use denon_core::{
        Capabilities, ConnectionState, Event, FrameRate, HdcpSetting, HdmiFault, HdmiFaultPart,
        HdmiList, HdmiTelevision, HdmiTestResult, Identity, InOut, NO_RESOLUTION, NoHdmiTestResult,
        PixelDepth, QueryTarget, ReceiverState, Resolution, SetupEntry, SetupQuery, SetupValue,
        SignalFormat, Snapshot, Source, SourceInfo, TestedSignal, TestedSignals,
    };

    use super::*;
    use crate::model::action::{Action, Origin, Outcome};
    use crate::model::history_values::records;
    use crate::model::layout::{ItemId, LayoutScope, SectionId, dashboard_layout_in};
    use crate::model::window_reads::WindowRead;
    use crate::text::tr;

    const DEVICE: &str = "Living room";
    const USER_NAME: &str = "Uncle's box";
    const MODEL: &str = "AVC-X3800H";
    const TESTS: [HdmiTest; 3] = [HdmiTest::Video, HdmiTest::Audio, HdmiTest::Input];
    const FAULTS: [(HdmiFaultPart, u16); 4] = [
        (HdmiFaultPart::Player, 11),
        (HdmiFaultPart::Television(HdmiOutput::One), 7),
        (HdmiFaultPart::Television(HdmiOutput::Two), 7),
        (HdmiFaultPart::Sound, 4),
    ];

    fn told(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    fn capabilities(model: &str) -> Capabilities {
        Capabilities {
            model: model.to_owned(),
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

    fn list(state: &mut ReceiverState, list: HdmiList, entries: &[(&str, &str)]) {
        let entry = |(name, value): &(&str, &str)| SetupEntry {
            name: (*name).to_owned(),
            value: (*value).to_owned(),
        };
        let entries = SetupValue::List(entries.iter().map(entry).collect());
        state.setup_values.insert(list.kind(), entries);
    }

    /// Every list as recorded: no source is limited.
    fn unlimited(state: &mut ReceiverState) {
        let tokens = INPUTS.map(|(source, _)| source.token());
        for limit in HdmiList::LIMITS {
            let usual = if limit == HdmiList::Edid { "DEF" } else { "NO" };
            list(state, limit, &tokens.map(|token| (token, usual)));
        }
        let maximum = tokens.map(|token| (token, "4K18G"));
        list(state, HdmiList::MaximumResolution, &maximum);
        let names = tokens.map(|token| (format!("STS{token}"), format!("TRS{token}")));
        let tests: Vec<(&str, &str)> = names
            .iter()
            .flat_map(|(status, signal)| {
                let is_tested = status == "STSMPLAY";
                let word = if is_tested { "OK" } else { "NG" };
                let kept = if is_tested {
                    "4K60 YCbCr 4:2:0 12bit"
                } else {
                    "Failed"
                };
                [(status.as_str(), word), (signal.as_str(), kept)]
            })
            .collect();
        list(state, HdmiList::InputTests, &tests);
    }

    /// The media player shows 1080p24 on a TV that takes 4K at up to 120 Hz.
    fn state() -> ReceiverState {
        let mut state = ReceiverState::default();
        state.main.power = Some(true);
        state.main.source = Some(Source::Known(KnownSource::MediaPlayer));
        state.signal.input_resolution = told("1080p24");
        state.signal.output_resolution = told("4K24");
        state.hdmi.signal.hdr = InOut {
            input: told("SDR"),
            output: told("HDR10"),
        };
        state.hdmi.signal.depth = InOut {
            input: Some(PixelDepth::Bits8),
            output: Some(PixelDepth::Bits12),
        };
        let family = |family: &str, rates: &[u16]| Resolution {
            family: family.to_owned(),
            rates: rates
                .iter()
                .map(|hertz| FrameRate {
                    hertz: *hertz,
                    suffix: String::new(),
                })
                .collect(),
        };
        let television = HdmiTelevision {
            connected: Some(true),
            hdr: ["HDR10", "Dolby Vision", "HLG"].map(str::to_owned).to_vec(),
            resolutions: vec![
                family("1080p", &[24, 60]),
                family("4K", &[24, 60, 120]),
                family("480p", &[]),
            ],
            ..HdmiTelevision::default()
        };
        state.hdmi.televisions = BTreeMap::from([(HdmiOutput::One, television)]);
        let info = |name: &str| SourceInfo {
            name: told(name),
            hdcp: Some(HdcpSetting::Auto),
            signal_format: Some(SignalFormat::Enhanced),
            ..SourceInfo::default()
        };
        state.sources = INPUTS
            .map(|(source, name)| (source.token().to_owned(), info(name)))
            .into();
        unlimited(&mut state);
        state
    }

    fn snapshot(state: ReceiverState, model: &str) -> Snapshot {
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(capabilities(model)),
            speaker_map_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        }
    }

    fn every_list() -> Vec<QueryTarget> {
        let lists = HdmiList::ALL.map(|list| QueryTarget::SetupValues(list.setup_query()));
        let of_the_card = [QueryTarget::SourceSignalFormats, QueryTarget::SourceHdcp];
        lists.into_iter().chain(of_the_card).collect()
    }

    fn answer_reads(model: &mut DeviceModel, answered: Vec<QueryTarget>) {
        let read = model.take_hdmi_diagnostics_read().expect("a read is due");
        let reads = &mut model.hdmi_diagnostics.reads;
        reads.answer(read, WindowRead::Read(answered));
    }

    /// With the window open and its lists read.
    fn opened(state: ReceiverState) -> DeviceModel {
        let mut model = DeviceModel::from_snapshot(DEVICE, snapshot(state, MODEL));
        model.hdmi_diagnostics.reads.open();
        answer_reads(&mut model, every_list());
        model
    }

    fn german(model: &DeviceModel) -> DiagnosticsView {
        view(model, Language::German)
    }

    fn ask(model: &mut DeviceModel, test: HdmiTest) -> Outcome {
        let action = Action::RunHdmiTest(test);
        model.submit(&action, Origin::Click, 0.0, "12:00:00", false)
    }

    fn run_of(source: KnownSource, result: HdmiTestResult) -> HdmiTestRun {
        HdmiTestRun {
            source,
            result,
            signals: None,
            television_hdcp: BTreeMap::new(),
            is_ended: true,
        }
    }

    /// Runs `test` on the source playing to `result`.
    fn finish(model: &mut DeviceModel, test: HdmiTest, result: HdmiTestResult) {
        assert_eq!(ask(model, test), Outcome::RunHdmiTest(test));
        let Some(Source::Known(source)) = model.state.main.source else {
            panic!("a source plays");
        };
        model.hdmi_diagnostics.finish(Ok(run_of(source, result)));
    }

    fn passed_input(model: &mut DeviceModel) {
        assert_eq!(
            ask(model, HdmiTest::Input),
            Outcome::RunHdmiTest(HdmiTest::Input)
        );
        let signal = |hdcp| TestedSignal {
            resolution: told("4K60"),
            colour_space: told("YCbCr 4:2:0"),
            depth: told("12bit"),
            hdcp,
        };
        let run = HdmiTestRun {
            signals: Some(TestedSignals {
                input: signal(None),
                output: signal(told("2.3")),
            }),
            television_hdcp: BTreeMap::from([(HdmiOutput::One, "2.3".to_owned())]),
            ..run_of(KnownSource::MediaPlayer, HdmiTestResult::Passed)
        };
        model.hdmi_diagnostics.finish(Ok(run));
    }

    fn play(model: &mut DeviceModel, source: KnownSource) {
        let mut state = model.state.clone();
        state.main.source = Some(Source::Known(source));
        model.resync(snapshot(state, MODEL));
    }

    fn values(step: &Step) -> [&str; 3] {
        step.values.each_ref().map(|value| value.text.as_str())
    }

    fn texts(hints: &[Toned]) -> Vec<&str> {
        hints.iter().map(|hint| hint.text.as_str()).collect()
    }

    fn row(view: &DiagnosticsView, name: &str) -> InputRow {
        let row = view.inputs.iter().find(|row| row.name == name);
        row.expect(name).clone()
    }

    fn result(view: &DiagnosticsView, test: HdmiTest) -> Toned {
        let row = view.tests.iter().find(|row| row.test == test);
        row.expect("every test has a row").result.clone()
    }

    #[test]
    fn the_way_of_the_signal_names_what_each_device_does() {
        let mut model = opened(state());
        let shown = german(&model);
        let [player, receiver, television] = &shown.steps;
        assert_eq!(player.name, "Media Player");
        assert_eq!(values(player), ["1080p24", "SDR", "8 Bit"]);
        assert_eq!(receiver.name, MODEL);
        assert_eq!(values(receiver), ["4K24", "HDR10", "12 Bit"]);
        assert_eq!(television.name, "TV an HDMI 1");
        assert_eq!(
            values(television),
            ["bis 4K 120 Hz", "HDR10, Dolby Vision, HLG", "–"]
        );
        assert!(shown.hints.is_empty(), "{:?}", shown.hints);
        passed_input(&mut model);
        let [_, _, television] = view(&model, Language::English).steps;
        assert_eq!(
            values(&television),
            ["up to 4K 120 Hz", "HDR10, Dolby Vision, HLG", "HDCP 2.3"]
        );
    }

    #[test]
    fn a_missing_tv_is_said_and_an_unread_one_is_not() {
        let mut model = opened(state());
        let television = model.state.hdmi.televisions.get_mut(&HdmiOutput::One);
        television.expect("a TV").connected = Some(false);
        assert_eq!(german(&model).steps[2].name, "Kein Fernseher angeschlossen");
        model.state.hdmi.televisions.clear();
        assert_eq!(german(&model).steps[2].name, "Fernseher");
        assert!(german(&model).hints.is_empty());
    }

    #[test]
    fn a_missing_picture_is_said_in_plain_words() {
        let mut model = opened(state());
        model.state.signal.input_resolution = told(NO_RESOLUTION);
        let shown = german(&model);
        assert_eq!(values(&shown.steps[0])[0], "kein Bild");
        assert_eq!(
            texts(&shown.hints),
            ["Von Media Player kommt kein Bild. Ist das Gerät an und verbunden?"]
        );
        assert!(!shown.tests_usable);
        assert_eq!(
            shown.tests_note.text,
            tr(Language::German, Text::HdmiTestNeedsPicture)
        );

        play(&mut model, KnownSource::Tuner);
        let shown = german(&model);
        assert_eq!(
            texts(&shown.hints),
            ["TUNER sendet kein HDMI-Bild an den Receiver."]
        );
        assert_eq!(
            shown.tests_note.text,
            tr(Language::German, Text::HdmiTestNoSource)
        );
    }

    #[test]
    fn a_picture_not_read_yet_is_not_called_missing() {
        let mut model = opened(state());
        model.state.signal.input_resolution = None;
        let shown = german(&model);
        assert_eq!(values(&shown.steps[0])[0], "–");
        assert!(shown.hints.is_empty(), "{:?}", shown.hints);
        assert!(!shown.tests_usable);
    }

    #[test]
    fn hints_come_only_from_what_the_receiver_told() {
        let mut model = opened(state());
        let hdr = |model: &mut DeviceModel, formats: &[&str]| {
            let television = model.state.hdmi.televisions.get_mut(&HdmiOutput::One);
            let formats = formats.iter().map(|format| (*format).to_owned());
            television.expect("a TV").hdr = formats.collect();
        };
        hdr(&mut model, &["HDR10", "HLG"]);
        assert_eq!(
            texts(&german(&model).hints),
            ["TV an HDMI 1 unterstützt kein Dolby Vision."]
        );
        hdr(&mut model, &["HLG"]);
        assert_eq!(german(&model).hints.len(), 2, "HDR10 too");
        // A TV that told no format may take any.
        hdr(&mut model, &[]);
        assert!(german(&model).hints.is_empty());

        list(&mut model.state, HdmiList::DolbyAtmos, &[("GAME1", "OFF")]);
        let game = model.state.sources.get_mut("AUX1").expect("AUX1");
        game.signal_format = Some(SignalFormat::Custom);
        assert_eq!(
            texts(&german(&model).hints),
            [
                "Game: Einschränkung Dolby Atmos: OFF",
                "AUX1: Das 4K/8K-Format ist eine eigene Einstellung"
            ]
        );
    }

    #[test]
    fn the_table_shows_each_input_with_its_limits() {
        let mut model = opened(state());
        let shown = german(&model);
        let names: Vec<&str> = shown.inputs.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, INPUTS.map(|(_, name)| name), "and no row for AUD");
        let player = row(&shown, "Media Player");
        assert!(player.is_playing);
        assert_eq!(player.format.text, "Erweitert");
        assert_eq!(player.hdcp.text, "Auto");
        assert_eq!(player.maximum.text, "4K\u{a0}(18\u{a0}Gbit/s)");
        assert_eq!(player.limits, Toned::new(Tone::Quiet, "keine"));

        list(
            &mut model.state,
            HdmiList::MaximumResolution,
            &[("BD", "NO"), ("GAME1", "1080P")],
        );
        list(
            &mut model.state,
            HdmiList::Hdcp,
            &[("BD", "NO"), ("GAME1", "1P4")],
        );
        list(
            &mut model.state,
            HdmiList::Edid,
            &[("BD", "DEF"), ("GAME1", "CPY")],
        );
        let shown = german(&model);
        assert_eq!(row(&shown, "Blu-ray").maximum.text, "unbegrenzt");
        assert_eq!(row(&shown, "Game").maximum.text, "1080P");
        let limits = row(&shown, "Game").limits;
        assert_eq!(limits, Toned::new(Tone::Warning, "EDID: CPY, HDCP: 1P4"));
    }

    #[test]
    fn a_list_the_receiver_left_out_is_called_not_read() {
        let mut model = DeviceModel::from_snapshot(DEVICE, snapshot(state(), MODEL));
        model.state.setup_values.clear();
        model.hdmi_diagnostics.reads.open();
        let waiting = row(&german(&model), "Blu-ray");
        for cell in [&waiting.limits, &waiting.maximum, &waiting.last_test] {
            assert_eq!(cell.text, "–", "still on its way");
        }
        unlimited(&mut model.state);
        let left_out = [
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::Hdr)),
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::InputTests)),
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::MaximumResolution)),
            QueryTarget::SourceSignalFormats,
        ];
        let mut answered = every_list();
        answered.retain(|query| !left_out.contains(query));
        answer_reads(&mut model, answered);
        let shown = row(&german(&model), "Blu-ray");
        for cell in [
            &shown.limits,
            &shown.maximum,
            &shown.last_test,
            &shown.format,
        ] {
            assert_eq!(cell.text, "nicht gelesen");
        }
        assert_eq!(shown.hdcp.text, "Auto");
    }

    #[test]
    fn an_input_never_tested_is_not_called_failed() {
        let mut model = opened(state());
        let shown = german(&model);
        assert_eq!(row(&shown, "Media Player").last_test.text, "4K60, 12 Bit");
        let blu_ray = row(&shown, "Blu-ray").last_test;
        assert_eq!(blu_ray, Toned::new(Tone::Quiet, "noch nicht geprüft"));

        play(&mut model, KnownSource::BluRay);
        let failed = HdmiTestResult::Failed(HdmiFault::Other(4));
        finish(&mut model, HdmiTest::Input, failed);
        let blu_ray = row(&german(&model), "Blu-ray").last_test;
        assert_eq!(blu_ray, Toned::new(Tone::Bad, "nicht bestanden"));
        // A test without a result says nothing about the input.
        let open = HdmiTestResult::None(NoHdmiTestResult::TimedOut);
        finish(&mut model, HdmiTest::Input, open);
        let blu_ray = row(&german(&model), "Blu-ray").last_test;
        assert_eq!(blu_ray.text, "noch nicht geprüft");
    }

    #[test]
    fn a_passed_input_test_tells_the_signal() {
        let mut model = opened(state());
        passed_input(&mut model);
        assert_eq!(
            result(&german(&model), HdmiTest::Input),
            Toned::new(
                Tone::Good,
                "Media Player: Bestanden. Eingang 4K60, YCbCr 4:2:0, 12 Bit; Ausgang 4K60, YCbCr 4:2:0, 12 Bit, HDCP 2.3"
            )
        );
        let kept = row(&german(&model), "Media Player").last_test;
        assert_eq!(kept, Toned::new(Tone::Good, "4K60, 12 Bit"));
    }

    #[test]
    fn every_fault_has_words_of_its_own_and_its_code() {
        for language in Language::ALL {
            let mut seen = Vec::new();
            for (part, count) in FAULTS {
                for number in 1..=count {
                    let mut model = opened(state());
                    let fault = HdmiFault::Known(part, number);
                    finish(&mut model, HdmiTest::Video, HdmiTestResult::Failed(fault));
                    let shown = result(&view(&model, language), HdmiTest::Video);
                    assert_eq!(shown.tone, Tone::Bad);
                    assert!(shown.text.ends_with(&format!("({fault})")), "{shown:?}");
                    let words = shown.text.replace(&fault.to_string(), "");
                    assert!(!seen.contains(&words), "{shown:?}");
                    seen.push(words);
                }
            }
        }
        let mut model = opened(state());
        for fault in [
            HdmiFault::Other(77),
            HdmiFault::Known(HdmiFaultPart::Sound, 5),
        ] {
            finish(&mut model, HdmiTest::Video, HdmiTestResult::Failed(fault));
            let expected = format!("Media Player: Nicht bestanden (Code {fault})");
            assert_eq!(result(&german(&model), HdmiTest::Video).text, expected);
        }
    }

    #[test]
    fn a_test_without_a_result_says_why() {
        for (outcome, text) in [
            (HdmiTestResult::NoDevice, Text::HdmiTestNoDevice),
            (
                HdmiTestResult::None(NoHdmiTestResult::TimedOut),
                Text::HdmiTestTimedOut,
            ),
            (
                HdmiTestResult::None(NoHdmiTestResult::NotRead),
                Text::HdmiTestNotRead,
            ),
            (
                HdmiTestResult::None(NoHdmiTestResult::SourceChanged),
                Text::HdmiTestSourceChanged,
            ),
            (
                HdmiTestResult::None(NoHdmiTestResult::Disconnected),
                Text::HdmiTestDisconnected,
            ),
            (
                HdmiTestResult::None(NoHdmiTestResult::EndedElsewhere),
                Text::HdmiTestEndedElsewhere,
            ),
        ] {
            let mut model = opened(state());
            finish(&mut model, HdmiTest::Input, outcome);
            let expected = format!("Media Player: {}", tr(Language::German, text));
            let shown = result(&german(&model), HdmiTest::Input);
            assert_eq!(shown, Toned::new(Tone::Warning, expected));
        }
        for (error, text) in [
            (
                Error::HdmiTestRefused(HdmiTestRefusal::AlreadyRunning),
                Text::HdmiTestAlreadyRunning,
            ),
            (Error::Shutdown, Text::HdmiTestNotStarted),
        ] {
            let mut model = opened(state());
            ask(&mut model, HdmiTest::Audio);
            model.hdmi_diagnostics.finish(Err(error));
            let shown = result(&german(&model), HdmiTest::Audio);
            assert!(
                shown.text.ends_with(tr(Language::German, text)),
                "{shown:?}"
            );
        }
    }

    #[test]
    fn a_test_the_receiver_did_not_end_says_so() {
        let mut model = opened(state());
        ask(&mut model, HdmiTest::Video);
        let run = HdmiTestRun {
            is_ended: false,
            ..run_of(KnownSource::MediaPlayer, HdmiTestResult::Passed)
        };
        model.hdmi_diagnostics.finish(Ok(run));
        let shown = result(&german(&model), HdmiTest::Video);
        assert_eq!(shown.tone, Tone::Warning);
        assert!(shown.text.contains("Bestanden"), "{shown:?}");
        let not_ended = tr(Language::German, Text::HdmiTestNotEnded);
        assert!(shown.text.ends_with(not_ended), "{shown:?}");
    }

    #[test]
    fn a_result_stays_with_its_source() {
        let mut model = opened(state());
        finish(&mut model, HdmiTest::Video, HdmiTestResult::Passed);
        let passed = Toned::new(Tone::Good, "Media Player: Bestanden");
        assert_eq!(result(&german(&model), HdmiTest::Video), passed);
        let untested = Toned::new(Tone::Quiet, "Noch nicht geprüft");
        assert_eq!(result(&german(&model), HdmiTest::Audio), untested);

        play(&mut model, KnownSource::BluRay);
        assert_eq!(
            result(&german(&model), HdmiTest::Video),
            Toned::new(Tone::Quiet, "Media Player (nicht mehr gewählt): Bestanden")
        );
        let failed = HdmiTestResult::Failed(HdmiFault::Other(99));
        finish(&mut model, HdmiTest::Video, failed);
        let shown = result(&german(&model), HdmiTest::Video);
        assert!(shown.text.starts_with("Blu-ray: "), "{shown:?}");
        play(&mut model, KnownSource::MediaPlayer);
        assert_eq!(result(&german(&model), HdmiTest::Video), passed);
    }

    #[test]
    fn one_test_at_a_time_and_only_where_it_can_work() {
        let mut model = opened(state());
        assert!(german(&model).tests_usable);
        assert_eq!(
            ask(&mut model, HdmiTest::Video),
            Outcome::RunHdmiTest(HdmiTest::Video)
        );
        let shown = german(&model);
        assert!(shown.is_locked && !shown.tests_usable);
        assert_eq!(result(&shown, HdmiTest::Video).text, "Test läuft…");
        for test in TESTS {
            assert_eq!(ask(&mut model, test), Outcome::Dropped, "{test:?}");
        }
        for change in [
            (|model| model.state.main.power = Some(false)) as fn(&mut DeviceModel),
            |model| model.state.signal.input_resolution = told(NO_RESOLUTION),
            |model| play(model, KnownSource::Network),
            |model| model.connection = ConnectionState::Disconnected,
            |model| model.capabilities = Some(capabilities("AVR-X3600H")),
        ] {
            let mut model = opened(state());
            change(&mut model);
            for test in TESTS {
                assert_eq!(ask(&mut model, test), Outcome::Dropped);
            }
            let shown = german(&model);
            assert!(!shown.tests_usable && !shown.is_locked);
            assert_eq!(shown.tests_note.tone, Tone::Warning);
        }
        assert!(
            TESTS
                .iter()
                .all(|test| !records(&Action::RunHdmiTest(*test)))
        );
    }

    #[test]
    fn the_lists_are_read_for_the_open_window_and_after_each_test() {
        let mut model = DeviceModel::from_snapshot(DEVICE, snapshot(state(), MODEL));
        assert_eq!(model.take_hdmi_diagnostics_read(), None, "closed");
        let mut model = opened(state());
        assert_eq!(model.take_hdmi_diagnostics_read(), None, "read once");
        finish(&mut model, HdmiTest::Video, HdmiTestResult::Passed);
        answer_reads(&mut model, every_list());
        for connection in [ConnectionState::Disconnected, ConnectionState::Online] {
            assert_eq!(model.take_hdmi_diagnostics_read(), None);
            model.apply(&Event::Connection(connection), || unreachable!());
        }
        answer_reads(&mut model, every_list());
        model.hdmi_diagnostics.reads.close();
        finish(&mut model, HdmiTest::Video, HdmiTestResult::Passed);
        assert_eq!(model.take_hdmi_diagnostics_read(), None, "closed again");
    }

    fn answers_as(model: &mut DeviceModel, serial: &str) {
        let mut state = model.state.clone();
        state.identity = Some(Identity {
            model: MODEL.to_owned(),
            mac: None,
            serial: told(serial),
            firmware: BTreeMap::from([("AVR".to_owned(), "1.23".to_owned())]),
        });
        model.resync(snapshot(state, MODEL));
    }

    #[test]
    fn results_are_kept_for_the_same_receiver_only() {
        let mut model = opened(state());
        answers_as(&mut model, "one");
        passed_input(&mut model);
        let carried = model.take_history();
        let mut same = opened(state());
        answers_as(&mut same, "one");
        same.continue_history(carried);
        let shown = result(&german(&same), HdmiTest::Input);
        assert_eq!(shown.tone, Tone::Good, "{shown:?}");
        assert!(!same.hdmi_diagnostics.is_running());

        // A late result belongs to the receiver before.
        ask(&mut same, HdmiTest::Video);
        answers_as(&mut same, "two");
        let run = run_of(KnownSource::MediaPlayer, HdmiTestResult::Passed);
        same.hdmi_diagnostics.finish(Ok(run));
        let shown = german(&same);
        for test in TESTS {
            assert_eq!(result(&shown, test).text, "Noch nicht geprüft", "{test:?}");
        }
        assert_eq!(values(&shown.steps[2])[2], "–", "the TV's HDCP, too");
        assert!(!shown.is_locked);
    }

    #[test]
    fn the_report_holds_the_window_and_nothing_personal() {
        let mut state = state();
        for info in state.sources.values_mut() {
            info.name = told(USER_NAME);
        }
        list(&mut state, HdmiList::DolbyAtmos, &[("GAME1", "OFF")]);
        let mut model = opened(state);
        answers_as(&mut model, "SERIAL-NUMBER");
        passed_input(&mut model);
        assert_eq!(german(&model).steps[0].name, USER_NAME);
        let text = report(&model, Language::German);
        for expected in [
            "HDMI-Diagnose\nModell: AVC-X3800H\nFirmware: AVR 1.23\n",
            "Zuspieler sendet: Media Player, 1080p24, SDR, 8 Bit\n",
            "TV kann: TV an HDMI 1, bis 4K 120 Hz, HDR10, Dolby Vision, HLG, HDCP 2.3\n",
            "\nHinweise\n- Game: Einschränkung Dolby Atmos: OFF\n",
            "\nTests\nBildtest: Noch nicht geprüft\n",
            "\nEingang testen: Media Player: Bestanden. Eingang 4K60",
            "\nBlu-ray: 4K/8K-Format Erweitert, HDCP Auto, Max. Auflösung 4K\u{a0}(18\u{a0}Gbit/s), Einschränkung ",
        ] {
            assert!(text.contains(expected), "{expected:?} in\n{text}");
        }
        for personal in [DEVICE, USER_NAME, "SERIAL-NUMBER"] {
            assert!(!text.contains(personal), "{personal:?} in\n{text}");
        }
        let english = report(&model, Language::English);
        assert!(english.starts_with("HDMI diagnostics\nModel: AVC-X3800H\n"));
        assert!(!english.contains("Einschränkung"), "{english}");
    }

    #[test]
    fn only_the_model_with_the_tests_offers_the_window() {
        for (name, is_there) in [(MODEL, true), ("AVR-X3600H", false)] {
            let model = DeviceModel::from_snapshot(DEVICE, snapshot(state(), name));
            for scope in [
                LayoutScope::Now,
                LayoutScope::Possible,
                LayoutScope::NowAndPossible,
            ] {
                let layout = dashboard_layout_in(&model, scope);
                let mut cards = layout.iter().flat_map(|tab| tab.columns.iter().flatten());
                let card = cards.find(|card| card.id == SectionId::Hdmi).expect("card");
                let is_last = card.items.last() == Some(&ItemId::HdmiDiagnostics);
                let count = card
                    .items
                    .iter()
                    .filter(|item| **item == ItemId::HdmiDiagnostics);
                assert_eq!(count.count(), usize::from(is_there), "{name} {scope:?}");
                assert_eq!(is_last, is_there, "{name} {scope:?}");
            }
        }
    }
}

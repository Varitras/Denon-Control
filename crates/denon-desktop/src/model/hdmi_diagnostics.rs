//! The window of the HDMI diagnostics: the way of the signal, hints, the receiver's own tests and
//! the inputs with their limits, as shown and as the report to copy.

mod cable;

use std::collections::BTreeMap;

use denon_core::{
    Error, HDMI_SETTING_SOURCES, HdmiFault, HdmiFaultPart, HdmiList, HdmiOutput, HdmiTelevision,
    HdmiTest, HdmiTestRefusal, HdmiTestResult, HdmiTestRun, KnownSource, LastInputTest,
    NO_RESOLUTION, NoHdmiTestResult, QueryTarget, SignalFormat, Source, TestedSignal,
    check_hdmi_test, offers_hdmi_diagnostics,
};

use self::cable::CableTests;
pub use self::cable::{CableView, LeftSettings, keep_question, left_notice, left_settings};
use super::device::DeviceModel;
use super::hdmi::{
    HdmiSettingKind, HdmiSignalRow, TelevisionBlock, raster, signal_value_text, television_block,
    value_text,
};
use super::window_reads::{WindowRead, WindowReads};
use crate::text::{
    Language, Text, colour_bits, failed_with_code, format_not_restorable, hdmi_tests_note,
    limited_input, no_hdmi_source, no_longer_selected, no_picture_from, signal_in_and_out,
    television_lacks, television_name, tr, up_to_resolution,
};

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
/// The formats whose absence is worth a hint, as the receiver names them.
const HINTED_FORMATS: [&str; 2] = ["HDR10", "Dolby Vision"];
const HDCP: &str = "HDCP";
/// The word of the resolution list for no limit.
const UNLIMITED: &str = "NO";
/// Ends the colour depth in the receiver's words (`12bit`).
const DEPTH_UNIT: &str = "bit";
const UNKNOWN: &str = "–";
const LIST_SEPARATOR: &str = ", ";

/// What came of asking for a test; one that was not started may have no known reason.
type Attempt = Result<HdmiTestRun, Option<HdmiTestRefusal>>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct TestRecord {
    test: HdmiTest,
    source: KnownSource,
    attempt: Attempt,
}

/// What the receiver does for the window; one thing at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Running {
    Test(HdmiTest, KnownSource),
    Cable,
    /// Puts back what a cable test left.
    Restore,
    /// Reads what differs before that is given up.
    Compare,
}

/// The reads of the open window and the tests of this session.
#[derive(Debug, Clone, Default)]
pub struct HdmiDiagnostics {
    pub reads: WindowReads,
    running: Option<Running>,
    /// One per test and source, the newest last.
    records: Vec<TestRecord>,
    cable: CableTests,
    /// Told by the last input test only.
    television_hdcp: BTreeMap<HdmiOutput, String>,
}

impl HdmiDiagnostics {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn start(&mut self, test: HdmiTest, source: KnownSource) {
        self.running = Some(Running::Test(test, source));
    }

    /// Keeps what came of the running test; the receiver's lists may tell something else now.
    pub fn finish(&mut self, result: Result<HdmiTestRun, Error>) {
        // Another receiver answered meanwhile.
        let Some(Running::Test(test, source)) = self.running else {
            return;
        };
        self.running = None;
        let attempt = match result {
            Ok(run) => Ok(run),
            Err(Error::HdmiTestRefused(refusal)) => Err(Some(refusal)),
            Err(_) => Err(None),
        };
        // The source may have changed between the click and the start.
        let source = attempt.as_ref().map_or(source, |run| run.source);
        if let Ok(run) = &attempt
            && let Some(versions) = &run.television_hdcp
        {
            self.television_hdcp.clone_from(versions);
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
            cable: self.cable.into_results(),
            ..self
        }
    }

    /// Another receiver answers: nothing known is about it.
    pub fn forget_results(&mut self) {
        self.running = None;
        self.records.clear();
        self.cable = CableTests::default();
        self.television_hdcp.clear();
    }

    /// The result to show for `test`: the one for the source playing, else the newest.
    fn record(&self, test: HdmiTest, playing: Option<KnownSource>) -> Option<&TestRecord> {
        let of_test = || {
            self.records
                .iter()
                .rev()
                .filter(|record| record.test == test)
        };
        of_test()
            .find(|record| Some(record.source) == playing)
            .or_else(|| of_test().next())
    }

    fn input_result(&self, source: KnownSource) -> Option<&HdmiTestRun> {
        let record = self
            .records
            .iter()
            .find(|record| (record.test, record.source) == (HdmiTest::Input, source))?;
        record.attempt.as_ref().ok()
    }
}

/// What the open window remembers.
#[derive(Debug, Clone, Default)]
pub struct HdmiDiagnosticsWindow {
    /// The guide of the cable test is open.
    pub shows_guide: bool,
    /// When the report was copied, in the seconds of the window's clock.
    pub copied_at: Option<f64>,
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

    fn unknown() -> Self {
        Self::new(Tone::Quiet, UNKNOWN)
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
    pub cable: CableView,
    /// What a cable test left to put back.
    pub left: Option<LeftSettings>,
    pub inputs: Vec<InputRow>,
    /// A test runs: nothing in the window can be used, nor the window closed.
    pub is_locked: bool,
}

/// Whether sources have the user's names or, in a text for others, the receiver's own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Naming {
    User,
    Factory,
}

pub fn is_offered(model: &DeviceModel) -> bool {
    offers_hdmi_diagnostics(model.capabilities.as_ref())
}

pub fn test_name(test: HdmiTest) -> Text {
    match test {
        HdmiTest::Video => Text::HdmiVideoTest,
        HdmiTest::Audio => Text::HdmiAudioTest,
        HdmiTest::Input => Text::HdmiInputTest,
    }
}

pub fn view(model: &DeviceModel, language: Language) -> DiagnosticsView {
    Diagnosis {
        model,
        language,
        naming: Naming::User,
    }
    .view()
}

/// The window as plain text. It names neither the device nor its addresses, and the sources by
/// their default names, so it can be posted.
pub fn report(model: &DeviceModel, language: Language) -> String {
    let word = |text: Text| tr(language, text);
    let view = Diagnosis {
        model,
        language,
        naming: Naming::Factory,
    }
    .view();
    let mut lines = vec![word(Text::HdmiDiagnostics).to_owned()];
    lines.push(format!("{}: {}", word(Text::Model), receiver_name(model)));
    let firmware = model.state.identity.iter().flat_map(|it| &it.firmware);
    let firmware: Vec<String> = firmware
        .map(|(part, version)| format!("{part} {version}"))
        .collect();
    if !firmware.is_empty() {
        let versions = firmware.join(LIST_SEPARATOR);
        lines.push(format!("{}: {versions}", word(Text::Firmware)));
    }
    for step in &view.steps {
        let values = step.values.iter().map(|value| value.text.as_str());
        let parts: Vec<&str> = [step.name.as_str()].into_iter().chain(values).collect();
        lines.push(format!(
            "{}: {}",
            word(step.heading),
            parts.join(LIST_SEPARATOR)
        ));
    }
    if !view.hints.is_empty() {
        lines.extend([String::new(), word(Text::HdmiHints).to_owned()]);
        lines.extend(view.hints.iter().map(|hint| format!("- {}", hint.text)));
    }
    lines.extend([String::new(), word(Text::HdmiTests).to_owned()]);
    for row in &view.tests {
        let name = word(test_name(row.test));
        lines.push(format!("{name}: {}", row.result.text));
    }
    let cable = &view.cable;
    let name = word(Text::HdmiCableTest);
    let result = if model.hdmi_diagnostics.cable.was_tried() {
        &cable.result.text
    } else {
        word(Text::HdmiTestNeverRun)
    };
    lines.push(format!("{name}: {result}"));
    lines.extend(cable.details.iter().map(|rates| rates.text.clone()));
    lines.extend(view.left.as_ref().map(|left| left.text.clone()));
    lines.extend([String::new(), word(Text::HdmiInputs).to_owned()]);
    for row in &view.inputs {
        let cells = [
            (Text::SignalFormatLabel, &row.format),
            (Text::HdcpLabel, &row.hdcp),
            (Text::HdmiMaximumResolution, &row.maximum),
            (Text::HdmiLimit, &row.limits),
            (Text::HdmiLastInputTest, &row.last_test),
        ];
        let cells = cells.map(|(name, cell)| format!("{} {}", word(name), cell.text));
        lines.push(format!("{}: {}", row.name, cells.join(LIST_SEPARATOR)));
    }
    lines.join("\n")
}

fn receiver_name(model: &DeviceModel) -> &str {
    let identity = model.state.identity.as_ref();
    let capabilities = model.capabilities.as_ref();
    identity
        .map(|identity| identity.model.as_str())
        .or_else(|| capabilities.map(|capabilities| capabilities.model.as_str()))
        .unwrap_or(UNKNOWN)
}

/// A value of one of the lists.
enum Listed<'a> {
    Told(&'a str),
    /// The first read is still on its way.
    Awaited,
    /// The receiver left the list out of the last read.
    NotRead,
}

struct Diagnosis<'a> {
    model: &'a DeviceModel,
    language: Language,
    naming: Naming,
}

impl Diagnosis<'_> {
    fn view(&self) -> DiagnosticsView {
        let model = self.model;
        let diagnostics = &model.hdmi_diagnostics;
        let is_locked = diagnostics.is_running();
        let capabilities = model.capabilities.as_ref();
        let checked = check_hdmi_test(model.connection, &model.state, capabilities);
        let tests_note = match checked {
            Ok(source) => {
                let note = hdmi_tests_note(self.language, &self.source_name(source));
                Toned::new(Tone::Quiet, note)
            }
            Err(refusal) => Toned::new(Tone::Warning, self.refusal_text(refusal)),
        };
        DiagnosticsView {
            source: model.state.main.source.as_ref().map(Source::to_string),
            steps: [self.player(), self.receiver(), self.television()],
            hints: self.hints(),
            tests_note,
            tests_usable: checked.is_ok() && !is_locked,
            tests: [HdmiTest::Video, HdmiTest::Audio, HdmiTest::Input]
                .map(|test| self.test_row(test)),
            cable: self.cable(),
            left: self.left_settings(),
            inputs: INPUTS.map(|(source, _)| self.input_row(source)).into(),
            is_locked,
        }
    }

    fn word(&self, text: Text) -> &'static str {
        tr(self.language, text)
    }

    fn source_name(&self, source: KnownSource) -> String {
        let default = INPUTS.iter().find(|(known, _)| *known == source);
        match (self.naming, default) {
            (Naming::Factory, Some((_, name))) => (*name).to_owned(),
            (Naming::Factory, None) => source.token().to_owned(),
            (Naming::User, _) => self.model.source_name(source.token()),
        }
    }

    fn playing(&self) -> Option<KnownSource> {
        match self.model.state.main.source {
            Some(Source::Known(source)) => Some(source),
            _ => None,
        }
    }

    /// `None` while the receiver has not told whether a picture comes in.
    fn has_picture(&self) -> Option<bool> {
        let resolution = self.model.state.signal.input_resolution.as_deref()?;
        Some(resolution != NO_RESOLUTION)
    }

    fn player(&self) -> Step {
        let name = match &self.model.state.main.source {
            Some(Source::Known(source)) => self.source_name(*source),
            Some(source) => source.to_string(),
            None => UNKNOWN.to_owned(),
        };
        let resolution = &self.model.state.signal.input_resolution;
        let mut values = self.signal_values(resolution.as_deref(), |(input, _)| input);
        if self.has_picture() == Some(false) {
            values[0] = Toned::new(Tone::Warning, self.word(Text::HdmiNoPicture));
        }
        Step {
            heading: Text::HdmiPlayerSends,
            name,
            values,
        }
    }

    fn receiver(&self) -> Step {
        let resolution = &self.model.state.signal.output_resolution;
        Step {
            heading: Text::HdmiReceiverOutputs,
            name: receiver_name(self.model).to_owned(),
            values: self.signal_values(resolution.as_deref(), |(_, output)| output),
        }
    }

    /// Resolution, HDR and colour depth of one side of the signal.
    fn signal_values(
        &self,
        resolution: Option<&str>,
        side: impl Fn((Option<String>, Option<String>)) -> Option<String>,
    ) -> [Toned; 3] {
        let signal = &self.model.state.hdmi.signal;
        let value = |row| side(signal_value_text(self.language, row, signal));
        [
            resolution
                .filter(|resolution| *resolution != NO_RESOLUTION)
                .map(str::to_owned),
            value(HdmiSignalRow::Hdr),
            value(HdmiSignalRow::PixelDepth),
        ]
        .map(told_or_unknown)
    }

    fn television(&self) -> Step {
        let heading = Text::HdmiTelevisionTakes;
        let without_a_tv = |name: Text| Step {
            heading,
            name: self.word(name).to_owned(),
            values: [Toned::unknown(), Toned::unknown(), Toned::unknown()],
        };
        let (output, television) = match television_block(&self.model.state.hdmi) {
            TelevisionBlock::Unread => return without_a_tv(Text::Television),
            TelevisionBlock::NoneConnected => return without_a_tv(Text::NoTelevision),
            TelevisionBlock::Shown(televisions) => televisions[0],
        };
        let hdcp = self.model.hdmi_diagnostics.television_hdcp.get(&output);
        let formats = (!television.hdr.is_empty()).then(|| television.hdr.join(LIST_SEPARATOR));
        Step {
            heading,
            name: television_name(self.language, output.number()),
            values: [
                self.best_resolution(television),
                formats,
                hdcp.map(|version| format!("{HDCP} {version}")),
            ]
            .map(told_or_unknown),
        }
    }

    fn best_resolution(&self, television: &HdmiTelevision) -> Option<String> {
        let (rates, families) = raster(television);
        let best = families.first()?;
        let marked = rates.iter().zip(&best.marks);
        let taken = marked.filter(|(_, mark)| mark.is_some());
        let rate = taken.map(|(hertz, _)| *hertz).max();
        Some(up_to_resolution(self.language, &best.family, rate))
    }

    fn hints(&self) -> Vec<Toned> {
        let mut hints = Vec::new();
        hints.extend(self.missing_picture());
        for (source, _) in INPUTS {
            let limits = self.told_limits(source);
            if !limits.is_empty() {
                let limits = limits.join(LIST_SEPARATOR);
                let text = limited_input(self.language, &self.source_name(source), &limits);
                hints.push(Toned::new(Tone::Warning, text));
            }
        }
        if let TelevisionBlock::Shown(televisions) = television_block(&self.model.state.hdmi) {
            for (output, television) in televisions {
                hints.extend(self.missing_formats(output, television));
            }
        }
        for (source, _) in INPUTS {
            if self.format(source) == Some(&SignalFormat::Custom) {
                let text = self.word(Text::HdmiCustomFormat);
                let text = format!("{}: {text}", self.source_name(source));
                hints.push(Toned::new(Tone::Plain, text));
            }
        }
        hints
    }

    fn missing_picture(&self) -> Option<Toned> {
        let is_on = self.model.state.main.power == Some(true);
        if !is_on || self.has_picture() != Some(false) {
            return None;
        }
        let source = self.playing()?;
        let name = self.source_name(source);
        if HDMI_SETTING_SOURCES.contains(&source) {
            let text = no_picture_from(self.language, &name);
            return Some(Toned::new(Tone::Warning, text));
        }
        let text = no_hdmi_source(self.language, &name);
        Some(Toned::new(Tone::Plain, text))
    }

    /// Nothing for a TV that did not tell its HDR formats.
    fn missing_formats(&self, output: HdmiOutput, television: &HdmiTelevision) -> Vec<Toned> {
        if television.hdr.is_empty() {
            return Vec::new();
        }
        let name = television_name(self.language, output.number());
        let is_missing = |format: &&str| !television.hdr.iter().any(|told| told == format);
        HINTED_FORMATS
            .into_iter()
            .filter(is_missing)
            .map(|format| {
                let text = television_lacks(self.language, &name, format);
                Toned::new(Tone::Plain, text)
            })
            .collect()
    }

    fn refusal_text(&self, refusal: HdmiTestRefusal) -> String {
        let offline = self.model.unavailable_reason();
        let text = match refusal {
            HdmiTestRefusal::Offline => offline.unwrap_or(Text::HdmiTestDisconnected),
            HdmiTestRefusal::OtherModel => Text::HdmiTestOtherModel,
            HdmiTestRefusal::MainZoneOff => Text::ReasonMainZoneOff,
            HdmiTestRefusal::NoHdmiSource => Text::HdmiTestNoSource,
            HdmiTestRefusal::NoPicture => Text::HdmiTestNeedsPicture,
            HdmiTestRefusal::AlreadyRunning => Text::HdmiTestAlreadyRunning,
            HdmiTestRefusal::OtherSockets => Text::HdmiTestOtherSockets,
            HdmiTestRefusal::SettingsNotRead => Text::HdmiTestSettingsNotRead,
            HdmiTestRefusal::FormatNotRestorable(source) => {
                return format_not_restorable(self.language, &self.source_name(source));
            }
        };
        self.word(text).to_owned()
    }

    fn test_row(&self, test: HdmiTest) -> TestRow {
        let diagnostics = &self.model.hdmi_diagnostics;
        let is_running =
            matches!(diagnostics.running, Some(Running::Test(running, _)) if running == test);
        let playing = self.playing();
        let result = if is_running {
            Toned::new(Tone::Plain, self.word(Text::HdmiTestRunning))
        } else if let Some(record) = diagnostics.record(test, playing) {
            self.record_text(record, playing)
        } else {
            Toned::new(Tone::Quiet, self.word(Text::HdmiTestNeverRun))
        };
        TestRow { test, result }
    }

    /// Always with its source; quiet once that is not playing any more.
    fn record_text(&self, record: &TestRecord, playing: Option<KnownSource>) -> Toned {
        let result = self.attempt_text(&record.attempt);
        let name = self.source_name(record.source);
        if Some(record.source) == playing {
            return Toned::new(result.tone, format!("{name}: {}", result.text));
        }
        let name = no_longer_selected(self.language, &name);
        Toned::new(Tone::Quiet, format!("{name}: {}", result.text))
    }

    fn attempt_text(&self, attempt: &Attempt) -> Toned {
        let run = match attempt {
            Ok(run) => run,
            Err(refusal) => {
                let reason = refusal.map(|refusal| self.refusal_text(refusal));
                let not_started = self.word(Text::HdmiTestNotStarted);
                let text = reason.unwrap_or_else(|| not_started.to_owned());
                return Toned::new(Tone::Warning, text);
            }
        };
        let mut result = match run.result {
            HdmiTestResult::Passed => {
                let passed = self.word(Text::HdmiTestPassed);
                let signals = run.signals.as_ref().map(|signals| {
                    let input = self.signal_text(&signals.input);
                    let output = self.signal_text(&signals.output);
                    signal_in_and_out(self.language, &input, &output)
                });
                let text = match signals {
                    Some(signals) => format!("{passed}. {signals}"),
                    None => passed.to_owned(),
                };
                Toned::new(Tone::Good, text)
            }
            HdmiTestResult::Failed(fault) => Toned::new(Tone::Bad, self.fault_text(fault)),
            HdmiTestResult::NoDevice => {
                Toned::new(Tone::Warning, self.word(Text::HdmiTestNoDevice))
            }
            HdmiTestResult::None(reason) => {
                Toned::new(Tone::Warning, self.word(no_result_text(reason)))
            }
        };
        self.add_end_note(run, &mut result);
        result
    }

    /// Says so when the receiver did not take the end of the test, which is no plain success.
    fn add_end_note(&self, run: &HdmiTestRun, result: &mut Toned) {
        if run.is_ended {
            return;
        }
        let not_ended = self.word(Text::HdmiTestNotEnded);
        result.text = format!("{}. {not_ended}", result.text);
        if result.tone == Tone::Good {
            result.tone = Tone::Warning;
        }
    }

    fn fault_text(&self, fault: HdmiFault) -> String {
        let code = fault.to_string();
        let HdmiFault::Known(part, number) = fault else {
            return failed_with_code(self.language, &code);
        };
        let Some(text) = fault_words(part, number) else {
            return failed_with_code(self.language, &code);
        };
        let text = self.word(text);
        match part {
            HdmiFaultPart::Television(output) => {
                let television = television_name(self.language, output.number());
                format!("{television}: {text} ({code})")
            }
            HdmiFaultPart::Player | HdmiFaultPart::Sound => format!("{text} ({code})"),
        }
    }

    /// Every value told, `4K60, YCbCr 4:2:0, 12 Bit, HDCP 2.3`.
    fn signal_text(&self, signal: &TestedSignal) -> String {
        let depth = signal.depth.as_deref();
        let hdcp = signal.hdcp.as_deref();
        let values = [
            signal.resolution.clone(),
            signal.colour_space.clone(),
            depth.map(|depth| self.depth_text(depth)),
            hdcp.map(|version| format!("{HDCP} {version}")),
        ];
        joined_or_unknown(values)
    }

    fn depth_text(&self, told: &str) -> String {
        match told.strip_suffix(DEPTH_UNIT) {
            Some(bits) => colour_bits(self.language, bits.trim()),
            None => told.to_owned(),
        }
    }

    fn input_row(&self, source: KnownSource) -> InputRow {
        let info = self.model.state.sources.get(source.token());
        let hdcp = info.and_then(|info| info.hdcp.as_ref());
        InputRow {
            name: self.source_name(source),
            is_playing: self.playing() == Some(source),
            format: self.setting(
                QueryTarget::SourceSignalFormats,
                HdmiSettingKind::SignalFormat,
                self.format(source).map(SignalFormat::token),
            ),
            hdcp: self.setting(
                QueryTarget::SourceHdcp,
                HdmiSettingKind::Hdcp,
                hdcp.map(|setting| setting.token()),
            ),
            maximum: self.maximum(source),
            limits: self.limits(source),
            last_test: self.last_test(source),
        }
    }

    fn format(&self, source: KnownSource) -> Option<&SignalFormat> {
        let info = self.model.state.sources.get(source.token())?;
        info.signal_format.as_ref()
    }

    fn listed<'a>(&self, query: QueryTarget, value: Option<&'a str>) -> Listed<'a> {
        let is_left_out = match self.model.hdmi_diagnostics.reads.state() {
            Some(WindowRead::Read(answered)) => !answered.contains(&query),
            Some(WindowRead::Failed) => true,
            Some(WindowRead::Reading) | None => false,
        };
        match value {
            _ if is_left_out => Listed::NotRead,
            Some(value) => Listed::Told(value),
            None => match self.model.hdmi_diagnostics.reads.state() {
                Some(WindowRead::Read(_)) => Listed::NotRead,
                _ => Listed::Awaited,
            },
        }
    }

    fn list_value(&self, list: HdmiList, source: KnownSource) -> Listed<'_> {
        let value = self.model.state.hdmi_list_value(list, source);
        self.listed(QueryTarget::SetupValues(list.setup_query()), value)
    }

    fn cell(&self, value: Listed<'_>, text: impl Fn(&str) -> String) -> Toned {
        match value {
            Listed::Told(value) => Toned::new(Tone::Plain, text(value)),
            Listed::Awaited => Toned::unknown(),
            Listed::NotRead => self.not_read(),
        }
    }

    fn not_read(&self) -> Toned {
        Toned::new(Tone::Quiet, self.word(Text::SetupNotRead))
    }

    fn setting(&self, query: QueryTarget, kind: HdmiSettingKind, token: Option<&str>) -> Toned {
        self.cell(self.listed(query, token), |token| {
            value_text(self.language, kind, token)
        })
    }

    fn maximum(&self, source: KnownSource) -> Toned {
        let value = self.list_value(HdmiList::MaximumResolution, source);
        self.cell(value, |value| maximum_text(self.language, value))
    }

    /// The limits the receiver told for `source` that hold it back.
    fn told_limits(&self, source: KnownSource) -> Vec<String> {
        let limit = |list: HdmiList| match self.list_value(list, source) {
            Listed::Told(value) if list.is_limit(value) => {
                Some(format!("{}: {value}", self.limit_name(list)))
            }
            _ => None,
        };
        HdmiList::LIMITS.into_iter().filter_map(limit).collect()
    }

    /// The words of the receiver behind the name of the limit: none of them was seen yet.
    fn limits(&self, source: KnownSource) -> Toned {
        let mut limits = self.told_limits(source);
        let is_limited = !limits.is_empty();
        let values = HdmiList::LIMITS.map(|list| self.list_value(list, source));
        if values.iter().any(|value| matches!(value, Listed::NotRead)) {
            limits.push(self.word(Text::SetupNotRead).to_owned());
        }
        if !limits.is_empty() {
            let tone = if is_limited {
                Tone::Warning
            } else {
                Tone::Quiet
            };
            return Toned::new(tone, limits.join(LIST_SEPARATOR));
        }
        if values.iter().any(|value| matches!(value, Listed::Awaited)) {
            return Toned::unknown();
        }
        Toned::new(Tone::Quiet, self.word(Text::HdmiNoLimit))
    }

    fn limit_name(&self, list: HdmiList) -> &'static str {
        match list {
            HdmiList::Edid => "EDID",
            HdmiList::Hdcp => HDCP,
            HdmiList::Hdr => "HDR",
            HdmiList::DeepColour => self.word(Text::ColourDepth),
            HdmiList::DolbyVision => "Dolby Vision",
            HdmiList::DtsX => "DTS:X",
            HdmiList::DolbyAtmos => "Dolby Atmos",
            HdmiList::TwoChannelPcm => self.word(Text::HdmiOnlyTwoChannels),
            HdmiList::MaximumResolution => self.word(Text::HdmiMaximumResolution),
            HdmiList::InputTests => self.word(Text::HdmiLastInputTest),
        }
    }

    /// A test of this session, else what the receiver kept. That tells `failed` also for an input
    /// never tested, so only a failure seen by this app is called one.
    fn last_test(&self, source: KnownSource) -> Toned {
        if let Some(run) = self.model.hdmi_diagnostics.input_result(source) {
            match run.result {
                HdmiTestResult::Passed => {
                    let input = run.signals.as_ref().map(|signals| &signals.input);
                    let text = input.map_or_else(
                        || self.word(Text::HdmiTestPassed).to_owned(),
                        |input| {
                            let depth = input.depth.as_deref();
                            let depth = depth.map(|depth| self.depth_text(depth));
                            joined_or_unknown([input.resolution.clone(), depth])
                        },
                    );
                    let mut result = Toned::new(Tone::Good, text);
                    self.add_end_note(run, &mut result);
                    return result;
                }
                HdmiTestResult::Failed(_) => {
                    return Toned::new(Tone::Bad, self.word(Text::HdmiInputFailed));
                }
                HdmiTestResult::NoDevice | HdmiTestResult::None(_) => {}
            }
        }
        let query = QueryTarget::SetupValues(HdmiList::InputTests.setup_query());
        let kept = self.model.state.last_input_test(source);
        match (self.listed(query, kept.as_ref().map(|_| "")), kept) {
            (Listed::NotRead, _) => self.not_read(),
            (_, Some(LastInputTest::Passed(signal))) => {
                Toned::new(Tone::Plain, self.kept_signal_text(&signal))
            }
            (_, Some(LastInputTest::NotPassed)) => {
                Toned::new(Tone::Quiet, self.word(Text::HdmiInputNotTested))
            }
            (_, Some(LastInputTest::Other(word))) => Toned::new(Tone::Plain, word),
            (_, None) => Toned::unknown(),
        }
    }

    /// `4K60 YCbCr 4:2:0 12bit` without the colour space, for which the table has no room.
    fn kept_signal_text(&self, signal: &str) -> String {
        let words: Vec<&str> = signal.split_whitespace().collect();
        match words.as_slice() {
            [resolution, .., depth] if depth.ends_with(DEPTH_UNIT) => {
                let depth = self.depth_text(depth);
                [resolution.to_string(), depth].join(LIST_SEPARATOR)
            }
            _ => signal.to_owned(),
        }
    }
}

/// `4K18G` is 4K at 18 Gbit/s; another form is shown as told.
fn maximum_text(language: Language, token: &str) -> String {
    if token == UNLIMITED {
        return tr(language, Text::HdmiMaximumUnlimited).to_owned();
    }
    let parts = token
        .strip_suffix('G')
        .and_then(|rest| rest.split_once('K'));
    let is_number = |text: &str| text.parse::<u8>().is_ok();
    match parts {
        Some((lines, rate)) if is_number(lines) && is_number(rate) => {
            format!("{lines}K\u{a0}({rate}\u{a0}Gbit/s)")
        }
        _ => token.to_owned(),
    }
}

fn told_or_unknown(value: Option<String>) -> Toned {
    value.map_or_else(Toned::unknown, |value| Toned::new(Tone::Plain, value))
}

fn joined_or_unknown(values: impl IntoIterator<Item = Option<String>>) -> String {
    let told: Vec<String> = values.into_iter().flatten().collect();
    if told.is_empty() {
        return UNKNOWN.to_owned();
    }
    told.join(LIST_SEPARATOR)
}

fn no_result_text(reason: NoHdmiTestResult) -> Text {
    match reason {
        NoHdmiTestResult::TimedOut => Text::HdmiTestTimedOut,
        NoHdmiTestResult::NotRead => Text::HdmiTestNotRead,
        NoHdmiTestResult::SourceChanged => Text::HdmiTestSourceChanged,
        NoHdmiTestResult::Disconnected => Text::HdmiTestDisconnected,
        NoHdmiTestResult::EndedElsewhere => Text::HdmiTestEndedElsewhere,
    }
}

/// The fault `number` of `part`, counted from 1, in the order of the receiver's own page.
fn fault_words(part: HdmiFaultPart, number: u16) -> Option<Text> {
    const PLAYER: [Text; 11] = [
        Text::HdmiFaultNoCable,
        Text::HdmiFaultNoSignal,
        Text::HdmiFaultNoPictureData,
        Text::HdmiFaultNoPictureDetails,
        Text::HdmiFaultTiming,
        Text::HdmiFaultPlayerProtection,
        Text::HdmiFaultProtectionTooOld,
        Text::HdmiFaultResolution,
        Text::HdmiFaultPlayerMuted,
        Text::HdmiFaultPoorSignal,
        Text::HdmiFaultPlayerFastLink,
    ];
    const TELEVISION: [Text; 7] = [
        Text::HdmiFaultTelevisionSilent,
        Text::HdmiFaultTelevision4k60,
        Text::HdmiFaultTelevisionDetection,
        Text::HdmiFaultTelevisionReception,
        Text::HdmiFaultTelevisionDetails,
        Text::HdmiFaultTelevisionProtection,
        Text::HdmiFaultTelevisionFastLink,
    ];
    const SOUND: [Text; 4] = [
        Text::HdmiFaultNoSound,
        Text::HdmiFaultSoundDetails,
        Text::HdmiFaultSoundMismatch,
        Text::HdmiFaultReceiverMuted,
    ];
    let words: &[Text] = match part {
        HdmiFaultPart::Player => &PLAYER,
        HdmiFaultPart::Television(_) => &TELEVISION,
        HdmiFaultPart::Sound => &SOUND,
    };
    words.get(usize::from(number).checked_sub(1)?).copied()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use denon_core::{
        Capabilities, ConnectionState, Event, FrameRate, HdcpSetting, Identity, InOut, PixelDepth,
        ReceiverState, Resolution, SetupEntry, SetupQuery, SetupValue, Snapshot, SourceInfo,
        TestedSignals,
    };

    use super::*;
    use crate::model::action::{Action, Origin, Outcome};
    use crate::model::history_values::records;
    use crate::model::layout::{ItemId, LayoutScope, SectionId, dashboard_layout_in};

    const DEVICE: &str = "Living room";
    const USER_NAME: &str = "Uncle's box";
    pub(super) const MODEL: &str = "AVC-X3800H";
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
    pub(super) fn state() -> ReceiverState {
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

    pub(super) fn snapshot(state: ReceiverState, model: &str) -> Snapshot {
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(capabilities(model)),
            speaker_map_expected: false,
            details_expected: false,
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
    pub(super) fn opened(state: ReceiverState) -> DeviceModel {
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
            television_hdcp: None,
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
            television_hdcp: Some(BTreeMap::from([(HdmiOutput::One, "2.3".to_owned())])),
            ..run_of(KnownSource::MediaPlayer, HdmiTestResult::Passed)
        };
        model.hdmi_diagnostics.finish(Ok(run));
    }

    pub(super) fn play(model: &mut DeviceModel, source: KnownSource) {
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
                "Game ist eingeschränkt (Dolby Atmos: OFF)",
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
        assert_eq!(blu_ray, Toned::new(Tone::Quiet, "kein bestandener Test"));

        play(&mut model, KnownSource::BluRay);
        let failed = HdmiTestResult::Failed(HdmiFault::Other(4));
        finish(&mut model, HdmiTest::Input, failed);
        let blu_ray = row(&german(&model), "Blu-ray").last_test;
        assert_eq!(blu_ray, Toned::new(Tone::Bad, "nicht bestanden"));
        // A test without a result says nothing about the input.
        let open = HdmiTestResult::None(NoHdmiTestResult::TimedOut);
        finish(&mut model, HdmiTest::Input, open);
        let blu_ray = row(&german(&model), "Blu-ray").last_test;
        assert_eq!(blu_ray.text, "kein bestandener Test");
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

    /// Green in the table of inputs, a warning in the summary: one result, told twice.
    #[test]
    fn an_input_test_the_receiver_did_not_end_is_no_plain_success_in_the_table() {
        let mut model = opened(state());
        ask(&mut model, HdmiTest::Input);
        let run = HdmiTestRun {
            is_ended: false,
            ..run_of(KnownSource::MediaPlayer, HdmiTestResult::Passed)
        };
        model.hdmi_diagnostics.finish(Ok(run));
        for language in Language::ALL {
            let name = model.source_name(KnownSource::MediaPlayer.token());
            let not_ended = tr(language, Text::HdmiTestNotEnded);
            let view = view(&model, language);
            let row = view.inputs.iter().find(|row| row.name == name);
            let shown = &row.expect("its row").last_test;
            assert_eq!(shown.tone, Tone::Warning);
            let report = report(&model, language);
            assert_eq!(report.matches(not_ended).count(), 2, "{report}");
        }
    }

    /// The source changed between the click and the start: the result belongs to the one tested.
    #[test]
    fn a_result_is_told_for_the_source_that_was_tested() {
        let mut model = opened(state());
        ask(&mut model, HdmiTest::Video);
        play(&mut model, KnownSource::BluRay);
        let run = run_of(KnownSource::BluRay, HdmiTestResult::Passed);
        model.hdmi_diagnostics.finish(Ok(run));
        let passed = Toned::new(Tone::Good, "Blu-ray: Bestanden");
        assert_eq!(result(&german(&model), HdmiTest::Video), passed);
    }

    /// Another TV that tells no version stood there with the one of the TV before.
    #[test]
    fn a_new_search_without_a_version_forgets_the_old_one() {
        let mut model = opened(state());
        passed_input(&mut model);
        assert!(!model.hdmi_diagnostics.television_hdcp.is_empty());
        finish(&mut model, HdmiTest::Video, HdmiTestResult::Passed);
        assert!(
            !model.hdmi_diagnostics.television_hdcp.is_empty(),
            "not asked"
        );
        ask(&mut model, HdmiTest::Input);
        let run = HdmiTestRun {
            television_hdcp: Some(BTreeMap::new()),
            ..run_of(KnownSource::MediaPlayer, HdmiTestResult::Passed)
        };
        model.hdmi_diagnostics.finish(Ok(run));
        assert!(model.hdmi_diagnostics.television_hdcp.is_empty());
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
        let connection = ConnectionState::Disconnected;
        model.apply(&Event::Connection(connection), || unreachable!());
        model.hdmi_diagnostics.reads.open();
        assert_eq!(model.take_hdmi_diagnostics_read(), None, "offline");
    }

    pub(super) fn answers_as(model: &mut DeviceModel, serial: &str) {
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
            "\nHinweise\n- Game ist eingeschränkt (Dolby Atmos: OFF)\n",
            "\nTests\nBildtest: Noch nicht geprüft\n",
            "\nEingang testen: Media Player: Bestanden. Eingang 4K60",
            "\nKabel testen: Noch nicht geprüft\n",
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

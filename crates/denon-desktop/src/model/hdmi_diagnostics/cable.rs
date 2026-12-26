//! The cable test in the HDMI diagnostics: what came of it, and the settings it left to put back.

use std::collections::BTreeMap;

use denon_core::{
    CableRate, CableTestFailure, CableTestRecord, CableTestRestore, CableTestRun, Error,
    HdmiDifference, HdmiList, HdmiSetting, HdmiTestRefusal, SignalFormat, check_cable_test,
};

use super::{
    Diagnosis, HdmiDiagnostics, LIST_SEPARATOR, Naming, Running, Tone, Toned, UNKNOWN,
    maximum_text, no_result_text,
};
use crate::model::device::DeviceModel;
use crate::model::hdmi::{HdmiSettingKind, value_text};
use crate::settings::KeptCableTest;
use crate::text::{Language, Text, carries_up_to, choose_format_again, old_settings};

/// What came of asking for a cable test.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Attempt {
    Run(CableTestRun),
    /// The settings before it could not be read; the reason where one is known.
    Refused(Option<HdmiTestRefusal>),
    /// They could not be kept on the disk.
    NotKept,
}

#[derive(Debug, Clone, Default)]
pub(super) struct CableTests {
    attempt: Option<Attempt>,
    /// The settings from before a cable test that were not read as right since.
    left: Option<KeptCableTest>,
    /// What came of the last try to put them back, unless it worked.
    failed_restore: Option<CableTestRestore>,
    /// The file did not lose the entry it should have.
    could_not_forget: bool,
    /// Asked before the settings left are given up.
    keep_question: Option<KeepQuestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct KeepQuestion {
    /// `None` when they could not be read.
    differences: Option<Vec<HdmiDifference>>,
}

impl CableTests {
    pub fn was_tried(&self) -> bool {
        self.attempt.is_some()
    }

    /// The result; what is left belongs to the record on the disk, which is offered again.
    pub fn into_results(self) -> Self {
        Self {
            attempt: self.attempt,
            ..Self::default()
        }
    }
}

/// The row of the cable test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CableView {
    pub is_usable: bool,
    /// The result in one sentence, or what the test does.
    pub result: Toned,
    /// The rates that passed and those that did not, as lists, and why the source playing now
    /// cannot be tested.
    pub details: Vec<Toned>,
    /// The TV has no picture until its cable is back.
    pub reminder: Option<&'static str>,
}

/// The settings still to be put back after a cable test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftSettings {
    pub text: String,
    /// The buttons there are, each with whether it can be used now.
    pub put_back: Option<bool>,
    pub keep: Option<bool>,
}

impl HdmiDiagnostics {
    pub fn start_cable_test(&mut self) {
        self.running = Some(Running::Cable);
    }

    /// Whether HDMI settings are changed, put back or compared with the old ones now. One the user
    /// chose in between would be taken for one still wrong.
    pub fn moves_settings(&self) -> bool {
        matches!(
            self.running,
            Some(Running::Cable | Running::Restore | Running::Compare)
        )
    }

    /// Whether the cable test asked for still has its receiver.
    pub fn runs_cable_test(&self) -> bool {
        self.running == Some(Running::Cable)
    }

    pub fn finish_cable_test(&mut self, result: Result<CableTestRun, Error>) {
        let attempt = match result {
            Ok(run) => Attempt::Run(run),
            Err(Error::HdmiTestRefused(refusal)) => Attempt::Refused(Some(refusal)),
            Err(_) => Attempt::Refused(None),
        };
        self.end_cable_test(attempt);
    }

    /// The test was not started, as its old settings would be lost with this application.
    pub fn cable_test_not_kept(&mut self) {
        self.end_cable_test(Attempt::NotKept);
    }

    fn end_cable_test(&mut self, attempt: Attempt) {
        // Another receiver answered meanwhile.
        if !self.runs_cable_test() {
            return;
        }
        self.running = None;
        if let Attempt::Run(run) = &attempt {
            self.cable.failed_restore = failed(run.restore);
        }
        self.cable.attempt = Some(attempt);
        self.reads.repeat();
    }

    pub fn start_restore(&mut self) {
        self.running = Some(Running::Restore);
        self.cable.could_not_forget = false;
    }

    /// The cable test ends without a word: what is left of an earlier one says why.
    pub fn abandon_cable_test(&mut self) {
        if self.runs_cable_test() {
            self.running = None;
        }
    }

    pub fn could_not_forget(&mut self) {
        self.cable.could_not_forget = true;
    }

    /// Whether the user may give up the settings left: only once they did not come back or when
    /// they never can.
    pub fn may_keep(&self) -> bool {
        let cable = &self.cable;
        let is_restorable = |left: &KeptCableTest| {
            let record = left.record.as_ref();
            record.is_some_and(CableTestRecord::is_restorable)
        };
        let has_failed = cable.failed_restore.is_some() || cable.could_not_forget;
        cable
            .left
            .as_ref()
            .is_some_and(|left| has_failed || !is_restorable(left))
    }

    /// Reads what differs before the question.
    pub fn start_comparison(&mut self) {
        self.running = Some(Running::Compare);
        self.cable.could_not_forget = false;
    }

    pub fn finish_comparison(&mut self, result: Result<Vec<HdmiDifference>, Error>) {
        if self.running == Some(Running::Compare) {
            self.running = None;
            self.ask_to_keep(result.ok());
        }
    }

    pub fn ask_to_keep(&mut self, differences: Option<Vec<HdmiDifference>>) {
        self.cable.keep_question = Some(KeepQuestion { differences });
    }

    /// Ends the question; whether there was one.
    pub fn end_keep_question(&mut self) -> bool {
        self.cable.keep_question.take().is_some()
    }

    pub fn finish_restore(&mut self, result: Result<CableTestRestore, Error>) {
        if self.running != Some(Running::Restore) {
            return;
        }
        self.running = None;
        self.cable.failed_restore = failed(result.unwrap_or(CableTestRestore::NotRead));
        self.reads.repeat();
    }

    pub fn left_settings(&self) -> Option<&KeptCableTest> {
        self.cable.left.as_ref()
    }

    pub fn set_left_settings(&mut self, left: Option<KeptCableTest>) {
        if self.cable.left.is_some() {
            // Asked and tried for the ones before.
            self.cable.failed_restore = None;
            self.cable.could_not_forget = false;
            self.cable.keep_question = None;
        }
        self.cable.left = left;
    }
}

fn failed(restore: CableTestRestore) -> Option<CableTestRestore> {
    let leaves_something = matches!(
        restore,
        CableTestRestore::Different | CableTestRestore::NotRead
    );
    leaves_something.then_some(restore)
}

/// What the window and the card say while settings are left; nothing during the test itself.
pub fn left_settings(model: &DeviceModel, language: Language) -> Option<LeftSettings> {
    let diagnosis = Diagnosis {
        model,
        language,
        naming: Naming::User,
    };
    diagnosis.left_settings()
}

/// The note for the whole device, wherever the card is.
pub fn left_notice(model: &DeviceModel) -> Option<Text> {
    let diagnostics = &model.hdmi_diagnostics;
    let left = diagnostics
        .left_settings()
        .filter(|_| !diagnostics.runs_cable_test())?;
    Some(match left.record {
        Some(_) => Text::HdmiLeftNotice,
        None => Text::HdmiUnreadableNotice,
    })
}

/// What the user is asked before the settings left are given up.
pub fn keep_question(model: &DeviceModel, language: Language) -> Option<String> {
    let diagnosis = Diagnosis {
        model,
        language,
        naming: Naming::User,
    };
    diagnosis.keep_question()
}

impl Diagnosis<'_> {
    fn keep_question(&self) -> Option<String> {
        let cable = &self.model.hdmi_diagnostics.cable;
        let question = cable.keep_question.as_ref()?;
        let left = cable.left.as_ref()?;
        let what = match (&left.record, &question.differences) {
            (None, _) => self.word(Text::HdmiLeftUnreadable).to_owned(),
            (Some(record), None) => {
                let unread = self.word(Text::HdmiKeepNotRead);
                format!("{} {unread}", self.old_settings(record))
            }
            (Some(_), Some(differences)) if differences.is_empty() => {
                self.word(Text::HdmiKeepNoDifference).to_owned()
            }
            (Some(_), Some(differences)) => self.difference_lines(differences),
        };
        let ask = self.word(Text::HdmiKeepQuestion);
        let consequence = self.word(Text::HdmiKeepConsequence);
        Some(format!("{ask}\n\n{what}\n\n{consequence}"))
    }

    /// One line each, `Media Player: 4K/8K-Format Erweitert → eigene Einstellung`.
    fn difference_lines(&self, differences: &[HdmiDifference]) -> String {
        let lines = differences.iter().map(|difference| {
            let source = self.source_name(difference.source);
            let (name, value) = self.setting_text(difference.setting);
            let now = difference.now.as_deref().map(&value);
            let now = now.unwrap_or(UNKNOWN.to_owned());
            format!("{source}: {name} {} → {now}", value(&difference.before))
        });
        lines.collect::<Vec<String>>().join("\n")
    }

    /// The name of a setting and how its value is written.
    fn setting_text(&self, setting: HdmiSetting) -> (&'static str, impl Fn(&str) -> String) {
        let language = self.language;
        let name = match setting {
            HdmiSetting::SignalFormat => self.word(Text::SignalFormatLabel),
            HdmiSetting::Hdcp => self.word(Text::HdcpLabel),
            HdmiSetting::List(HdmiList::Hdcp) => self.word(Text::HdmiHdcpLimit),
            HdmiSetting::List(list) => self.limit_name(list),
        };
        let value = move |token: &str| match setting {
            HdmiSetting::SignalFormat => value_text(language, HdmiSettingKind::SignalFormat, token),
            HdmiSetting::Hdcp => value_text(language, HdmiSettingKind::Hdcp, token),
            HdmiSetting::List(HdmiList::MaximumResolution) => maximum_text(language, token),
            HdmiSetting::List(_) => token.to_owned(),
        };
        (name, value)
    }

    fn old_settings(&self, record: &CableTestRecord) -> String {
        let unknown = || UNKNOWN.to_owned();
        let format = record.format().map_or_else(unknown, |format| {
            value_text(self.language, HdmiSettingKind::SignalFormat, format.token())
        });
        let source = record.source().map(|source| self.source_name(source));
        let maximum = record.maximum();
        let maximum = maximum.map_or_else(unknown, |word| maximum_text(self.language, word));
        let source = source.unwrap_or_else(unknown);
        old_settings(self.language, &source, &format, &maximum)
    }

    fn restore_note(&self, record: Option<&CableTestRecord>) -> Option<String> {
        let diagnostics = &self.model.hdmi_diagnostics;
        let word = |text: Text| Some(self.word(text).to_owned());
        match diagnostics.running {
            Some(Running::Restore) => return word(Text::HdmiPuttingBack),
            Some(Running::Compare) => return word(Text::HdmiComparing),
            _ => {}
        }
        if diagnostics.cable.could_not_forget {
            return word(Text::HdmiCouldNotForget);
        }
        if diagnostics.cable.failed_restore? != CableTestRestore::Different {
            return word(Text::HdmiRestoreNotRead);
        }
        let failed = word(Text::HdmiRestoreFailed)?;
        // The card offers no custom format.
        let format = record.and_then(CableTestRecord::format);
        let format = format.filter(SignalFormat::is_settable);
        let source = record.and_then(CableTestRecord::source);
        let Some((source, format)) = source.zip(format) else {
            return Some(failed);
        };
        let format = value_text(self.language, HdmiSettingKind::SignalFormat, format.token());
        let advice = choose_format_again(self.language, &self.source_name(source), &format);
        Some(format!("{failed} {advice}"))
    }

    pub(super) fn left_settings(&self) -> Option<LeftSettings> {
        let diagnostics = &self.model.hdmi_diagnostics;
        let left = diagnostics.left_settings()?;
        if diagnostics.runs_cable_test() {
            return None;
        }
        let record = left.record.as_ref();
        let mut parts = match record {
            Some(record) => {
                let left = self.word(Text::HdmiSettingLeft).to_owned();
                vec![left, self.old_settings(record)]
            }
            None => vec![self.word(Text::HdmiLeftUnreadable).to_owned()],
        };
        parts.extend(self.restore_note(record));
        let is_free = !diagnostics.is_running();
        Some(LeftSettings {
            text: parts.join(" "),
            put_back: record.map(|_| is_free && self.model.can_control()),
            keep: diagnostics.may_keep().then_some(is_free),
        })
    }

    pub(super) fn cable(&self) -> CableView {
        let model = self.model;
        let diagnostics = &model.hdmi_diagnostics;
        let capabilities = model.capabilities.as_ref();
        let checked = check_cable_test(model.connection, &model.state, capabilities);
        let has_left = diagnostics.cable.left.is_some();
        let mut view = CableView {
            is_usable: checked.is_ok() && !has_left && !diagnostics.is_running(),
            result: Toned::new(Tone::Quiet, self.word(Text::HdmiCableExplained)),
            details: Vec::new(),
            reminder: None,
        };
        if diagnostics.runs_cable_test() {
            view.result = Toned::new(Tone::Plain, self.word(Text::HdmiCableRunning));
            return view;
        }
        // The other reasons hold for every test and stand above them.
        let refusal = match checked {
            Err(refusal @ HdmiTestRefusal::FormatNotRestorable(_)) => Some(refusal),
            _ => None,
        };
        let refusal = refusal.map(|refusal| Toned::new(Tone::Warning, self.refusal_text(refusal)));
        let Some(attempt) = &diagnostics.cable.attempt else {
            if has_left {
                let first = self.word(Text::HdmiCablePutBackFirst);
                view.result = Toned::new(Tone::Quiet, first);
            } else if let Some(refusal) = refusal {
                view.result = refusal;
            }
            return view;
        };
        view.result = self.cable_result(attempt);
        if let Attempt::Run(run) = attempt
            && let Ok(rates) = &run.result
        {
            view.details = self.rate_lists(rates);
        }
        view.details
            .extend(refusal.filter(|refusal| *refusal != view.result));
        view.reminder = Some(self.word(Text::HdmiCableTelevisionBack));
        view
    }

    fn cable_result(&self, attempt: &Attempt) -> Toned {
        let warning = |text: &str| Toned::new(Tone::Warning, text);
        let not_started = self.word(Text::HdmiTestNotStarted);
        let refused = |refusal: Option<HdmiTestRefusal>| {
            let reason = refusal.map(|refusal| self.refusal_text(refusal));
            warning(reason.as_deref().unwrap_or(not_started))
        };
        let run = match attempt {
            Attempt::Run(run) => run,
            Attempt::Refused(refusal) => return refused(*refusal),
            Attempt::NotKept => return warning(self.word(Text::HdmiCableNotKept)),
        };
        let mut result = match &run.result {
            Ok(rates) => self.best_rate(rates),
            Err(CableTestFailure::NotStarted(refusal)) => refused(*refusal),
            Err(CableTestFailure::NoResult(reason)) => warning(self.word(no_result_text(*reason))),
        };
        if !run.is_ended {
            let not_ended = self.word(Text::HdmiTestNotEnded);
            result.text = format!("{}. {not_ended}", result.text);
            if result.tone == Tone::Good {
                result.tone = Tone::Warning;
            }
        }
        result
    }

    /// A slower rate that failed below the best one is unusual enough to stand out.
    fn best_rate(&self, rates: &BTreeMap<CableRate, bool>) -> Toned {
        let mut slower = rates.iter().skip_while(|(_, is_passed)| !**is_passed);
        let Some((best, _)) = slower.next() else {
            return Toned::new(Tone::Bad, self.word(Text::HdmiCableNothingPassed));
        };
        let tone = if slower.all(|(_, is_passed)| *is_passed) {
            Tone::Good
        } else {
            Tone::Warning
        };
        Toned::new(tone, carries_up_to(self.language, rate_name(*best)))
    }

    fn rate_lists(&self, rates: &BTreeMap<CableRate, bool>) -> Vec<Toned> {
        let list = |heading: Text, wanted: bool| {
            let names = rates.iter().filter(|(_, is_passed)| **is_passed == wanted);
            let names: Vec<&str> = names.map(|(rate, _)| rate_name(*rate)).collect();
            let text = format!("{}: {}", self.word(heading), names.join(LIST_SEPARATOR));
            (!names.is_empty()).then(|| Toned::new(Tone::Quiet, text))
        };
        let passed = list(Text::HdmiTestPassed, true);
        let failed = list(Text::HdmiCableNotPassed, false);
        passed.into_iter().chain(failed).collect()
    }
}

/// The same in both languages.
fn rate_name(rate: CableRate) -> &'static str {
    match rate {
        CableRate::Gigabits40 => "8K\u{a0}(40\u{a0}Gbit/s)",
        CableRate::Gigabits32 => "8K\u{a0}(32\u{a0}Gbit/s)",
        CableRate::Gigabits24 => "8K\u{a0}(24\u{a0}Gbit/s)",
        CableRate::Gigabits18 => "4K\u{a0}(18\u{a0}Gbit/s)",
        CableRate::Gigabits9 => "4K\u{a0}(9\u{a0}Gbit/s)",
        CableRate::Lines1080 => "1080p",
        CableRate::Lines720 => "720p",
        CableRate::Lines480 => "480p",
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{ConnectionState, HdcpSetting, KnownSource, NO_RESOLUTION, NoHdmiTestResult};

    use super::super::tests::{MODEL, answers_as, opened, play, snapshot, state};
    use super::super::{DiagnosticsView, report, view};
    use super::*;
    use crate::model::action::{Action, Origin, Outcome};
    use crate::text::carries_up_to;

    /// The media player had this format and maximum resolution.
    fn record(format: &str, maximum: &str) -> KeptCableTest {
        let text = format!(
            "source = \"MPLAY\"
[receiver]
mac = \"0123456789abcdef\"
[settings.limits]
[settings.formats]
MPLAY = \"{format}\"
[settings.hdcp]
[settings.lists.hdmi_maximum_resolutions]
MPLAY = \"{maximum}\"
"
        );
        let record = toml::from_str(&text).expect("a record");
        KeptCableTest::new(&record).expect("an entry")
    }

    /// The rates in the receiver's order, `+` passed.
    fn rates(marks: &str) -> BTreeMap<CableRate, bool> {
        let marks = marks.chars().map(|mark| mark == '+');
        CableRate::ALL.into_iter().zip(marks).collect()
    }

    fn run_of(result: Result<BTreeMap<CableRate, bool>, CableTestFailure>) -> CableTestRun {
        CableTestRun {
            result,
            is_ended: true,
            restore: CableTestRestore::Done,
        }
    }

    fn ask(model: &mut DeviceModel, action: Action) -> Outcome {
        model.submit(&action, Origin::Click, 0.0, "12:00:00", false)
    }

    fn finished(run: CableTestRun) -> DeviceModel {
        let mut model = opened(state());
        let asked = ask(&mut model, Action::TestHdmiCable);
        assert_eq!(asked, Outcome::PrepareCableTest);
        model.hdmi_diagnostics.finish_cable_test(Ok(run));
        model
    }

    fn with_left(format: &str, maximum: &str) -> DeviceModel {
        let mut model = opened(state());
        let left = Some(record(format, maximum));
        model.hdmi_diagnostics.set_left_settings(left);
        model
    }

    fn german(model: &DeviceModel) -> DiagnosticsView {
        view(model, Language::German)
    }

    fn left_text(model: &DeviceModel) -> String {
        german(model).left.expect("settings left").text
    }

    #[test]
    fn the_result_is_one_sentence_with_the_rates_below() {
        let model = finished(run_of(Ok(rates("---+++++"))));
        let cable = german(&model).cable;
        let best = "Schafft bis 4K\u{a0}(18\u{a0}Gbit/s)";
        assert_eq!(cable.result, Toned::new(Tone::Good, best));
        let lists: Vec<&str> = cable
            .details
            .iter()
            .map(|list| list.text.as_str())
            .collect();
        assert_eq!(
            lists,
            [
                "Bestanden: 4K\u{a0}(18\u{a0}Gbit/s), 4K\u{a0}(9\u{a0}Gbit/s), 1080p, 720p, 480p",
                "Nicht bestanden: 8K\u{a0}(40\u{a0}Gbit/s), 8K\u{a0}(32\u{a0}Gbit/s), 8K\u{a0}(24\u{a0}Gbit/s)",
            ]
        );
        let reminder = "Jetzt das TV-Kabel wieder in MONITOR 1 stecken.";
        assert_eq!(cable.reminder, Some(reminder));
        let english = view(&model, Language::English).cable;
        let expected = carries_up_to(Language::English, "4K\u{a0}(18\u{a0}Gbit/s)");
        assert_eq!(english.result.text, expected);
        assert_eq!(expected, "Carries up to 4K\u{a0}(18\u{a0}Gbit/s)");
    }

    #[test]
    fn a_cable_that_passes_nothing_or_with_a_gap_stands_out() {
        let nothing = german(&finished(run_of(Ok(rates("--------"))))).cable;
        let text = "Keine Stufe bestanden. Steckt das Kabel richtig?";
        assert_eq!(nothing.result, Toned::new(Tone::Bad, text));
        assert_eq!(nothing.details.len(), 1, "no empty list");
        assert!(nothing.reminder.is_some());
        let gap = german(&finished(run_of(Ok(rates("---+-+++"))))).cable;
        assert_eq!(gap.result.tone, Tone::Warning);
        let all = german(&finished(run_of(Ok(rates("++++++++"))))).cable;
        assert_eq!(all.result.tone, Tone::Good);
        assert_eq!(all.details.len(), 1);
    }

    #[test]
    fn a_cable_test_without_a_result_says_why() {
        let started = NoHdmiTestResult::Disconnected;
        for (failure, text) in [
            (
                CableTestFailure::NoResult(started),
                Text::HdmiTestDisconnected,
            ),
            (
                CableTestFailure::NotStarted(Some(HdmiTestRefusal::OtherSockets)),
                Text::HdmiTestOtherSockets,
            ),
            (CableTestFailure::NotStarted(None), Text::HdmiTestNotStarted),
        ] {
            let cable = german(&finished(run_of(Err(failure)))).cable;
            let expected = Toned::new(Tone::Warning, crate::text::tr(Language::German, text));
            assert_eq!(cable.result, expected);
            assert!(cable.details.is_empty() && cable.reminder.is_some());
        }
        let mut model = opened(state());
        ask(&mut model, Action::TestHdmiCable);
        model.hdmi_diagnostics.cable_test_not_kept();
        let text = german(&model).cable.result.text;
        assert!(text.starts_with("Nicht gestartet: "), "{text}");
        let unended = CableTestRun {
            is_ended: false,
            ..run_of(Ok(rates("---+++++")))
        };
        let result = german(&finished(unended)).cable.result;
        assert_eq!(result.tone, Tone::Warning);
        let text = result.text;
        let expected = ". Der Receiver hat das Ende";
        assert!(
            text.contains(expected),
            "the result and what is wrong: {text}"
        );
    }

    #[test]
    fn a_source_whose_format_the_app_cannot_set_is_named_beside_the_button() {
        let mut model = opened(state());
        let player = model.state.sources.get_mut("MPLAY").expect("a source");
        player.signal_format = Some(SignalFormat::parse("8KE"));
        let shown = german(&model);
        assert!(!shown.cable.is_usable && shown.tests_usable);
        assert_eq!(shown.cable.result.tone, Tone::Warning);
        let text = &shown.cable.result.text;
        assert!(text.starts_with("Mit Media Player geht der"), "{text}");
        assert_eq!(ask(&mut model, Action::TestHdmiCable), Outcome::Dropped);
        play(&mut model, KnownSource::Cd);
        let text = view(&model, Language::English).cable.result.text;
        assert!(text.contains("does not work with CD"), "{text}");
        // Beside the result of another source, too.
        let mut model = finished(run_of(Ok(rates("---+++++"))));
        play(&mut model, KnownSource::Cd);
        let cable = german(&model).cable;
        assert_eq!(cable.result.tone, Tone::Good);
        let last = cable.details.last().expect("a reason");
        assert!(last.text.starts_with("Mit CD geht der"), "{last:?}");
    }

    #[test]
    fn a_running_cable_test_locks_everything_and_needs_no_picture() {
        let mut state = state();
        state.signal.input_resolution = Some(NO_RESOLUTION.to_owned());
        let mut model = opened(state);
        let shown = german(&model);
        assert!(shown.cable.is_usable && !shown.tests_usable);
        assert_eq!(shown.cable.result.tone, Tone::Quiet);
        ask(&mut model, Action::TestHdmiCable);
        let shown = german(&model);
        assert!(shown.is_locked && !shown.cable.is_usable);
        assert!(shown.cable.result.text.starts_with("Test läuft"));
        for action in [Action::TestHdmiCable, Action::PutHdmiSettingsBack] {
            assert_eq!(ask(&mut model, action), Outcome::Dropped);
        }
        for change in [
            (|model| play(model, KnownSource::Network)) as fn(&mut DeviceModel),
            |model| model.state.main.power = Some(false),
            |model| model.connection = ConnectionState::Disconnected,
        ] {
            let mut model = opened(super::super::tests::state());
            change(&mut model);
            assert!(!german(&model).cable.is_usable);
            assert_eq!(ask(&mut model, Action::TestHdmiCable), Outcome::Dropped);
        }
    }

    #[test]
    fn settings_left_are_named_with_their_old_values_and_block_the_next_test() {
        let mut model = with_left("ENH", "4K18G");
        assert_eq!(
            left_text(&model),
            "Nach einem Kabeltest ist noch eine Einstellung zurückzustellen. Vorher bei Media Player: 4K/8K-Format Erweitert, max. Auflösung 4K\u{a0}(18\u{a0}Gbit/s)."
        );
        let english = left_settings(&model, Language::English).expect("on the card, too");
        assert!(english.text.starts_with("After a cable test, "));
        assert_eq!((english.put_back, english.keep), (Some(true), None));
        let cable = german(&model).cable;
        assert!(!cable.is_usable);
        assert!(cable.result.text.starts_with("Geht erst wieder"));
        assert_eq!(ask(&mut model, Action::TestHdmiCable), Outcome::Dropped);

        let left = record("ENH", "4K18G").record.expect("readable");
        let left = Box::new(left);
        let asked = ask(&mut model, Action::PutHdmiSettingsBack);
        assert_eq!(asked, Outcome::PutHdmiSettingsBack(left));
        let shown = german(&model);
        assert!(shown.is_locked && shown.left.expect("still left").put_back == Some(false));
        assert!(left_text(&model).ends_with("Wird zurückgestellt…"));
        let again = ask(&mut model, Action::PutHdmiSettingsBack);
        assert_eq!(again, Outcome::Dropped);
        let done = Ok(CableTestRestore::Done);
        model.hdmi_diagnostics.finish_restore(done);
        model.hdmi_diagnostics.set_left_settings(None);
        let shown = german(&model);
        assert!(shown.left.is_none() && !shown.is_locked && shown.cable.is_usable);
    }

    /// Putting back took a value chosen meanwhile for one still wrong, and overwrote it.
    #[test]
    fn hdmi_settings_wait_while_a_cable_test_or_its_undoing_moves_them() {
        let sets = [
            Action::SetHdcp {
                source: KnownSource::MediaPlayer,
                setting: HdcpSetting::Hdcp14,
            },
            Action::SetSignalFormat {
                source: KnownSource::MediaPlayer,
                format: SignalFormat::Standard,
            },
        ];
        let restoring = || {
            let mut model = with_left("ENH", "4K18G");
            ask(&mut model, Action::PutHdmiSettingsBack);
            model
        };
        let testing = || {
            let mut model = opened(state());
            ask(&mut model, Action::TestHdmiCable);
            model
        };
        for set in sets {
            for mut model in [restoring(), testing()] {
                assert_eq!(ask(&mut model, set.clone()), Outcome::Dropped, "{set:?}");
            }
            let mut model = restoring();
            let done = Ok(CableTestRestore::Done);
            model.hdmi_diagnostics.finish_restore(done);
            assert_ne!(ask(&mut model, set.clone()), Outcome::Dropped, "{set:?}");
        }
    }

    #[test]
    fn settings_left_cannot_be_put_back_offline() {
        let mut model = with_left("STD", "NO");
        model.connection = ConnectionState::Disconnected;
        let left = german(&model).left.expect("still said");
        assert_eq!(left.put_back, Some(false));
        let asked = ask(&mut model, Action::PutHdmiSettingsBack);
        assert_eq!(asked, Outcome::Dropped);
    }

    #[test]
    fn a_failed_restore_says_what_to_do() {
        let choose = "erst ein anderes 4K/8K-Format und dann wieder „Erweitert“ einzustellen.";
        for (format, result, expected) in [
            ("ENH", Ok(CableTestRestore::Different), choose),
            // The card offers no custom one.
            (
                "CTM",
                Ok(CableTestRestore::Different),
                "Bitte noch einmal versuchen.",
            ),
            (
                "ENH",
                Ok(CableTestRestore::NotRead),
                "nicht geantwortet. Bitte noch einmal versuchen.",
            ),
            (
                "ENH",
                Err(Error::Shutdown),
                "nicht geantwortet. Bitte noch einmal versuchen.",
            ),
        ] {
            let mut model = with_left(format, "NO");
            ask(&mut model, Action::PutHdmiSettingsBack);
            model.hdmi_diagnostics.finish_restore(result);
            let text = left_text(&model);
            assert!(text.ends_with(expected), "{text}");
            let left = german(&model).left.expect("left");
            assert_eq!((left.put_back, left.keep), (Some(true), Some(true)));
        }
        // Right after the test, too.
        let failed = CableTestRun {
            restore: CableTestRestore::Different,
            ..run_of(Ok(rates("---+++++")))
        };
        let mut model = finished(failed);
        let left = Some(record("ENH", "4K18G"));
        model.hdmi_diagnostics.set_left_settings(left);
        assert!(left_text(&model).ends_with(choose));
        assert_eq!(german(&model).cable.result.tone, Tone::Good);
    }

    #[test]
    fn the_report_holds_the_cable_test_and_what_is_left() {
        let mut model = finished(run_of(Ok(rates("---+++++"))));
        let left = Some(record("ENH", "4K18G"));
        model.hdmi_diagnostics.set_left_settings(left);
        let info = model.state.sources.get_mut("MPLAY").expect("a source");
        info.name = Some("Uncle's box".to_owned());
        let text = report(&model, Language::German);
        for expected in [
            "\nKabel testen: Schafft bis 4K\u{a0}(18\u{a0}Gbit/s)\nBestanden: 4K",
            "\nNicht bestanden: 8K",
            "zurückzustellen. Vorher bei Media Player: 4K/8K-Format Erweitert",
        ] {
            assert!(text.contains(expected), "{expected:?} in\n{text}");
        }
        for personal in ["0123456789abcdef", "Uncle"] {
            assert!(!text.contains(personal), "{personal:?} in\n{text}");
        }
    }

    #[test]
    fn a_cable_result_belongs_to_its_receiver() {
        let mut model = finished(run_of(Ok(rates("---+++++"))));
        answers_as(&mut model, "one");
        model
            .hdmi_diagnostics
            .set_left_settings(Some(record("ENH", "NO")));
        let carried = model.take_history();
        let mut same = DeviceModel::from_snapshot("Same", snapshot(state(), MODEL));
        answers_as(&mut same, "one");
        same.continue_history(carried);
        assert_eq!(german(&same).cable.result.tone, Tone::Good);
        assert!(
            german(&same).left.is_none(),
            "the file tells that, not the model before"
        );

        same.hdmi_diagnostics
            .set_left_settings(Some(record("ENH", "NO")));
        ask(&mut same, Action::PutHdmiSettingsBack);
        answers_as(&mut same, "two");
        let late = Ok(CableTestRestore::Different);
        same.hdmi_diagnostics.finish_restore(late);
        let shown = german(&same);
        assert!(shown.left.is_none() && !shown.is_locked);
        assert_eq!(shown.cable.result.tone, Tone::Quiet);
    }

    /// After a try to put the settings back that did not work.
    fn with_failed_restore() -> DeviceModel {
        let mut model = with_left("ENH", "4K18G");
        ask(&mut model, Action::PutHdmiSettingsBack);
        let failed = Ok(CableTestRestore::Different);
        model.hdmi_diagnostics.finish_restore(failed);
        model
    }

    fn question(model: &DeviceModel) -> String {
        keep_question(model, Language::German).expect("a question")
    }

    #[test]
    fn keeping_the_settings_is_offered_after_a_failure_only_and_asks_first() {
        let mut model = with_left("ENH", "4K18G");
        assert_eq!(german(&model).left.expect("left").keep, None);
        let asked = ask(&mut model, Action::AskToKeepHdmiSettings);
        assert_eq!(asked, Outcome::Dropped);

        let mut model = with_failed_restore();
        let left = record("ENH", "4K18G");
        let readable = Box::new(left.record.clone().expect("readable"));
        let asked = ask(&mut model, Action::AskToKeepHdmiSettings);
        assert_eq!(asked, Outcome::CompareHdmiSettings(readable));
        assert!(german(&model).is_locked);
        assert_eq!(german(&model).left.expect("left").keep, Some(false));
        assert_eq!(keep_question(&model, Language::German), None);
        for action in [Action::KeepHdmiSettings, Action::PutHdmiSettingsBack] {
            assert_eq!(ask(&mut model, action), Outcome::Dropped);
        }
        let difference = |setting, before: &str, now: Option<&str>| HdmiDifference {
            source: KnownSource::MediaPlayer,
            setting,
            before: before.to_owned(),
            now: now.map(str::to_owned),
        };
        let maximum = HdmiSetting::List(HdmiList::MaximumResolution);
        let differences = vec![
            difference(HdmiSetting::SignalFormat, "ENH", Some("CTM")),
            difference(maximum, "4K18G", Some("NO")),
            difference(HdmiSetting::List(HdmiList::Hdr), "NO", None),
        ];
        model.hdmi_diagnostics.finish_comparison(Ok(differences));
        assert_eq!(
            question(&model),
            "Die HDMI-Einstellungen so lassen, wie sie jetzt sind?\n\nMedia Player: 4K/8K-Format Erweitert → eigene Einstellung\nMedia Player: Max. Auflösung 4K\u{a0}(18\u{a0}Gbit/s) → unbegrenzt\nMedia Player: HDR NO → –\n\nAn den Receiver wird nichts gesendet. Die alten Werte werden vergessen, und der nächste Test nimmt die jetzigen als die alten."
        );
        assert_eq!(ask(&mut model, Action::DropKeepQuestion), Outcome::Dropped);
        assert_eq!(keep_question(&model, Language::German), None);
        assert_eq!(ask(&mut model, Action::KeepHdmiSettings), Outcome::Dropped);

        ask(&mut model, Action::AskToKeepHdmiSettings);
        model.hdmi_diagnostics.finish_comparison(Ok(Vec::new()));
        assert!(question(&model).contains("Was der Test geändert hatte, ist wieder wie vorher."));
        let kept = ask(&mut model, Action::KeepHdmiSettings);
        assert_eq!(kept, Outcome::KeepHdmiSettings(Box::new(left)));
        assert_eq!(keep_question(&model, Language::German), None);
    }

    #[test]
    fn the_question_says_when_the_differences_cannot_be_read() {
        let mut model = with_failed_restore();
        ask(&mut model, Action::AskToKeepHdmiSettings);
        model
            .hdmi_diagnostics
            .finish_comparison(Err(Error::Shutdown));
        let unread = "Was jetzt anders ist, ließ sich nicht lesen.";
        assert!(question(&model).contains(unread));
        assert!(question(&model).contains("Vorher bei Media Player: "));
        ask(&mut model, Action::DropKeepQuestion);
        model.connection = ConnectionState::Disconnected;
        assert_eq!(german(&model).left.expect("left").keep, Some(true));
        let asked = ask(&mut model, Action::AskToKeepHdmiSettings);
        assert_eq!(asked, Outcome::Dropped, "nothing to read from");
        assert!(question(&model).contains(unread));
    }

    /// The question was about the settings of the one before.
    #[test]
    fn another_record_ends_the_question() {
        let mut model = with_failed_restore();
        model.hdmi_diagnostics.ask_to_keep(None);
        let newer = Some(record("STD", "NO"));
        model.hdmi_diagnostics.set_left_settings(newer);
        assert_eq!(keep_question(&model, Language::German), None);
        assert_eq!(ask(&mut model, Action::KeepHdmiSettings), Outcome::Dropped);
        assert_eq!(german(&model).left.expect("left").keep, None);
    }

    #[test]
    fn a_format_the_app_cannot_set_can_be_kept_at_once() {
        let left = german(&with_left("8KE", "NO")).left.expect("left");
        assert_eq!((left.put_back, left.keep), (Some(true), Some(true)));
    }

    #[test]
    fn an_entry_the_file_did_not_lose_is_said() {
        let mut model = with_left("ENH", "4K18G");
        model.hdmi_diagnostics.could_not_forget();
        let left = german(&model).left.expect("left");
        assert!(
            left.text.contains("ließ sich nicht löschen"),
            "{}",
            left.text
        );
        assert_eq!(left.keep, Some(true));
    }

    #[test]
    fn the_device_is_noted_while_something_is_left() {
        let mut model = opened(state());
        assert_eq!(left_notice(&model), None);
        ask(&mut model, Action::TestHdmiCable);
        let left = Some(record("ENH", "4K18G"));
        model.hdmi_diagnostics.set_left_settings(left);
        assert_eq!(left_notice(&model), None, "not during the test");
        model.hdmi_diagnostics.abandon_cable_test();
        assert_eq!(left_notice(&model), Some(Text::HdmiLeftNotice));
    }
}

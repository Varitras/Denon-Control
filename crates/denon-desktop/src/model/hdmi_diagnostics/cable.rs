//! The cable test in the HDMI diagnostics: what came of it, and the settings it left to put back.

use std::collections::BTreeMap;

use denon_core::{
    CableRate, CableTestFailure, CableTestRecord, CableTestRestore, CableTestRun, Error,
    HdmiTestRefusal, SignalFormat, check_cable_test,
};

use super::{
    Diagnosis, HdmiDiagnostics, LIST_SEPARATOR, Naming, Running, Tone, Toned, UNKNOWN,
    maximum_text, no_result_text,
};
use crate::model::device::DeviceModel;
use crate::model::hdmi::{HdmiSettingKind, value_text};
use crate::text::{Language, Text, carries_up_to, settings_left};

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
    left: Option<CableTestRecord>,
    /// What came of the last try to put them back, unless it worked.
    failed_restore: Option<CableTestRestore>,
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
    pub is_usable: bool,
}

impl HdmiDiagnostics {
    pub fn start_cable_test(&mut self) {
        self.running = Some(Running::Cable);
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
    }

    pub fn finish_restore(&mut self, result: Result<CableTestRestore, Error>) {
        if self.running != Some(Running::Restore) {
            return;
        }
        self.running = None;
        self.cable.failed_restore = failed(result.unwrap_or(CableTestRestore::NotRead));
        self.reads.repeat();
    }

    pub fn left_settings(&self) -> Option<&CableTestRecord> {
        self.cable.left.as_ref()
    }

    pub fn set_left_settings(&mut self, left: Option<CableTestRecord>) {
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

impl Diagnosis<'_> {
    pub(super) fn left_settings(&self) -> Option<LeftSettings> {
        let diagnostics = &self.model.hdmi_diagnostics;
        let left = diagnostics.left_settings()?;
        if diagnostics.runs_cable_test() {
            return None;
        }
        let is_running = diagnostics.running == Some(Running::Restore);
        let format = left.format();
        let format_text = format.as_ref().map_or(UNKNOWN.to_owned(), |format| {
            value_text(self.language, HdmiSettingKind::SignalFormat, format.token())
        });
        let source = left.source().map(|source| self.source_name(source));
        let mut text = settings_left(
            self.language,
            source.as_deref().unwrap_or(UNKNOWN),
            &format_text,
            &left.maximum().map_or(UNKNOWN.to_owned(), |maximum| {
                maximum_text(self.language, maximum)
            }),
        );
        let note = if is_running {
            Some(Text::HdmiPuttingBack)
        } else {
            let failure = diagnostics.cable.failed_restore;
            failure.map(|failure| advice(failure, format.as_ref()))
        };
        if let Some(note) = note {
            text = format!("{text} {}", self.word(note));
        }
        Some(LeftSettings {
            text,
            is_usable: self.model.can_control() && !diagnostics.is_running(),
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

/// A custom format is no choice of the card.
fn advice(failure: CableTestRestore, format: Option<&SignalFormat>) -> Text {
    let is_a_choice = format.is_some_and(SignalFormat::is_settable);
    match failure {
        CableTestRestore::Different if is_a_choice => Text::HdmiRestoreChooseFormat,
        CableTestRestore::Different => Text::HdmiRestoreFailed,
        _ => Text::HdmiRestoreNotRead,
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
    use denon_core::{ConnectionState, KnownSource, NO_RESOLUTION, NoHdmiTestResult};

    use super::super::tests::{MODEL, answers_as, opened, play, snapshot, state};
    use super::super::{DiagnosticsView, report, view};
    use super::*;
    use crate::model::action::{Action, Origin, Outcome};
    use crate::text::carries_up_to;

    /// The media player had this format and maximum resolution.
    fn record(format: &str, maximum: &str) -> CableTestRecord {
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
        toml::from_str(&text).expect("a record")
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
        let text = german(&finished(unended)).cable.result.text;
        assert!(
            text.contains(". Der Receiver hat das Ende"),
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
        assert!(english.is_usable);
        let cable = german(&model).cable;
        assert!(!cable.is_usable);
        assert!(cable.result.text.starts_with("Geht erst wieder"));
        assert_eq!(ask(&mut model, Action::TestHdmiCable), Outcome::Dropped);

        let left = Box::new(record("ENH", "4K18G"));
        let asked = ask(&mut model, Action::PutHdmiSettingsBack);
        assert_eq!(asked, Outcome::PutHdmiSettingsBack(left));
        let shown = german(&model);
        assert!(shown.is_locked && !shown.left.expect("still left").is_usable);
        assert!(left_text(&model).ends_with("Wird zurückgestellt…"));
        let again = ask(&mut model, Action::PutHdmiSettingsBack);
        assert_eq!(again, Outcome::Dropped);
        let done = Ok(CableTestRestore::Done);
        model.hdmi_diagnostics.finish_restore(done);
        model.hdmi_diagnostics.set_left_settings(None);
        let shown = german(&model);
        assert!(shown.left.is_none() && !shown.is_locked && shown.cable.is_usable);
    }

    #[test]
    fn settings_left_cannot_be_put_back_offline() {
        let mut model = with_left("STD", "NO");
        model.connection = ConnectionState::Disconnected;
        assert!(!german(&model).left.expect("still said").is_usable);
        let asked = ask(&mut model, Action::PutHdmiSettingsBack);
        assert_eq!(asked, Outcome::Dropped);
    }

    #[test]
    fn a_failed_restore_says_what_to_do() {
        let choose = "4K/8K-Format neu wählen.";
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
            assert!(german(&model).left.expect("left").is_usable);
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
}

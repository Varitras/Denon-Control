//! The running window's link to the receivers: applies what the bridge reports to the device
//! models and turns the user's actions into commands. It knows nothing about egui.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use denon_core::{
    CableTestRecord, CableTestRestore, Command, Configuration, Error, InputDefaults,
    KnownSoundModeCategory, LibrarySection, PlaybackCommand, SetupValueKind,
};

use crate::bridge::{Bridge, BridgeMessage, Delivery, RunningRead, SubmitError};
use crate::model::action::{Outcome, Request, UndoRequest};
use crate::model::device::{
    DeviceModel, DiracDetails, InputSetupDetails, Notice, ReceiverHistory, SpeakerSetupDetails,
};
use crate::model::inputs::reset_history_text;
use crate::model::library::{LibraryChange, LibraryFailure, LibraryView};
use crate::model::pending::RequestId;
use crate::model::setup_overview::{OverviewRead, OverviewScope};
use crate::model::sources::{self, SourcesFailure, SourcesRead};
use crate::model::window_reads::WindowRead;
use crate::settings::{KeptCableTest, forget_cable_test, keep_cable_test, load_cable_tests};

pub struct Session {
    bridge: Bridge,
    /// What the bridge was started with; an edit of `config.toml` is refused once the file
    /// differs from it.
    configuration: Configuration,
    models: Vec<DeviceModel>,
    /// The overview page on its way, by device name.
    overview_reads: BTreeMap<String, RunningRead>,
    /// Where the records of the cable tests are kept.
    folder: PathBuf,
    /// The settings cable tests left to put back, of whichever receiver, as in the file.
    left_settings: Vec<KeptCableTest>,
}

/// A device's name before and after a rename.
pub struct Rename {
    pub from: String,
    pub to: String,
}

impl Session {
    /// One model per configured device the bridge knows, in the file's order.
    /// What cable tests left to put back is read from `folder`.
    pub fn new(bridge: Bridge, configuration: Configuration, folder: PathBuf) -> Self {
        let models = configuration
            .devices
            .iter()
            .filter_map(|device| {
                let snapshot = bridge.snapshot(&device.name)?;
                Some(DeviceModel::from_snapshot(device.name.clone(), snapshot))
            })
            .collect();
        let mut session = Self {
            bridge,
            configuration,
            models,
            overview_reads: BTreeMap::new(),
            folder,
            left_settings: Vec::new(),
        };
        session.read_left_settings();
        session
    }

    /// Keeps what is known when the file cannot be read now.
    fn read_left_settings(&mut self) {
        match load_cable_tests(&self.folder) {
            Ok(left) => self.left_settings = left,
            Err(error) => {
                tracing::warn!(%error, "cannot read what a cable test may have left");
            }
        }
    }

    /// Shows each receiver what a cable test left on it. One that has not told who it is yet
    /// keeps what was shown.
    fn offer_left_settings(&mut self) {
        for model in &mut self.models {
            let Some(identity) = &model.state.identity else {
                continue;
            };
            let mut left = self.left_settings.iter();
            let left = left.find(|left| left.belongs_to(identity));
            if model.hdmi_diagnostics.left_settings() != left {
                model.hdmi_diagnostics.set_left_settings(left.cloned());
            }
        }
    }

    /// Starts the cable test once `record` is safe on the disk.
    fn start_prepared_cable_test(
        &mut self,
        device: &str,
        result: Result<Box<CableTestRecord>, Error>,
    ) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        // Another receiver answered meanwhile.
        if !model.hdmi_diagnostics.runs_cable_test() {
            return;
        }
        let record = match result {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(%device, %error, "cable test not prepared");
                return model.hdmi_diagnostics.finish_cable_test(Err(error));
            }
        };
        let kept = match keep_cable_test(&self.folder, &record) {
            Ok(kept) => kept,
            Err(error) => {
                tracing::warn!(%device, %error, "HDMI settings not kept, so no cable test");
                return self.cable_test_not_kept(device);
            }
        };
        self.left_settings.push(kept);
        if let Err(error) = self.bridge.run_cable_test(device, record.clone()) {
            tracing::warn!(%device, ?error, "cable test not handed to the bridge");
            let result = Err(Error::Shutdown);
            model.hdmi_diagnostics.finish_cable_test(result);
            self.settle(device, &record, CableTestRestore::NothingSent);
        }
    }

    /// An earlier test may have left something the window did not know of; that then says why.
    fn cable_test_not_kept(&mut self, device: &str) {
        self.read_left_settings();
        self.offer_left_settings();
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        if model.hdmi_diagnostics.left_settings().is_some() {
            return model.hdmi_diagnostics.abandon_cable_test();
        }
        model.hdmi_diagnostics.cable_test_not_kept();
    }

    /// Drops `record` once its settings were read as right, or were never touched.
    fn settle(&mut self, device: &str, record: &CableTestRecord, restore: CableTestRestore) {
        let is_settled = matches!(
            restore,
            CableTestRestore::Done | CableTestRestore::NothingSent
        );
        let mut left = self.left_settings.iter();
        let kept = left.find(|left| left.record.as_ref() == Some(record));
        if let Some(kept) = kept.filter(|_| is_settled).cloned() {
            self.forget(device, &kept);
        }
    }

    /// Takes `kept` out of the file and only then out of what is shown.
    fn forget(&mut self, device: &str, kept: &KeptCableTest) {
        if let Err(error) = forget_cable_test(&self.folder, kept) {
            tracing::warn!(%device, %error, "record of a cable test not removed");
            if let Some(model) = model_named(&mut self.models, device) {
                model.hdmi_diagnostics.could_not_forget();
            }
            return;
        }
        self.left_settings.retain(|left| left != kept);
        // Another window may have kept a newer one.
        self.read_left_settings();
    }

    /// The configured devices the bridge has no connection for.
    pub fn unstarted(&self) -> Vec<String> {
        self.configuration
            .devices
            .iter()
            .map(|device| &device.name)
            .filter(|name| !self.models.iter().any(|model| &model.name == *name))
            .cloned()
            .collect()
    }

    pub fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    pub fn models(&self) -> &[DeviceModel] {
        &self.models
    }

    /// The histories of the receivers `written` still lists, under their names there; see
    /// `same_receivers`.
    pub fn take_histories(
        &mut self,
        written: &Configuration,
        rename: Option<&Rename>,
    ) -> Vec<(String, ReceiverHistory)> {
        same_receivers(&self.configuration, written, rename)
            .into_iter()
            .filter_map(|(before, after)| {
                let model = model_named(&mut self.models, &before)?;
                Some((after, model.take_history()))
            })
            .collect()
    }

    /// Continues each history, by device name, on the model of its receiver.
    pub fn continue_histories(&mut self, histories: Vec<(String, ReceiverHistory)>) {
        for (device, history) in histories {
            if let Some(model) = model_named(&mut self.models, &device) {
                model.continue_history(history);
            }
        }
    }

    /// Applies everything the bridge has reported since the last call.
    pub fn receive(&mut self) {
        for message in self.bridge.drain() {
            self.apply(message);
        }
        self.offer_left_settings();
        self.read_due_curves();
        self.read_due_hdmi_lists();
        self.request_covers();
        self.request_library_pictures();
    }

    /// Asks for each cover a device names that is not known yet. A cover the bridge cannot
    /// take is marked failed, so it is not asked for again.
    fn request_covers(&mut self) {
        for model in &mut self.models {
            let Some(url) = model
                .state
                .media
                .as_ref()
                .and_then(|media| media.image_url.clone())
            else {
                continue;
            };
            if !model.covers.wants(&url) {
                continue;
            }
            if let Err(error) = self.bridge.fetch_cover(&model.name, url.clone()) {
                model.covers.receive(&url, Err(format!("{error:?}")));
            }
        }
    }

    fn apply(&mut self, message: BridgeMessage) {
        match message {
            BridgeMessage::Cover {
                device,
                url,
                result,
            } => {
                if let Some(model) = model_named(&mut self.models, &device) {
                    model.covers.receive(&url, result);
                }
            }
            BridgeMessage::LibraryPicture {
                device,
                url,
                result,
            } => {
                if let Some(model) = model_named(&mut self.models, &device) {
                    model.library_pictures.receive(&url, result);
                }
            }
            BridgeMessage::Event {
                device,
                event,
                told_at,
            } => {
                let Some(snapshot) = self.bridge.snapshot(&device) else {
                    return;
                };
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                model.note_progress_age(&event, told_at.elapsed());
                model.apply(&event, || snapshot);
                let speaker_setup = model.take_speaker_setup_reread();
                let input_setup = model.take_input_setup_reread();
                if speaker_setup {
                    self.read_speaker_setup(&device);
                }
                if input_setup {
                    self.read_input_setup(&device);
                }
            }
            BridgeMessage::Resync { device } => {
                let Some(snapshot) = self.bridge.snapshot(&device) else {
                    return;
                };
                if let Some(model) = model_named(&mut self.models, &device) {
                    model.resync(snapshot);
                }
            }
            BridgeMessage::Result {
                device,
                request,
                result,
            } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                match result {
                    Ok(Delivery::AlreadySet) => model.on_already_set(request),
                    Ok(Delivery::Sent) => model.on_result(request, Ok(())),
                    Err(error) => model.on_result(request, Err(error)),
                }
                if let Some(section) = model.take_library_reread() {
                    self.read_library(&device, section);
                }
            }
            BridgeMessage::QueueResult {
                device,
                request,
                result,
            } => {
                if let Some(model) = model_named(&mut self.models, &device) {
                    model.on_queue_result(request, result);
                }
            }
            BridgeMessage::Library {
                device,
                section,
                result,
            } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                // An answer for a tab left meanwhile, or a closed window, shows nothing.
                let shown = model.library.as_ref().map(LibraryView::section);
                if shown != Some(section) {
                    return;
                }
                let view = match result {
                    Ok(page) => LibraryView::Read(section, page),
                    Err(error) => {
                        tracing::warn!(%device, %error, "HEOS library unavailable");
                        LibraryView::Failed(section, LibraryFailure::from(&error))
                    }
                };
                model.library = Some(view);
            }
            BridgeMessage::Sources {
                device,
                read,
                result,
            } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                if let Err(error) = &result {
                    tracing::warn!(%device, %error, "HEOS music source unavailable");
                }
                sources::apply_answer(&mut model.sources, &read, result);
            }
            BridgeMessage::DiracSlots { device, result } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                let details = match result {
                    Ok(slots) => DiracDetails::Read(slots),
                    Err(error) => {
                        tracing::warn!(%device, %error, "Dirac slots unavailable");
                        DiracDetails::from_error(&error)
                    }
                };
                model.dirac_details = Some(details);
            }
            BridgeMessage::InputSetup {
                device,
                read,
                result,
            } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                let details = match result {
                    Ok(read) => InputSetupDetails::Read(read),
                    Err(error) => {
                        tracing::warn!(%device, %error, "source setup unavailable");
                        InputSetupDetails::Failed
                    }
                };
                model.answer_input_setup_read(read, details);
            }
            BridgeMessage::SetupValue {
                device,
                read,
                result,
            } => {
                let snapshot = self.bridge.snapshot(&device);
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                if let Err(error) = &result {
                    tracing::warn!(%device, %error, "setup value not read");
                }
                // The event of a changed value may still be on its way.
                if let Some(snapshot) = snapshot {
                    model.resync(snapshot);
                }
                model.answer_setup_value_read(read, result.is_ok());
            }
            BridgeMessage::GraphicEq {
                device,
                read,
                result,
            } => {
                let snapshot = self.bridge.snapshot(&device);
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                let answer = match result {
                    Ok(answered) => WindowRead::Read(answered),
                    Err(error) => {
                        tracing::warn!(%device, %error, "graphic EQ unavailable");
                        WindowRead::Failed
                    }
                };
                // As for a setup value.
                if let Some(snapshot) = snapshot {
                    model.resync(snapshot);
                }
                model.answer_graphic_eq_read(read, answer);
            }
            BridgeMessage::HdmiDiagnostics {
                device,
                read,
                result,
            } => {
                let snapshot = self.bridge.snapshot(&device);
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                let answer = match result {
                    Ok(answered) => WindowRead::Read(answered),
                    Err(error) => {
                        tracing::warn!(%device, %error, "HDMI lists unavailable");
                        WindowRead::Failed
                    }
                };
                // As for a setup value.
                if let Some(snapshot) = snapshot {
                    model.resync(snapshot);
                }
                model.hdmi_diagnostics.reads.answer(read, answer);
            }
            BridgeMessage::HdmiTest { device, result } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                if let Err(error) = &result {
                    tracing::warn!(%device, %error, "HDMI test not run");
                }
                model.hdmi_diagnostics.finish(result);
            }
            BridgeMessage::CableTestPrepared { device, result } => {
                self.start_prepared_cable_test(&device, result);
            }
            BridgeMessage::CableTest {
                device,
                record,
                result,
            } => {
                if let Err(error) = &result {
                    tracing::warn!(%device, %error, "cable test not run");
                }
                let restore = result.as_ref().ok().map(|run| run.restore);
                if let Some(model) = model_named(&mut self.models, &device) {
                    model.hdmi_diagnostics.finish_cable_test(result);
                }
                if let Some(restore) = restore {
                    self.settle(&device, &record, restore);
                }
            }
            BridgeMessage::CableTestRestored {
                device,
                record,
                result,
            } => {
                if let Err(error) = &result {
                    tracing::warn!(%device, %error, "HDMI settings not put back");
                }
                let restore = result.as_ref().ok().copied();
                if let Some(model) = model_named(&mut self.models, &device) {
                    model.hdmi_diagnostics.finish_restore(result);
                }
                if let Some(restore) = restore {
                    self.settle(&device, &record, restore);
                }
            }
            BridgeMessage::HdmiSettingsCompared { device, result } => {
                if let Err(error) = &result {
                    tracing::warn!(%device, %error, "HDMI settings not compared");
                }
                if let Some(model) = model_named(&mut self.models, &device) {
                    model.hdmi_diagnostics.finish_comparison(result);
                }
            }
            BridgeMessage::Overview {
                device,
                read,
                result,
            } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                if let Err(error) = &result {
                    tracing::warn!(%device, area = ?read.area, %error, "overview page unavailable");
                }
                let can_read = model.can_control();
                if let Some(next) = model.setup_overview.answer(read, result, can_read) {
                    self.ask_for_overview_page(&device, next);
                }
            }
            BridgeMessage::SpeakerSetup {
                device,
                read,
                result,
            } => {
                let Some(model) = model_named(&mut self.models, &device) else {
                    return;
                };
                let details = match result {
                    Ok(read) => SpeakerSetupDetails::Read(read),
                    Err(error) => {
                        tracing::warn!(%device, %error, "speaker setup unavailable");
                        SpeakerSetupDetails::Failed
                    }
                };
                model.answer_speaker_setup_read(read, details);
            }
        }
    }

    /// Starts a read of the device's speaker setup; the model shows it as reading meanwhile.
    pub fn read_speaker_setup(&mut self, device: &str) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        let read = model.start_speaker_setup_read();
        if let Err(error) = self.bridge.read_speaker_setup(device, read) {
            tracing::warn!(%device, ?error, "speaker setup read not handed to the bridge");
            model.answer_speaker_setup_read(read, SpeakerSetupDetails::Failed);
        }
    }

    /// The graphic EQ's window opened: its curves are read now and after every switch that may
    /// change them.
    pub fn open_graphic_eq(&mut self, device: &str) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.open_graphic_eq();
        }
        self.read_due_curves();
    }

    pub fn close_graphic_eq(&mut self, device: &str) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.close_graphic_eq();
        }
    }

    fn read_due_curves(&mut self) {
        for model in &mut self.models {
            let Some(read) = model.take_graphic_eq_read() else {
                continue;
            };
            if let Err(error) = self.bridge.read_graphic_eq(&model.name, read) {
                tracing::warn!(device = %model.name, ?error, "graphic EQ read not handed to the bridge");
                model.answer_graphic_eq_read(read, WindowRead::Failed);
            }
        }
    }

    /// The window of the HDMI diagnostics opened: its lists are read now, after each test and after
    /// a reconnect.
    pub fn open_hdmi_diagnostics(&mut self, device: &str) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.hdmi_diagnostics.reads.open();
        }
        self.read_left_settings();
        self.offer_left_settings();
        self.read_due_hdmi_lists();
    }

    pub fn close_hdmi_diagnostics(&mut self, device: &str) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.hdmi_diagnostics.reads.close();
        }
    }

    fn read_due_hdmi_lists(&mut self) {
        for model in &mut self.models {
            let Some(read) = model.take_hdmi_diagnostics_read() else {
                continue;
            };
            if let Err(error) = self.bridge.read_hdmi_diagnostics(&model.name, read) {
                tracing::warn!(device = %model.name, ?error, "HDMI list read not handed to the bridge");
                let reads = &mut model.hdmi_diagnostics.reads;
                reads.answer(read, WindowRead::Failed);
            }
        }
    }

    /// Starts a read of the device's source setup; the model shows it as reading meanwhile.
    pub fn read_input_setup(&mut self, device: &str) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        let read = model.start_input_setup_read();
        if let Err(error) = self.bridge.read_input_setup(device, read) {
            tracing::warn!(%device, ?error, "source setup read not handed to the bridge");
            model.answer_input_setup_read(read, InputSetupDetails::Failed);
        }
    }

    /// Starts the read of one setup value an undo would set back.
    pub fn read_setup_value(&mut self, device: &str, kind: SetupValueKind) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        let read = model.start_setup_value_read(kind);
        if let Err(error) = self.bridge.read_setup_value(device, kind, read) {
            tracing::warn!(%device, ?error, "setup value read not handed to the bridge");
            model.answer_setup_value_read(read, false);
        }
    }

    /// The undo that read `kind` ended.
    pub fn forget_setup_value_read(&mut self, device: &str, kind: SetupValueKind) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.forget_setup_value_read(kind);
        }
    }

    /// Sends the receiver's own reset of the inputs; the model reads again meanwhile.
    /// The reset is listed in the history once handed over, worded as requested: the bridge
    /// learns the outcome later, and a connector reset cannot be checked at all.
    pub fn set_input_defaults(
        &mut self,
        device: &str,
        defaults: InputDefaults,
        now: f64,
        clock: &str,
    ) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        // The window refuses a reset while offline in the same frame; this is where it is sent,
        // so the rule holds here too.
        if !model.can_control() {
            return;
        }
        let read = model.start_input_setup_read();
        if let Err(error) = self.bridge.set_input_defaults(device, defaults, read) {
            tracing::warn!(%device, ?error, "inputs reset not handed to the bridge");
            model.answer_input_setup_read(read, InputSetupDetails::Failed);
            return;
        }
        model.record_action(now, clock, reset_history_text(defaults));
    }

    /// An Inputs apply ended: its history entry is listed once its changes are answered.
    pub fn close_history_batch(&mut self, device: &str, token: u64) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.close_history_batch(token);
        }
    }

    /// The Inputs window closed: its reads end, and a late answer is dropped.
    pub fn forget_input_setup(&mut self, device: &str) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.forget_input_setup();
        }
    }

    /// The speaker setup's reads ended: its window closed, or the undo its read was for ended.
    /// Nothing reads it again, and a late answer is dropped.
    pub fn forget_speaker_setup(&mut self, device: &str) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.forget_speaker_setup();
        }
    }

    /// Starts reading `scope` of the receiver's overview of every setup value, page after page.
    pub fn read_overview(&mut self, device: &str, scope: OverviewScope) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        let can_read = model.can_control();
        let overview = &mut model.setup_overview;
        let first = match scope {
            OverviewScope::All => overview.start(can_read),
            OverviewScope::Section(section) => overview.start_section(section, can_read),
        };
        if let Some(first) = first {
            self.ask_for_overview_page(device, first);
        }
    }

    fn ask_for_overview_page(&mut self, device: &str, read: OverviewRead) {
        let error = match self.bridge.read_overview(device, read) {
            Ok(running) => {
                self.overview_reads.insert(device.to_owned(), running);
                return;
            }
            Err(error) => error,
        };
        tracing::warn!(%device, ?error, "overview read not handed to the bridge");
        // The bridge takes no further page either.
        if let Some(model) = model_named(&mut self.models, device) {
            let can_read = false;
            model
                .setup_overview
                .answer(read, Err(Error::Shutdown), can_read);
        }
    }

    /// The overview window closed: the page on its way and the remaining ones are not read, and
    /// a late answer is dropped.
    pub fn close_overview(&mut self, device: &str) {
        self.overview_reads.remove(device);
        if let Some(model) = model_named(&mut self.models, device) {
            model.setup_overview.close();
        }
    }

    /// Some part of the device's TV and HDMI card was drawn: a due read goes to the core.
    pub fn hdmi_card_drawn(&mut self, device: &str, now: f64) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        if !model.wants_hdmi_refresh(now) {
            return;
        }
        if let Err(error) = self.bridge.refresh_hdmi(device) {
            tracing::warn!(%device, ?error, "HDMI read not handed to the bridge");
        }
    }

    /// The setup menu values `kinds` of the device were drawn: due reads go to the core.
    pub fn setup_values_drawn(&mut self, device: &str, kinds: &BTreeSet<SetupValueKind>, now: f64) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        let due = model.due_setup_queries(kinds, now);
        if due.is_empty() {
            return;
        }
        if let Err(error) = self.bridge.refresh_setup_values(device, due) {
            tracing::warn!(%device, ?error, "setup value read not handed to the bridge");
        }
    }

    /// Starts a read of the device's Dirac slots; the model shows it as reading meanwhile.
    pub fn read_dirac_slots(&mut self, device: &str) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        model.dirac_details = Some(DiracDetails::Reading);
        if let Err(error) = self.bridge.read_dirac_slots(device) {
            tracing::warn!(%device, ?error, "Dirac read not handed to the bridge");
            model.dirac_details = Some(DiracDetails::Failed);
        }
    }

    /// Loads the pictures of the library rows on screen, `addresses` from top to bottom.
    pub fn show_library_pictures(&mut self, device: &str, addresses: Vec<String>) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.library_pictures.show(addresses);
        }
        self.request_library_pictures();
    }

    fn request_library_pictures(&mut self) {
        for model in &mut self.models {
            while let Some(url) = model.library_pictures.next_download() {
                let asked = self.bridge.fetch_library_picture(&model.name, url.clone());
                if let Err(error) = asked {
                    let reason = format!("{error:?}");
                    model.library_pictures.receive(&url, Err(reason));
                }
            }
        }
    }

    /// Starts a read of one library section; the model shows it as reading meanwhile.
    pub fn read_library(&mut self, device: &str, section: LibrarySection) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        model.library_pictures.forget_failures();
        // The window shows the tab whose view is kept; the Sources tab gives way.
        model.sources = None;
        model.library = Some(LibraryView::Reading(section));
        if let Err(error) = self.bridge.read_library(device, section) {
            tracing::warn!(%device, ?error, "library read not handed to the bridge");
            model.library = Some(LibraryView::Failed(section, LibraryFailure::Other));
        }
    }

    /// Starts a read for the Sources tab; a next page keeps the entries shown meanwhile.
    pub fn read_sources(&mut self, device: &str, read: SourcesRead) {
        let Some(model) = model_named(&mut self.models, device) else {
            return;
        };
        model.library_pictures.forget_failures();
        model.library = None;
        sources::begin_read(&mut model.sources, &read);
        if let Err(error) = self.bridge.read_sources(device, read.clone()) {
            tracing::warn!(%device, ?error, "sources read not handed to the bridge");
            if let Some(shown) = model.sources.as_mut() {
                shown.fail(SourcesFailure::Other);
            }
        }
    }

    /// The library is no longer shown: a late answer is dropped and the favourites are not read again.
    pub fn close_library(&mut self, device: &str) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.library = None;
            model.sources = None;
            model.library_pictures.show(Vec::new());
        }
    }

    /// Lets the models expire stale requests, send volumes whose throttle interval is over, the
    /// curves that waited and the next action of an undo whose previous one is confirmed. `clock`
    /// is the time of day the history shows.
    pub fn tick(&mut self, now: f64, clock: &str, loud: bool) {
        for model in &mut self.models {
            for (request, command) in model.tick(now, loud) {
                send(&self.bridge, model, request, command, loud);
            }
            while let Some(outcome) = model.next_curve(now, loud) {
                hand_outcome(&self.bridge, model, outcome, loud);
            }
            while let Some((request, command)) = model.next_undo(now, clock, loud) {
                send(&self.bridge, model, request, command, loud);
            }
        }
        // The wait for a new source's values ends with time alone.
        self.read_due_curves();
    }

    /// Hands what the user asked of which device (by name) to the models; what they accept goes
    /// to the bridge. `clock` is the time of day the history shows for these changes.
    pub fn dispatch(&mut self, requests: Vec<Request>, now: f64, clock: &str, loud: bool) {
        for request in requests {
            let Some(model) = model_named(&mut self.models, &request.device) else {
                continue;
            };
            let outcome = model.submit(&request.action, request.origin, now, clock, loud);
            // Stays in the application.
            if let Outcome::KeepHdmiSettings(left) = outcome {
                self.forget(&request.device, &left);
                self.offer_left_settings();
                continue;
            }
            hand_outcome(&self.bridge, model, outcome, loud);
        }
    }

    /// Takes back a history entry: its first action goes to the bridge as a click's would,
    /// `tick` sends the others once each is confirmed.
    pub fn start_undo(&mut self, undo: UndoRequest, now: f64, clock: &str, loud: bool) {
        let Some(model) = model_named(&mut self.models, &undo.device) else {
            return;
        };
        let outcome = model.start_undo(undo.entry, undo.actions, undo.decided, now, clock, loud);
        if let Some(outcome) = outcome {
            hand_outcome(&self.bridge, model, outcome, loud);
        }
    }

    pub fn note_undo(&mut self, device: &str, notice: Notice) {
        if let Some(model) = model_named(&mut self.models, device) {
            model.note_undo(notice);
        }
    }

    /// The undos the models held because a value changed since they were decided, by device
    /// name; each is to be planned again.
    pub fn take_paused_undos(&mut self) -> Vec<(String, u64)> {
        self.models
            .iter_mut()
            .flat_map(|model| {
                let device = model.name.clone();
                model
                    .take_paused_undos()
                    .into_iter()
                    .map(move |entry| (device.clone(), entry))
            })
            .collect()
    }

    /// How long until a model needs `tick` again; `None` when nothing is due, so an idle window
    /// requests no repaint at all.
    pub fn repaint_delay(&self, now: f64) -> Option<Duration> {
        let deadline = self
            .models
            .iter()
            .filter_map(DeviceModel::next_deadline)
            .reduce(f64::min)?;
        Some(Duration::from_secs_f64((deadline - now).max(0.0)))
    }

    /// Stops the receivers' connections; bounded by the bridge's shutdown deadline.
    pub fn shutdown(self) {
        self.bridge.shutdown();
    }
}

/// Pairs each device of `written` with its entry in `before`, found by name or, for the renamed
/// device, by its old name, as (name before, name after). A device whose MAC address changed is
/// another receiver and has no pair; one whose address was only learned keeps its pair.
fn same_receivers(
    before: &Configuration,
    written: &Configuration,
    rename: Option<&Rename>,
) -> Vec<(String, String)> {
    written
        .devices
        .iter()
        .filter_map(|device| {
            let renamed = rename.filter(|rename| rename.to == device.name);
            let name = renamed.map_or(device.name.as_str(), |rename| rename.from.as_str());
            let earlier = before
                .devices
                .iter()
                .find(|candidate| candidate.name == name)?;
            let both_known = earlier.mac.is_some() && device.mac.is_some();
            let replaced = both_known && earlier.mac != device.mac;
            (!replaced).then(|| (earlier.name.clone(), device.name.clone()))
        })
        .collect()
}

fn model_named<'a>(models: &'a mut [DeviceModel], name: &str) -> Option<&'a mut DeviceModel> {
    models.iter_mut().find(|model| model.name == name)
}

/// Hands what `submit` decided to the bridge; a request it refuses is reported as not sent.
fn hand_outcome(bridge: &Bridge, model: &mut DeviceModel, outcome: Outcome, loud: bool) {
    match outcome {
        Outcome::Send(command, request) => send(bridge, model, request, command, loud),
        Outcome::SelectSoundModeEntry {
            category,
            name,
            request,
        } => select_entry(bridge, model, request, category, name),
        Outcome::SetEqualizerCurves { curves, request } => {
            let handed = bridge.set_equalizer_curves(&model.name, request, curves);
            hand_over(model, request, handed);
        }
        Outcome::RunHdmiTest(test) => {
            if let Err(error) = bridge.run_hdmi_test(&model.name, test) {
                tracing::warn!(device = %model.name, ?error, "HDMI test not handed to the bridge");
                model.hdmi_diagnostics.finish(Err(Error::Shutdown));
            }
        }
        Outcome::PrepareCableTest => {
            if let Err(error) = bridge.prepare_cable_test(&model.name) {
                tracing::warn!(device = %model.name, ?error, "cable test not handed to the bridge");
                let result = Err(Error::Shutdown);
                model.hdmi_diagnostics.finish_cable_test(result);
            }
        }
        Outcome::PutHdmiSettingsBack(left) => {
            if let Err(error) = bridge.restore_after_cable_test(&model.name, left) {
                tracing::warn!(device = %model.name, ?error, "HDMI settings not handed to the bridge");
                let result = Err(Error::Shutdown);
                model.hdmi_diagnostics.finish_restore(result);
            }
        }
        Outcome::CompareHdmiSettings(left) => {
            if let Err(error) = bridge.compare_hdmi_settings(&model.name, left) {
                tracing::warn!(device = %model.name, ?error, "comparison not handed to the bridge");
                let result = Err(Error::Shutdown);
                model.hdmi_diagnostics.finish_comparison(result);
            }
        }
        Outcome::Playback { command, request } => {
            control_playback(bridge, model, request, command);
        }
        Outcome::Seek {
            title,
            position,
            request,
        } => {
            let handed = bridge.seek(&model.name, request, title, position);
            hand_over(model, request, handed);
        }
        Outcome::Library { change, request } => {
            change_library(bridge, model, request, change);
        }
        Outcome::Queue {
            command,
            request,
            seen_revision,
        } => {
            let handed = bridge.control_queue(&model.name, request, command, seen_revision);
            hand_over(model, request, handed);
        }
        Outcome::ExtendQueue { request } => {
            let handed = bridge.extend_queue(&model.name, request);
            hand_over(model, request, handed);
        }
        // `dispatch` keeps the settings itself; no undo asks for it.
        Outcome::KeepHdmiSettings(_)
        | Outcome::Deferred
        | Outcome::Dropped
        | Outcome::AlreadyHeld
        | Outcome::Refused => {}
    }
}

fn send(
    bridge: &Bridge,
    model: &mut DeviceModel,
    request: RequestId,
    command: Command,
    loud: bool,
) {
    if let Err(error) = bridge.submit(&model.name, request, command, loud) {
        tracing::warn!(device = %model.name, ?error, "command not handed to the bridge");
        model.not_sent(request);
    }
}

fn select_entry(
    bridge: &Bridge,
    model: &mut DeviceModel,
    request: RequestId,
    category: KnownSoundModeCategory,
    name: String,
) {
    if let Err(error) = bridge.select_sound_mode_entry(&model.name, request, category, name) {
        tracing::warn!(device = %model.name, ?error, "menu selection not handed to the bridge");
        model.not_sent(request);
    }
}

fn hand_over(model: &mut DeviceModel, request: RequestId, handed: Result<(), SubmitError>) {
    if let Err(error) = handed {
        tracing::warn!(device = %model.name, ?error, "request not handed to the bridge");
        model.not_sent(request);
    }
}

fn control_playback(
    bridge: &Bridge,
    model: &mut DeviceModel,
    request: RequestId,
    command: PlaybackCommand,
) {
    if let Err(error) = bridge.control_playback(&model.name, request, command) {
        tracing::warn!(device = %model.name, ?error, "playback command not handed to the bridge");
        model.not_sent(request);
    }
}

fn change_library(
    bridge: &Bridge,
    model: &mut DeviceModel,
    request: RequestId,
    change: LibraryChange,
) {
    if let Err(error) = bridge.change_library(&model.name, request, change) {
        tracing::warn!(device = %model.name, ?error, "library request not handed to the bridge");
        model.not_sent(request);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    use denon_core::{
        Availability, CableTestFailure, CableTestRun, Capabilities, Configuration, ConnectionState,
        DeviceConfiguration, EqualizerSpeakers, EqualizerTarget, HdmiTest, KnownChannel,
        KnownSource, LibraryPage, LibrarySection, MacAddress, NoHdmiTestResult, OverviewArea,
        QuietRefusal, ReceiverState, SetupValue, SimulatedReceiver, SimulatorProfile, Snapshot,
        SoundDetailKind, Source, SpeakerCurves, TriggerEntry, Volume, Zone,
    };
    use tokio::sync::mpsc;

    use super::*;
    use crate::appearance::VolumeScale;
    use crate::model::action::{Action, ControlId, Refusal};
    use crate::model::cover::CoverState;
    use crate::model::graphic_eq::{GraphicEqView, GraphicEqWindow};
    use crate::model::hdmi_diagnostics::{DiagnosticsView, Tone, keep_question, view};
    use crate::model::history::{EntryKind, UndoPlan, UndoRead};
    use crate::model::library::{LibraryFailure, LibraryView};
    use crate::model::overview_cards::testing::lines;
    use crate::model::pending::PENDING_TIMEOUT_SECONDS;
    use crate::model::setup_overview::{OverviewSection, SectionState, SetupOverview};
    use crate::model::setup_values::trigger_entry;
    use crate::model::sources::{ReadState, SourcesRead, SourcesView};
    use crate::settings::STATE_FILE;
    use crate::text::{Language, Text, tr};

    const DEVICE: &str = "Living room";
    const WAIT_DEADLINE: Duration = Duration::from_secs(30);
    const WAIT_SLICE: Duration = Duration::from_millis(50);
    /// A volume sent now, then one inside the throttle interval, then one after it.
    const FIRST_SEND: f64 = 10.0;
    const INSIDE_INTERVAL: f64 = 10.01;
    const AFTER_INTERVAL: f64 = 10.2;
    const CLOCK: &str = "12:00:00";

    struct Fixture {
        folder: tempfile::TempDir,
        simulator: SimulatedReceiver,
        session: Session,
        wakes: mpsc::UnboundedReceiver<()>,
    }

    impl Fixture {
        async fn online() -> Self {
            let simulator = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
            let mut fixture = Self::connecting_to(simulator);
            fixture
                .receive_until(|session| session.models()[0].can_control())
                .await;
            fixture
        }

        fn connecting_to(simulator: SimulatedReceiver) -> Self {
            let folder = tempfile::tempdir().expect("temporary folder");
            Self::started_in(folder, simulator)
        }

        fn started_in(folder: tempfile::TempDir, simulator: SimulatedReceiver) -> Self {
            let configuration = Configuration {
                devices: vec![DeviceConfiguration {
                    name: DEVICE.to_owned(),
                    host: simulator.telnet_address().ip().to_string(),
                    mac: None,
                    web_control_url: None,
                }],
            };
            let ports = BTreeMap::from([(DEVICE.to_owned(), simulator.device_ports())]);
            let (wake_sender, wakes) = mpsc::unbounded_channel();
            let bridge = Bridge::start_with_ports(configuration.clone(), ports, move || {
                let _ = wake_sender.send(());
            });
            let session = Session::new(bridge, configuration, folder.path().to_path_buf());
            Self {
                folder,
                simulator,
                session,
                wakes,
            }
        }

        async fn receive_until(&mut self, done: impl Fn(&Session) -> bool) {
            let deadline = Instant::now() + WAIT_DEADLINE;
            loop {
                self.session.receive();
                if done(&self.session) {
                    return;
                }
                assert!(Instant::now() < deadline, "the condition never held");
                let _ = tokio::time::timeout(WAIT_SLICE, self.wakes.recv()).await;
            }
        }

        fn volume(decibels: f32) -> Vec<Request> {
            let action = Action::SetVolume {
                zone: Zone::Main,
                decibels,
            };
            vec![Request::click(DEVICE, action)]
        }

        fn in_flight(&self) -> usize {
            let control = ControlId::Volume(Zone::Main);
            self.session.models()[0].pending().in_flight(control)
        }

        fn notice(&self) -> Option<&Notice> {
            self.session.models()[0].notice()
        }
    }

    fn above_quiet() -> Notice {
        Notice::Refused(Refusal::Quiet(QuietRefusal::AboveQuiet))
    }

    fn overview_reads(simulator: &SimulatedReceiver) -> Vec<usize> {
        OverviewArea::ALL
            .map(|area| {
                let (name, kind) = area.page();
                simulator.ajax_reads(name, &kind.to_string())
            })
            .to_vec()
    }

    fn overview(session: &Session) -> &SetupOverview {
        &session.models()[0].setup_overview
    }

    /// From the recorded pages to the cards: the tables of sources and of presets.
    #[tokio::test]
    async fn the_overview_is_read_page_after_page() {
        let mut fixture = Fixture::online().await;
        fixture.session.read_overview(DEVICE, OverviewScope::All);
        assert!(overview(&fixture.session).is_reading());
        fixture
            .receive_until(|session| !overview(session).is_reading())
            .await;
        assert_eq!(overview_reads(&fixture.simulator), [1; 8]);
        let overview = overview(&fixture.session);
        for section in OverviewSection::ALL {
            assert_eq!(overview.section_state(section), SectionState::Read);
        }
        let model = &fixture.session.models()[0];
        let inputs = lines(&model.overview_cards(OverviewSection::Inputs));
        assert_eq!(
            inputs[..4],
            [
                "# OverviewPerSource",
                "[HDMI | DIGITAL | ANALOG | INPUT MODE | Quellen ausblenden | Eingangspegel]",
                "CBL/SAT = 1 | COAX1 | 1 | AUTO | ZONE2 | 0 dB",
                "Streamer = 2 | COAX2 | 2 | AUTO | Anzeigen | 0 dB",
            ]
        );
        assert!(
            inputs.contains(&"TV Audio = TV Audio: x | · | · | · | MAIN ZONE | 0 dB".to_owned()),
            "{inputs:?}"
        );
        let video = lines(&model.overview_cards(OverviewSection::Video));
        assert_eq!(
            video[1],
            "[Video-Modus | HDMI-Upscaler | 4K/8K Signal Format | HDCP Kompatibilität]"
        );
        let speakers = lines(&model.overview_cards(OverviewSection::Speakers));
        assert_eq!(
            speakers[1],
            "[LS-Konfig.-Preset 1 x2 | LS-Konfig.-Preset 2 x2]"
        );
        assert!(
            speakers.contains(&"Surround L = 0.0 dB | +3.0 dB".to_owned()),
            "{speakers:?}"
        );
        let network = lines(&model.overview_cards(OverviewSection::Network));
        assert!(
            network.contains(&"HEOS: Eingeloggt als = ACCOUNT_REDACTED".to_owned()),
            "{network:?}"
        );
    }

    /// Distances, levels and crossovers per Dirac filter: with few speakers a preset has more
    /// filters than settings, which put a filter in each row of one table and a column in the
    /// next.
    #[tokio::test]
    async fn every_dirac_filter_has_its_column_in_every_table() {
        const PAGE: &str = include_str!(
            "../../../denon-protocol/tests/fixtures/http/ajax_speakers_21_filters_x3800h.xml"
        );
        const FIRST_PRESET: &str = "[Dirac Live : Aus \
            | Dirac Live : Filter_Main (Slot1) - Active Room Treatment \
            | Dirac Live : Filter_Main (Slot2) - Active Room Treatment]";
        const SECOND_PRESET: &str = "[Dirac Live : Aus \
            | Dirac Live : Filter_B (Slot1) - Active Room Treatment]";
        let mut fixture = Fixture::online().await;
        let (name, kind) = OverviewArea::Speakers.page();
        fixture
            .simulator
            .replace_ajax_page(name, &kind.to_string(), PAGE.to_owned());
        fixture.session.read_overview(DEVICE, OverviewScope::All);
        fixture
            .receive_until(|session| !overview(session).is_reading())
            .await;
        let model = &fixture.session.models()[0];
        let shown = lines(&model.overview_cards(OverviewSection::Speakers));
        let expected = [
            "# Abstände",
            "## LS-Konfig.-Preset 1",
            FIRST_PRESET,
            "Einheit = Meter | ms | ms",
            "Schrittweite = 0.1 m | 1 ms | 1 ms",
            "Front L = 0.00 m | 0.0 ms | 0.0 ms",
            "Front R = 0.00 m | 0.0 ms | 0.0 ms",
            "Subwoofer 1 = 0.03 m | 0.3 ms | 0.3 ms",
            "Subwoofer 2 = 0.03 m | 0.3 ms | 0.3 ms",
            "Surround L = 0.40 m | 4.0 ms | 4.0 ms",
            "Surround R = 0.28 m | 2.8 ms | 2.8 ms",
            "## LS-Konfig.-Preset 2",
            SECOND_PRESET,
            "Einheit = Meter | ms",
            "Schrittweite = 0.1 m | 1 ms",
            "Front L = 3.60 m | 0.1 ms",
            "Front R = 3.60 m | 0.0 ms",
            "Surround L = 3.00 m | 4.5 ms",
            "Surround R = 3.00 m | 3.1 ms",
            "# Pegel",
            "## LS-Konfig.-Preset 1",
            FIRST_PRESET,
            "Front L = -0.5 dB | -0.5 dB | -0.5 dB",
            "Front R = -1.0 dB | -1.0 dB | -1.0 dB",
            "Surround R = +0.5 dB | +0.5 dB | +0.5 dB",
            "Surround L = -0.5 dB | -0.5 dB | -0.5 dB",
            "Subwoofer 1 = 0.0 dB | 0.0 dB | 0.0 dB",
            "Subwoofer 2 = +1.0 dB | +1.0 dB | +1.0 dB",
            "## LS-Konfig.-Preset 2",
            SECOND_PRESET,
            "Front L = 0.0 dB | -0.5 dB",
            "Front R = 0.0 dB | -1.0 dB",
            "Surround R = +3.0 dB | +1.0 dB",
            "Surround L = +3.0 dB | 0.0 dB",
            "# Übernahmefrequenz",
            "## LS-Konfig.-Preset 1",
            FIRST_PRESET,
            "Front = 80 Hz | 80 Hz | 80 Hz",
            "Surround = 80 Hz | 80 Hz | 80 Hz",
            "## LS-Konfig.-Preset 2",
            SECOND_PRESET,
            "Front = Vollbereich | Vollbereich",
            "Surround = 40 Hz | 40 Hz",
        ];
        assert_eq!(shown, expected, "{shown:#?}");
    }

    #[tokio::test]
    async fn one_area_of_the_overview_is_read_again_alone() {
        let mut fixture = Fixture::online().await;
        let network = OverviewScope::Section(OverviewSection::Network);
        for scope in [OverviewScope::All, network] {
            fixture.session.read_overview(DEVICE, scope);
            fixture
                .receive_until(|session| !overview(session).is_reading())
                .await;
        }
        let reads = OverviewArea::ALL.map(|area| match area {
            OverviewArea::Network | OverviewArea::Account => 2,
            _ => 1,
        });
        assert_eq!(overview_reads(&fixture.simulator), reads);
    }

    #[tokio::test]
    async fn closing_the_overview_leaves_the_remaining_pages_unread() {
        const LONGER_THAN_A_PAGE: Duration = Duration::from_secs(1);
        let mut fixture = Fixture::online().await;
        fixture.session.read_overview(DEVICE, OverviewScope::All);
        assert!(overview(&fixture.session).is_reading());
        fixture.session.close_overview(DEVICE);
        let until = Instant::now() + LONGER_THAN_A_PAGE;
        fixture.receive_until(|_| Instant::now() >= until).await;
        assert_eq!(overview_reads(&fixture.simulator)[1..], [0; 7]);
        assert!(
            fixture.session.models()[0]
                .overview_cards(OverviewSection::Audio)
                .is_empty()
        );
    }

    /// The reads of one receiver wait for each other, and the speakers take it seconds.
    #[tokio::test]
    async fn closing_the_overview_lets_the_next_read_go_at_once() {
        const SLOW_PAGE: Duration = Duration::from_secs(20);
        const LONG_BEFORE_IT: Duration = Duration::from_secs(5);
        const ON_ITS_WAY: Duration = Duration::from_millis(500);
        const SECTIONS_BEFORE: usize = 6;
        let mut fixture = Fixture::online().await;
        let (name, kind) = OverviewArea::Speakers.page();
        fixture
            .simulator
            .delay_ajax_page(name, &kind.to_string(), SLOW_PAGE);
        fixture.session.read_overview(DEVICE, OverviewScope::All);
        fixture
            .receive_until(|session| overview(session).finished_sections() == SECTIONS_BEFORE)
            .await;
        let until = Instant::now() + ON_ITS_WAY;
        fixture.receive_until(|_| Instant::now() >= until).await;

        fixture.session.close_overview(DEVICE);
        let closed = Instant::now();
        fixture.session.read_input_setup(DEVICE);
        fixture
            .receive_until(|session| {
                let setup = session.models()[0].input_setup();
                matches!(setup, Some(InputSetupDetails::Read(_)))
            })
            .await;
        assert!(closed.elapsed() < LONG_BEFORE_IT, "{:?}", closed.elapsed());
    }

    #[tokio::test]
    async fn a_failed_overview_page_leaves_the_others() {
        let mut fixture = Fixture::online().await;
        let (name, kind) = OverviewArea::Video.page();
        fixture
            .simulator
            .replace_ajax_page(name, &kind.to_string(), "<listGlobals/>".to_owned());
        fixture.session.read_overview(DEVICE, OverviewScope::All);
        assert!(overview(&fixture.session).is_reading());
        fixture
            .receive_until(|session| !overview(session).is_reading())
            .await;
        let overview = overview(&fixture.session);
        for section in OverviewSection::ALL {
            let expected = if section == OverviewSection::Video {
                SectionState::Failed
            } else {
                SectionState::Read
            };
            assert_eq!(overview.section_state(section), expected, "{section:?}");
        }
    }

    #[tokio::test]
    async fn a_volume_above_zero_is_refused_while_loud_is_off() {
        let mut fixture = Fixture::online().await;

        fixture
            .session
            .dispatch(Fixture::volume(0.5), FIRST_SEND, CLOCK, false);

        assert_eq!(fixture.notice(), Some(&above_quiet()));
        assert_eq!(fixture.in_flight(), 0);
    }

    #[tokio::test]
    async fn a_volume_above_zero_is_sent_while_loud_is_on() {
        let mut fixture = Fixture::online().await;

        fixture
            .session
            .dispatch(Fixture::volume(0.5), FIRST_SEND, CLOCK, true);

        assert_eq!(fixture.in_flight(), 1);
        assert_eq!(fixture.notice(), None);
        fixture
            .receive_until(|session| session.models()[0].pending().next_deadline().is_none())
            .await;
        assert!(
            fixture
                .simulator
                .sent_lines()
                .iter()
                .any(|(_, line)| line.starts_with("MV80")),
            "the volume reached the receiver"
        );
    }

    #[tokio::test]
    async fn a_waiting_volume_is_checked_against_loud_when_it_is_sent() {
        let mut fixture = Fixture::online().await;
        fixture
            .session
            .dispatch(Fixture::volume(-30.0), FIRST_SEND, CLOCK, true);
        fixture
            .session
            .dispatch(Fixture::volume(0.5), INSIDE_INTERVAL, CLOCK, true);
        assert_eq!(fixture.in_flight(), 1, "the second volume waits");

        fixture.session.tick(AFTER_INTERVAL, CLOCK, false);

        assert_eq!(fixture.in_flight(), 1, "nothing more was sent");
        assert_eq!(fixture.notice(), Some(&above_quiet()));
    }

    #[tokio::test]
    async fn a_waiting_volume_is_sent_when_loud_is_on() {
        let mut fixture = Fixture::online().await;
        fixture
            .session
            .dispatch(Fixture::volume(-30.0), FIRST_SEND, CLOCK, true);
        fixture
            .session
            .dispatch(Fixture::volume(0.5), INSIDE_INTERVAL, CLOCK, true);

        fixture.session.tick(AFTER_INTERVAL, CLOCK, true);

        assert_eq!(fixture.in_flight(), 2);
    }

    #[tokio::test]
    async fn a_pending_request_sets_a_repaint_deadline_and_idle_sets_none() {
        let mut fixture = Fixture::online().await;
        assert_eq!(fixture.session.repaint_delay(FIRST_SEND), None);

        fixture
            .session
            .dispatch(Fixture::volume(-30.0), FIRST_SEND, CLOCK, false);

        let timeout = Duration::from_secs_f64(PENDING_TIMEOUT_SECONDS);
        assert_eq!(fixture.session.repaint_delay(FIRST_SEND), Some(timeout));
        let overdue = FIRST_SEND + PENDING_TIMEOUT_SECONDS + 1.0;
        assert_eq!(fixture.session.repaint_delay(overdue), Some(Duration::ZERO));
    }

    /// Two receivers swapped their network addresses: after connecting, the address answers with
    /// another MAC address in its device info.
    #[tokio::test]
    async fn another_receiver_at_the_address_clears_the_history() {
        const REDACTED_MAC: &str = "MAC_REDACTED";
        const OTHER_MAC: &str = "0005CD000002";
        let mut fixture = Fixture::online().await;
        fixture
            .session
            .dispatch(Fixture::volume(-42.5), FIRST_SEND, CLOCK, false);
        fixture
            .receive_until(|session| session.models()[0].history().newest_to_undo().is_some())
            .await;
        let other_receiver = fixture
            .simulator
            .device_info()
            .replace(REDACTED_MAC, OTHER_MAC);
        fixture.simulator.replace_device_info(other_receiver);
        fixture.simulator.drop_connections();
        fixture
            .receive_until(|session| session.models()[0].notice() == Some(&Notice::OtherReceiver))
            .await;
        let model = &fixture.session.models()[0];
        assert_eq!(model.history().entries().count(), 0);
    }

    /// After a restart of the connections the model started without the identity it had learned,
    /// so another receiver at the same entry was taken for the first and kept its history.
    #[tokio::test]
    async fn a_restart_keeps_the_learned_identity_with_the_history() {
        const REDACTED_MAC: &str = "MAC_REDACTED";
        const OTHER_MAC: &str = "0005CD000002";
        let mut fixture = Fixture::online().await;
        fixture
            .session
            .dispatch(Fixture::volume(-42.5), FIRST_SEND, CLOCK, false);
        fixture
            .receive_until(|session| {
                let model = &session.models()[0];
                let identified = model
                    .state
                    .identity
                    .as_ref()
                    .is_some_and(|identity| identity.mac.is_some());
                identified && model.history().newest_to_undo().is_some()
            })
            .await;
        let configuration = fixture.session.configuration().clone();
        let histories = fixture.session.take_histories(&configuration, None);
        fixture.session.shutdown();

        let other_receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let other_info = other_receiver
            .device_info()
            .replace(REDACTED_MAC, OTHER_MAC);
        other_receiver.replace_device_info(other_info);
        // As the app does: the history goes on before the new connection reports anything.
        let mut restarted = Fixture::connecting_to(other_receiver);
        restarted.session.continue_histories(histories);
        restarted
            .receive_until(|session| {
                let identity = session.models()[0].state.identity.as_ref();
                identity.is_some_and(|identity| identity.mac.as_deref() == Some(OTHER_MAC))
            })
            .await;

        let model = &restarted.session.models()[0];
        assert_eq!(model.history().entries().count(), 0);
    }

    /// The first action of an undo goes to the receiver as a click's would.
    #[tokio::test]
    async fn an_undo_reaches_the_receiver() {
        const CHANGED: f32 = -42.5;
        let mut fixture = Fixture::online().await;
        fixture
            .session
            .dispatch(Fixture::volume(CHANGED), FIRST_SEND, CLOCK, false);
        fixture
            .receive_until(|session| {
                let model = &session.models()[0];
                let reported = model.state.main.volume.map(Volume::decibels);
                model.history().newest_to_undo().is_some() && reported == Some(CHANGED)
            })
            .await;
        let model = &fixture.session.models()[0];
        let entry = model.history().newest_to_undo().expect("the change");
        let plan = model.plan_undo(Language::English, VolumeScale::Decibels, entry, false);
        let UndoPlan::Send(actions) = plan else {
            panic!("expected the value before, got {plan:?}");
        };
        let undo = UndoRequest {
            device: DEVICE.to_owned(),
            entry,
            actions,
            decided: model.undo_decided(entry),
        };

        fixture
            .session
            .start_undo(undo, AFTER_INTERVAL, CLOCK, false);

        assert_eq!(fixture.in_flight(), 1);
        fixture
            .receive_until(|session| {
                let undo_of = EntryKind::Undo { of: entry };
                session.models()[0]
                    .history()
                    .entries()
                    .any(|filed| filed.kind == undo_of)
            })
            .await;
    }

    fn library(fixture: &Fixture) -> Option<&LibraryView> {
        fixture.session.models()[0].library.as_ref()
    }

    fn is_read(session: &Session) -> bool {
        matches!(session.models()[0].library, Some(LibraryView::Read(..)))
    }

    async fn read_favourites(fixture: &mut Fixture) -> LibraryPage {
        fixture
            .session
            .read_library(DEVICE, LibrarySection::Favourites);
        fixture.receive_until(is_read).await;
        let Some(LibraryView::Read(_, page)) = library(fixture) else {
            unreachable!("the condition held");
        };
        page.clone()
    }

    fn names(page: &LibraryPage) -> Vec<&str> {
        page.items.iter().map(|item| item.name.as_str()).collect()
    }

    #[tokio::test]
    async fn opening_the_library_reads_favourites() {
        let mut fixture = Fixture::online().await;
        fixture
            .simulator
            .set_heos_favourites(&["Morning", "Evening"]);

        fixture
            .session
            .read_library(DEVICE, LibrarySection::Favourites);

        assert_eq!(
            library(&fixture),
            Some(&LibraryView::Reading(LibrarySection::Favourites))
        );
        fixture.receive_until(is_read).await;
        let Some(LibraryView::Read(section, page)) = library(&fixture) else {
            unreachable!("the condition held");
        };
        assert_eq!(*section, LibrarySection::Favourites);
        assert_eq!(names(page), ["Morning", "Evening"]);
    }

    #[tokio::test]
    async fn a_failed_library_read_shows_as_failed() {
        let mut fixture = Fixture::online().await;
        fixture.simulator.set_heos_signed_in(false);

        fixture
            .session
            .read_library(DEVICE, LibrarySection::Favourites);
        fixture
            .receive_until(|session| {
                matches!(session.models()[0].library, Some(LibraryView::Failed(..)))
            })
            .await;

        assert_eq!(
            library(&fixture),
            Some(&LibraryView::Failed(
                LibrarySection::Favourites,
                LibraryFailure::SignedOut
            ))
        );
    }

    #[tokio::test]
    async fn playing_off_net_switches_first() {
        let mut fixture = Fixture::online().await;
        fixture.simulator.set_heos_favourites(&["Morning"]);
        let page = read_favourites(&mut fixture).await;
        let action = Action::PlayLibraryItem {
            item: page.items[0].clone(),
            switch_to_net: true,
        };

        fixture.session.dispatch(
            vec![Request::click(DEVICE, action)],
            FIRST_SEND,
            CLOCK,
            false,
        );

        let is_pending =
            |session: &Session| session.models()[0].pending().is_pending(ControlId::Library);
        assert!(is_pending(&fixture.session));
        fixture.receive_until(|session| !is_pending(session)).await;
        assert_eq!(fixture.notice(), None);
        assert!(
            fixture
                .simulator
                .heos_library_requests()
                .contains(&"browse/play_preset?pid=1&preset=1".to_owned())
        );
        fixture
            .receive_until(|session| {
                session.models()[0].state.main.source == Some(Source::Known(KnownSource::Network))
            })
            .await;
    }

    #[tokio::test]
    async fn removing_a_favourite_reads_the_list_again() {
        let mut fixture = Fixture::online().await;
        fixture
            .simulator
            .set_heos_favourites(&["Morning", "Evening"]);
        let page = read_favourites(&mut fixture).await;
        let action = Action::RemoveFavourite(page.items[1].clone());

        fixture.session.dispatch(
            vec![Request::click(DEVICE, action)],
            FIRST_SEND,
            CLOCK,
            false,
        );

        fixture
            .receive_until(|session| {
                matches!(
                    &session.models()[0].library,
                    Some(LibraryView::Read(_, page)) if names(page) == ["Morning"]
                )
            })
            .await;
    }

    /// Another controller removed the first favourite: its place now holds the next one, so
    /// the play is refused with a note and the list is read again for a new choice.
    #[tokio::test]
    async fn a_favourite_moved_elsewhere_is_refused_with_a_note_and_read_again() {
        let mut fixture = Fixture::online().await;
        fixture
            .simulator
            .set_heos_favourites(&["Morning", "Evening"]);
        let page = read_favourites(&mut fixture).await;
        fixture.simulator.set_heos_favourites(&["Evening"]);
        let action = Action::PlayLibraryItem {
            item: page.items[0].clone(),
            switch_to_net: true,
        };

        fixture.session.dispatch(
            vec![Request::click(DEVICE, action)],
            FIRST_SEND,
            CLOCK,
            false,
        );

        fixture
            .receive_until(|session| {
                matches!(
                    &session.models()[0].library,
                    Some(LibraryView::Read(_, page)) if names(page) == ["Evening"]
                )
            })
            .await;
        assert_eq!(
            fixture.notice(),
            Some(&Notice::Refused(Refusal::FavouriteMoved))
        );
    }

    fn sources_view(fixture: &Fixture) -> Option<&SourcesView> {
        fixture.session.models()[0].sources.as_ref()
    }

    fn is_sources_read(view: Option<&SourcesView>) -> bool {
        let state = match view {
            Some(SourcesView::Sources { state, .. })
            | Some(SourcesView::Level { state, .. })
            | Some(SourcesView::Search { state, .. }) => state,
            None => return false,
        };
        *state != ReadState::Reading
    }

    #[tokio::test]
    async fn opening_the_sources_tab_reads_the_sources() {
        let mut fixture = Fixture::online().await;
        fixture.session.read_sources(DEVICE, SourcesRead::List);
        fixture
            .receive_until(|session| is_sources_read(session.models()[0].sources.as_ref()))
            .await;
        let Some(SourcesView::Sources { sources, .. }) = sources_view(&fixture) else {
            panic!("the sources");
        };
        assert!(sources.iter().any(|source| source.name == "TuneIn"));
        assert!(sources.iter().all(|source| source.name != "Favorites"));
    }

    #[tokio::test]
    async fn opening_a_container_reads_its_level() {
        let mut fixture = Fixture::online().await;
        let location = denon_core::BrowseLocation::source(3, "TuneIn");
        fixture
            .session
            .read_sources(DEVICE, SourcesRead::Level { location, start: 0 });
        fixture
            .receive_until(|session| is_sources_read(session.models()[0].sources.as_ref()))
            .await;
        let Some(SourcesView::Level {
            entries, criteria, ..
        }) = sources_view(&fixture)
        else {
            panic!("a level");
        };
        assert!(entries.iter().any(|entry| entry.name == "Trending"));
        assert_eq!(criteria.len(), 1, "the source's search criteria");
    }

    /// The window draws the Sources tab only while no library section is kept, and back.
    #[tokio::test]
    async fn only_the_tab_last_asked_for_is_kept() {
        let mut fixture = Fixture::online().await;
        read_favourites(&mut fixture).await;
        fixture.session.read_sources(DEVICE, SourcesRead::List);
        assert!(library(&fixture).is_none());
        assert!(sources_view(&fixture).is_some());
        fixture
            .session
            .read_library(DEVICE, LibrarySection::Favourites);
        assert!(sources_view(&fixture).is_none());
    }

    #[tokio::test]
    async fn queue_modes_reach_the_bridge() {
        let mut fixture = Fixture::online().await;
        fixture.simulator.inject_line("SINET");
        fixture
            .receive_until(|session| {
                session.models()[0].state.main.source == Some(Source::Known(KnownSource::Network))
            })
            .await;
        let song = denon_core::BrowseEntry {
            name: "Song 1".to_owned(),
            kind: denon_core::BrowseEntryKind::Track,
            ids: denon_core::LibraryIds {
                source_id: -1000,
                container_id: Some("usb1/all".to_owned()),
                media_id: Some("usb1/all/t-1".to_owned()),
                preset: None,
            },
            playable: true,
            container: false,
            image_url: None,
        };
        let action = Action::PlayBrowseEntry {
            entry: song,
            mode: denon_core::QueueMode::AddToEnd,
            switch_to_net: false,
        };
        fixture.session.dispatch(
            vec![Request::click(DEVICE, action)],
            FIRST_SEND,
            CLOCK,
            false,
        );
        let is_pending =
            |session: &Session| session.models()[0].pending().is_pending(ControlId::Library);
        fixture.receive_until(|session| !is_pending(session)).await;
        assert!(
            fixture
                .simulator
                .heos_library_requests()
                .iter()
                .any(|request| request.ends_with("aid=3")),
            "{:?}",
            fixture.simulator.heos_library_requests()
        );
    }

    #[tokio::test]
    async fn queue_actions_reach_the_bridge() {
        let mut fixture = Fixture::online().await;
        fixture.simulator.set_heos_queue(&["A", "B", "C"]);
        fixture.simulator.inject_line("SINET");
        fixture
            .receive_until(|session| {
                session.models()[0]
                    .state
                    .playback
                    .as_ref()
                    .is_some_and(|playback| playback.queue_count == 3)
            })
            .await;
        let action = Action::Queue(denon_core::QueueCommand::Move { queue_id: 3, to: 1 });
        fixture.session.dispatch(
            vec![Request::click(DEVICE, action)],
            FIRST_SEND,
            CLOCK,
            false,
        );
        let is_pending =
            |session: &Session| session.models()[0].pending().is_pending(ControlId::Queue);
        fixture.receive_until(|session| !is_pending(session)).await;
        assert_eq!(fixture.simulator.heos_queue(), ["C", "A", "B"]);
        let shown: Vec<Option<String>> = fixture.session.models()[0]
            .state
            .playback
            .as_ref()
            .expect("playback")
            .queue
            .iter()
            .map(|entry| entry.song.clone())
            .collect();
        assert_eq!(
            shown,
            [
                Some("C".to_owned()),
                Some("A".to_owned()),
                Some("B".to_owned())
            ]
        );
    }

    const NOW_PLAYING_CHANGED: &str =
        r#"{"heos":{"command":"event/player_now_playing_changed","message":"pid=1"}}"#;

    /// Serves one small PNG to every request and counts the requests.
    fn serve_cover() -> (String, Arc<AtomicUsize>) {
        use image::codecs::png::PngEncoder;
        use image::{ExtendedColorType, ImageEncoder};
        use std::io::{Read, Write};

        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[200_u8; 16], 2, 2, ExtendedColorType::Rgba8)
            .unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/cover.png", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buffer = [0_u8; 2048];
                let _ = stream.read(&mut buffer);
                counter.fetch_add(1, Ordering::SeqCst);
                let head = format!(
                    "HTTP/1.1 200 OK
Content-Type: image/png
Content-Length: {}
Connection: close

",
                    png.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&png);
            }
        });
        (url, requests)
    }

    #[tokio::test]
    async fn a_named_cover_is_fetched_once_and_kept() {
        let (url, requests) = serve_cover();
        let mut fixture = Fixture::online().await;
        fixture.simulator.inject_line("SINET");
        fixture
            .receive_until(|session| session.models()[0].state.media.is_some())
            .await;

        fixture.simulator.set_heos_image_url(&url);
        fixture.simulator.inject_heos_event(NOW_PLAYING_CHANGED);
        let is_ready = |session: &Session| {
            matches!(
                session.models()[0].covers.state(&url),
                Some(CoverState::Ready(_))
            )
        };
        fixture.receive_until(is_ready).await;

        fixture.simulator.inject_heos_event(NOW_PLAYING_CHANGED);
        for _ in 0..10 {
            fixture.session.receive();
            tokio::time::sleep(WAIT_SLICE).await;
        }
        assert!(is_ready(&fixture.session));
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    /// The playing cover has a store of its own: a list must not push it out.
    #[tokio::test]
    async fn library_pictures_on_screen_are_loaded_beside_the_cover() {
        let (cover, _) = serve_cover();
        let (picture, requests) = serve_cover();
        let mut fixture = Fixture::online().await;
        fixture.simulator.set_heos_image_url(&cover);
        fixture.simulator.inject_line("SINET");
        let has_cover = |session: &Session| {
            let state = session.models()[0].covers.state(&cover);
            matches!(state, Some(CoverState::Ready(_)))
        };
        fixture.receive_until(has_cover).await;

        let addresses: Vec<String> = (0..12).map(|row| format!("{picture}?row={row}")).collect();
        let is_ready = |session: &Session, address: &String| {
            let state = session.models()[0].library_pictures.state(address);
            matches!(state, Some(CoverState::Ready(_)))
        };
        for _ in 0..2 {
            fixture
                .session
                .show_library_pictures(DEVICE, addresses.clone());
        }
        fixture
            .receive_until(|session| addresses.iter().all(|address| is_ready(session, address)))
            .await;
        assert_eq!(requests.load(Ordering::SeqCst), addresses.len());
        assert!(has_cover(&fixture.session));
    }

    #[test]
    fn a_command_the_bridge_cannot_take_is_released_with_a_notice() {
        let bridge = Bridge::start(Configuration { devices: vec![] }, || {});
        let snapshot = Snapshot {
            connection: ConnectionState::Online,
            state: ReceiverState::default(),
            capabilities: Some(Capabilities {
                model: "Test".to_owned(),
                mac: None,
                zones: 2,
                has_dirac: false,
                has_audyssey: false,
                maximum_volume: None,
                supported_commands: BTreeSet::new(),
                sources: Vec::new(),
                quick_select_slots: None,
            }),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        };
        let mut session = Session {
            bridge,
            configuration: Configuration { devices: vec![] },
            models: vec![DeviceModel::from_snapshot("Ghost", snapshot)],
            overview_reads: BTreeMap::new(),
            folder: PathBuf::new(),
            left_settings: Vec::new(),
        };
        let action = Action::ZonePower {
            zone: Zone::Main,
            on: true,
        };

        session.dispatch(
            vec![Request::click("Ghost", action.clone())],
            FIRST_SEND,
            CLOCK,
            false,
        );

        let model = &session.models()[0];
        assert!(!model.pending().is_pending(action.control()));
        assert_eq!(model.notice(), Some(&Notice::Unreachable));
    }

    const LIVING_ROOM: &str = "Living room";
    const BEDROOM: &str = "Bedroom";
    const DEN: &str = "Den";
    const FIRST_MAC: &str = "02:00:00:00:00:01";
    const OTHER_MAC: &str = "02:00:00:00:00:02";
    const HOST: &str = "192.0.2.10";

    fn device(name: &str, mac: Option<&str>) -> DeviceConfiguration {
        DeviceConfiguration {
            name: name.to_owned(),
            host: HOST.to_owned(),
            mac: mac.map(|text| MacAddress::parse(text).expect("mac")),
            web_control_url: None,
        }
    }

    fn configuration(devices: Vec<DeviceConfiguration>) -> Configuration {
        Configuration { devices }
    }

    fn pair(before: &str, after: &str) -> (String, String) {
        (before.to_owned(), after.to_owned())
    }

    #[test]
    fn a_renamed_receiver_and_the_others_keep_their_pair() {
        let before = configuration(vec![device(LIVING_ROOM, None), device(BEDROOM, None)]);
        let written = configuration(vec![device(LIVING_ROOM, None), device(DEN, None)]);
        let rename = Rename {
            from: BEDROOM.to_owned(),
            to: DEN.to_owned(),
        };
        assert_eq!(
            same_receivers(&before, &written, Some(&rename)),
            [pair(LIVING_ROOM, LIVING_ROOM), pair(BEDROOM, DEN)]
        );
    }

    #[test]
    fn a_changed_mac_is_another_receiver() {
        let before = configuration(vec![device(LIVING_ROOM, Some(FIRST_MAC))]);
        let written = configuration(vec![device(LIVING_ROOM, Some(OTHER_MAC))]);
        assert!(same_receivers(&before, &written, None).is_empty());
    }

    #[test]
    fn a_learned_mac_keeps_the_receiver() {
        let before = configuration(vec![device(LIVING_ROOM, None)]);
        let written = configuration(vec![device(LIVING_ROOM, Some(FIRST_MAC))]);
        assert_eq!(
            same_receivers(&before, &written, None),
            [pair(LIVING_ROOM, LIVING_ROOM)]
        );
    }

    #[test]
    fn an_added_receiver_has_no_pair() {
        let before = configuration(vec![device(LIVING_ROOM, None)]);
        let written = configuration(vec![device(LIVING_ROOM, None), device(BEDROOM, None)]);
        assert_eq!(
            same_receivers(&before, &written, None),
            [pair(LIVING_ROOM, LIVING_ROOM)]
        );
    }

    /// Asked together with other values, the one wanted is not the first to come.
    #[tokio::test]
    async fn a_setup_value_read_ends_with_the_receivers_value() {
        let kind = SetupValueKind::PowerOnVolume;
        let mut fixture = Fixture::online().await;
        let told = move |session: &Session| {
            let state = &session.models()[0].state;
            state.setup_values.get(&kind).cloned()
        };
        fixture
            .receive_until(|session| told(session).is_some())
            .await;
        for value in ["10", "55"] {
            fixture.simulator.change_in_setup_menu("SSVCTZMAPON", value);
            fixture.session.read_setup_value(DEVICE, kind);
            fixture
                .receive_until(|session| session.models()[0].setup_value_read_ended(kind))
                .await;
            let read = told(&fixture.session);
            assert_eq!(read, Some(SetupValue::Single(value.to_owned())));
        }
    }

    /// Asked by the name of its list, the read ended with the first of its lines.
    #[tokio::test]
    async fn an_undos_read_of_a_curve_ends_with_the_whole_list() {
        let kind = SetupValueKind::EqualizerCurvesOfEach;
        const LAST_OF_THE_LIST: KnownChannel = KnownChannel::CenterHeight;
        let mut fixture = Fixture::online().await;
        let raised = "500:500:500:500:510:500:500:500:500";
        fixture.simulator.change_in_setup_menu("SSAEQEACCH", raised);
        fixture.session.read_setup_value(DEVICE, kind);
        fixture
            .receive_until(|session| session.models()[0].setup_value_read_ended(kind))
            .await;
        let state = &fixture.session.models()[0].state;
        let curve = state.equalizer_curve(LAST_OF_THE_LIST).expect("read");
        assert_eq!(curve, [0, 0, 0, 0, 10, 0, 0, 0, 0]);
    }

    /// As a receiver sends it, in 150 to 230 ms: the first entry came long before the changed one.
    #[tokio::test]
    async fn an_undos_read_of_the_trigger_ends_with_the_whole_list() {
        const LIST_DURATION: Duration = Duration::from_millis(170);
        let kind = SetupValueKind::TriggerAssignments;
        let last = TriggerEntry::Source(KnownSource::Game1);
        let mut fixture = Fixture::online().await;
        let told = |session: &Session| trigger_entry(&session.models()[0].state, last);
        fixture
            .receive_until(|session| told(session) == Some(true))
            .await;
        fixture.simulator.set_slow_list("SSTO1 ?", LIST_DURATION);
        fixture.simulator.change_in_setup_menu("SSTO1GAME1", "OFF");
        fixture.session.read_setup_value(DEVICE, kind);
        fixture
            .receive_until(|session| session.models()[0].setup_value_read_ended(kind))
            .await;
        assert_eq!(told(&fixture.session), Some(false));
    }

    fn graphic_eq(session: &Session) -> GraphicEqView {
        GraphicEqWindow::default().view(&session.models()[0])
    }

    /// Whether the receiver told all that decides about an undo of the graphic EQ.
    fn offers_graphic_eq(session: &Session) -> bool {
        let model = &session.models()[0];
        let offers = &model.state.audio.sound_detail_availability;
        model.can_control()
            && model.dirac_slot() == Some(None)
            && model.speaker_preset().is_some()
            && offers.get(&SoundDetailKind::GraphicEq) == Some(&Availability::Available)
    }

    /// Opens the graphic EQ's window with Dirac off, its curves read.
    async fn with_graphic_eq() -> Fixture {
        /// The audio menu's digits with Dirac off (X3800H, 2026-12-24).
        const AUDIO_MENU: &str = "0222102012200000";
        let mut fixture = Fixture::online().await;
        fixture
            .simulator
            .change_in_setup_menu("SSAUDSTS", AUDIO_MENU);
        let off = vec![Request::click(DEVICE, Action::Dirac(None))];
        fixture.session.dispatch(off, FIRST_SEND, CLOCK, false);
        fixture.receive_until(offers_graphic_eq).await;
        fixture.session.open_graphic_eq(DEVICE);
        assert_eq!(
            graphic_eq(&fixture.session).note,
            Some(Text::EqualizerReading)
        );
        fixture
            .receive_until(|session| graphic_eq(session).usable)
            .await;
        fixture
    }

    /// Steps in quick succession: the first is sent, of the others the last.
    #[tokio::test]
    async fn quick_equalizer_steps_end_with_the_newest_curve() {
        let mut fixture = with_graphic_eq().await;
        let view = graphic_eq(&fixture.session);
        let target = view.target.expect("a speaker");
        for tenths in [5, 10, 15, 20] {
            set_curve(&mut fixture, target, tenths);
        }
        fixture.session.close_graphic_eq(DEVICE);
        let told = move |session: &Session| {
            let told = session.models()[0].state.speaker_curves(target);
            told.and_then(|told| told.common())
        };
        fixture
            .receive_until(|session| {
                let is_answered = session.models()[0].pending().next_deadline().is_none();
                told(session) == Some([5; 9]) && is_answered
            })
            .await;
        fixture.session.tick(AFTER_INTERVAL, CLOCK, false);
        fixture
            .receive_until(|session| told(session) == Some([20; 9]))
            .await;
        let sent = fixture.simulator.sent_lines();
        let of_a_curve = |line: &str| line.starts_with("SSAEQ") && !line.ends_with('?');
        let sets = sent.iter().filter(|(_, line)| of_a_curve(line)).count();
        assert_eq!(sets, 2);
    }

    /// Every band of every told speaker of `target`, as a slider's change asks for it.
    fn set_curve(fixture: &mut Fixture, target: EqualizerTarget, tenths: i16) {
        let told = fixture.session.models()[0].speaker_curves(target);
        let curves = told.expect("told").with_all([tenths; 9]);
        let request = Request::click(DEVICE, Action::SetEqualizerCurves(curves));
        let session = &mut fixture.session;
        session.dispatch(vec![request], FIRST_SEND, CLOCK, false);
    }

    fn all_curves(session: &Session) -> Option<SpeakerCurves> {
        let state = &session.models()[0].state;
        state.speaker_curves(EqualizerTarget::All)
    }

    /// Nothing sent waits for its answer any more, and each curve was reported.
    async fn settled(fixture: &mut Fixture) {
        fixture
            .receive_until(|session| {
                let model = &session.models()[0];
                model.pending().next_deadline().is_none() && !model.newest_undo_waits()
            })
            .await;
    }

    /// Takes back `entry` as the window does: reads first, then sends, also after its question.
    /// Returns whether it would have asked.
    async fn begin_undo(fixture: &mut Fixture, entry: u64) -> bool {
        let plan = |session: &Session, read_done| {
            let model = &session.models()[0];
            model.plan_undo(Language::English, VolumeScale::Decibels, entry, read_done)
        };
        let UndoPlan::Read(UndoRead::SetupValue(kind)) = plan(&fixture.session, false) else {
            panic!("{:?}", plan(&fixture.session, false));
        };
        assert_eq!(kind, SetupValueKind::EqualizerCurvesOfEach);
        fixture.session.read_setup_value(DEVICE, kind);
        fixture
            .receive_until(|session| session.models()[0].setup_value_read_ended(kind))
            .await;
        let (actions, asks) = match plan(&fixture.session, true) {
            UndoPlan::Send(actions) => (actions, false),
            UndoPlan::Ask { actions, .. } => (actions, true),
            other => panic!("{other:?}"),
        };
        let undo = UndoRequest {
            device: DEVICE.to_owned(),
            entry,
            actions,
            decided: fixture.session.models()[0].undo_decided(entry),
        };
        fixture.session.start_undo(undo, FIRST_SEND, CLOCK, false);
        fixture.session.forget_setup_value_read(DEVICE, kind);
        assert!(fixture.session.models()[0].undo_under_way());
        asks
    }

    fn newest_entry(session: &Session) -> u64 {
        let mut entries = session.models()[0].history().entries();
        entries.next().expect("an entry").id
    }

    /// The front left and the center raised by themselves, then one curve for all speakers.
    async fn with_a_change_for_all() -> (Fixture, SpeakerCurves, SpeakerCurves) {
        let mut fixture = with_graphic_eq().await;
        for (channel, tenths) in [(KnownChannel::FrontLeft, 20), (KnownChannel::Center, -30)] {
            set_curve(&mut fixture, EqualizerTarget::Channel(channel), tenths);
            settled(&mut fixture).await;
        }
        let before = all_curves(&fixture.session).expect("told");
        let tenths_of = |curves: &SpeakerCurves| -> Vec<i16> {
            curves.curves[..4].iter().map(|(_, one)| one[0]).collect()
        };
        assert_eq!(tenths_of(&before), [20, 0, -30, 0]);
        set_curve(&mut fixture, EqualizerTarget::All, 10);
        settled(&mut fixture).await;
        let after = all_curves(&fixture.session).expect("told");
        assert_eq!(after.common(), Some([10; 9]));
        (fixture, before, after)
    }

    #[tokio::test]
    async fn each_speakers_own_curve_comes_back_after_a_change_for_all() {
        let (mut fixture, before, after) = with_a_change_for_all().await;
        for expected in [&before, &after, &before] {
            let entry = newest_entry(&fixture.session);
            assert!(!begin_undo(&mut fixture, entry).await, "nothing to ask");
            settled(&mut fixture).await;
            assert_eq!(all_curves(&fixture.session).as_ref(), Some(expected));
            assert_ne!(newest_entry(&fixture.session), entry, "listed as one");
            assert_eq!(fixture.notice(), None);
        }
        // What the receiver stores, not only what the app keeps.
        fixture.session.open_graphic_eq(DEVICE);
        fixture
            .receive_until(|session| graphic_eq(session).usable)
            .await;
        assert_eq!(all_curves(&fixture.session), Some(before));
    }

    #[tokio::test]
    async fn an_undo_cut_short_by_a_lost_connection_can_be_completed() {
        let (mut fixture, before, _) = with_a_change_for_all().await;
        let entry = newest_entry(&fixture.session);
        let front_left = "SSAEQEACFL 520:520:520:520:520:520:520:520:520";
        let already_sent = |fixture: &Fixture| {
            let sent = fixture.simulator.sent_lines();
            sent.iter().filter(|(_, line)| line == front_left).count()
        };
        let once = already_sent(&fixture);
        fixture.simulator.set_unanswered(&[front_left]);
        begin_undo(&mut fixture, entry).await;
        while already_sent(&fixture) == once {
            tokio::time::sleep(WAIT_SLICE).await;
        }
        fixture.simulator.set_unanswered(&[]);
        fixture.simulator.drop_connections();
        fixture
            .receive_until(|session| !session.models()[0].undo_under_way())
            .await;
        assert_eq!(newest_entry(&fixture.session), entry, "still open");
        fixture.receive_until(offers_graphic_eq).await;
        assert!(begin_undo(&mut fixture, entry).await, "changed since");
        settled(&mut fixture).await;
        assert_eq!(all_curves(&fixture.session), Some(before));
    }

    #[tokio::test]
    async fn another_equalizer_setting_reads_its_curves() {
        let mut fixture = with_graphic_eq().await;
        let each = Action::SetSetupValue {
            kind: SetupValueKind::EqualizerSpeakers,
            value: "EAC".to_owned(),
        };
        let request = vec![Request::click(DEVICE, each)];
        fixture.session.dispatch(request, FIRST_SEND, CLOCK, false);
        assert!(!graphic_eq(&fixture.session).usable);
        fixture
            .receive_until(|session| graphic_eq(session).usable)
            .await;
        let view = graphic_eq(&fixture.session);
        assert_eq!(view.speakers, Some(EqualizerSpeakers::Each));
        assert!(matches!(view.target, Some(EqualizerTarget::Channel(_))));
    }

    /// The core sends nothing for the value the receiver already has. Listed as a change, it hid
    /// the last real one from Ctrl+Z.
    #[tokio::test]
    async fn choosing_the_current_source_or_dirac_slot_is_no_change() {
        let mut fixture = Fixture::online().await;
        fixture
            .receive_until(|session| {
                let state = &session.models()[0].state;
                state.main.source.is_some() && state.audio.dirac_active_slot.is_some()
            })
            .await;
        let state = &fixture.session.models()[0].state;
        let source = state.main.source.as_ref().expect("reported").to_string();
        let slot = state.audio.dirac_active_slot.expect("reported");
        for action in [Action::Source(source), Action::Dirac(slot)] {
            let request = vec![Request::click(DEVICE, action)];
            fixture.session.dispatch(request, FIRST_SEND, CLOCK, false);
            fixture
                .receive_until(|session| session.models()[0].pending().next_deadline().is_none())
                .await;
        }
        let model = &fixture.session.models()[0];
        assert_eq!(model.history().entries().count(), 0);
        assert_eq!(model.notice(), None);
    }

    /// The whole way: the lists of the open window, a test at the receiver and the lists after it.
    #[tokio::test]
    async fn an_hdmi_test_runs_at_the_receiver_and_its_result_is_shown() {
        const LIST_QUERY: &str = "SYIPTRES ?";
        let reads_of_the_lists = |simulator: &SimulatedReceiver| {
            let lines = simulator.sent_lines();
            lines.iter().filter(|(_, line)| line == LIST_QUERY).count()
        };
        let shown = |session: &Session| view(&session.models()[0], Language::English);
        let lists_are_read = |session: &Session| {
            let reads = &session.models()[0].hdmi_diagnostics.reads;
            matches!(reads.state(), Some(WindowRead::Read(_)))
        };
        let mut fixture = Fixture::online().await;
        fixture.simulator.set_resolution("4K60", "4K60");
        fixture.simulator.inject_line("SIMPLAY");
        assert_eq!(reads_of_the_lists(&fixture.simulator), 0);
        fixture
            .receive_until(|session| shown(session).tests_usable)
            .await;
        fixture.session.open_hdmi_diagnostics(DEVICE);
        fixture.receive_until(lists_are_read).await;
        let inputs = shown(&fixture.session).inputs;
        assert!(inputs.iter().all(|input| input.limits.text == "none"));
        assert_eq!(reads_of_the_lists(&fixture.simulator), 1);

        let run = Request::click(DEVICE, Action::RunHdmiTest(HdmiTest::Video));
        let session = &mut fixture.session;
        session.dispatch(vec![run], FIRST_SEND, CLOCK, false);
        assert!(shown(&fixture.session).is_locked);
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        let result = shown(&fixture.session).tests[0].result.clone();
        assert_eq!(result.tone, Tone::Good, "{result:?}");
        let expected = ["5 <value>0</value>", "5 <value>1</value>"];
        assert_eq!(fixture.simulator.hdmi_test_sets(), expected);
        fixture.receive_until(lists_are_read).await;
        assert_eq!(reads_of_the_lists(&fixture.simulator), 2);
        fixture.session.close_hdmi_diagnostics(DEVICE);
        assert_eq!(
            fixture.session.models()[0].hdmi_diagnostics.reads.state(),
            None
        );
    }

    const CABLE_START: &str = "7 <value>0</value>";
    /// The test itself, on the real clock.
    const CABLE_TEST_TIME: Duration = Duration::from_millis(2500);

    /// A test handed to the bridge is under way well before.
    const LONG_ENOUGH_TO_START: Duration = Duration::from_secs(3);

    impl Fixture {
        /// Online, with the media player playing and its HDMI settings read.
        async fn before_a_cable_test() -> (Self, Vec<String>) {
            let mut fixture = Self::online().await;
            fixture.simulator.set_cable_test_time(CABLE_TEST_TIME);
            fixture.simulator.inject_line("SIMPLAY");
            fixture
                .receive_until(|session| shown(session).cable.is_usable)
                .await;
            let settings = fixture.simulator.hdmi_settings();
            (fixture, settings)
        }

        /// After a cable test whose limit the receiver does not take back.
        async fn with_settings_left() -> Self {
            let (mut fixture, _) = Self::before_a_cable_test().await;
            fixture.simulator.refuse_hdmi_limits(usize::MAX);
            fixture.cable_test_started().await;
            fixture
                .receive_until(|session| !shown(session).is_locked)
                .await;
            assert!(shown(&fixture.session).left.is_some());
            assert_eq!(fixture.kept(), 1);
            fixture
        }

        async fn receive_for(&mut self, time: Duration) {
            let end = Instant::now() + time;
            while Instant::now() < end {
                self.session.receive();
                let _ = tokio::time::timeout(WAIT_SLICE, self.wakes.recv()).await;
            }
        }

        fn ask(&mut self, action: Action) {
            let request = Request::click(DEVICE, action);
            self.session
                .dispatch(vec![request], FIRST_SEND, CLOCK, false);
        }

        async fn cable_test_started(&mut self) {
            self.ask(Action::TestHdmiCable);
            let deadline = Instant::now() + WAIT_DEADLINE;
            while !self
                .simulator
                .hdmi_test_sets()
                .contains(&CABLE_START.to_owned())
            {
                assert!(Instant::now() < deadline, "never started");
                self.session.receive();
                let _ = tokio::time::timeout(WAIT_SLICE, self.wakes.recv()).await;
            }
        }

        fn kept(&self) -> usize {
            load_cable_tests(self.folder.path())
                .expect("readable")
                .len()
        }

        /// The app closes, and starts again with the same files on the same receiver.
        async fn started_again(self) -> Self {
            let Self {
                folder,
                simulator,
                session,
                ..
            } = self;
            tokio::task::spawn_blocking(|| session.shutdown())
                .await
                .expect("shut down");
            let mut again = Self::started_in(folder, simulator);
            again
                .receive_until(|session| session.models()[0].can_control())
                .await;
            again
        }
    }

    fn shown(session: &Session) -> DiagnosticsView {
        view(&session.models()[0], Language::English)
    }

    /// The old values are on the disk before the receiver hears of the test, and leave it with
    /// the values read as right.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cable_test_is_kept_on_disk_until_its_settings_are_back() {
        let (mut fixture, settings) = Fixture::before_a_cable_test().await;
        assert_eq!(fixture.kept(), 0);
        fixture.cable_test_started().await;
        assert_eq!(fixture.kept(), 1);
        assert!(shown(&fixture.session).is_locked);
        assert!(shown(&fixture.session).left.is_none(), "not while it runs");
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        let after = shown(&fixture.session);
        assert_eq!(after.cable.result.tone, Tone::Good, "{:?}", after.cable);
        assert!(after.left.is_none() && after.cable.is_usable);
        assert_eq!(fixture.kept(), 0);
        assert_eq!(fixture.simulator.hdmi_settings(), settings);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_app_closed_during_a_cable_test_offers_the_old_settings_next_time() {
        let (mut fixture, settings) = Fixture::before_a_cable_test().await;
        fixture.cable_test_started().await;
        let mut fixture = fixture.started_again().await;
        fixture
            .receive_until(|session| shown(session).left.is_some())
            .await;
        let left = shown(&fixture.session).left.expect("offered");
        assert_eq!((left.put_back, left.keep), (Some(true), None));
        assert!(left.text.contains("4K/8K format Enhanced"), "{}", left.text);
        assert_ne!(fixture.simulator.hdmi_settings(), settings, "only offered");
        assert_eq!(fixture.kept(), 1);

        fixture.ask(Action::PutHdmiSettingsBack);
        fixture
            .receive_until(|session| shown(session).left.is_none())
            .await;
        assert_eq!(fixture.kept(), 0);
        assert_eq!(fixture.simulator.hdmi_settings(), settings);
        assert!(shown(&fixture.session).cable.is_usable);
        let fixture = fixture.started_again().await;
        assert!(shown(&fixture.session).left.is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cable_test_whose_settings_cannot_be_kept_is_not_started() {
        let (mut fixture, _) = Fixture::before_a_cable_test().await;
        let in_its_place = fixture.folder.path().join(STATE_FILE);
        std::fs::create_dir(in_its_place).expect("a folder");
        fixture.ask(Action::TestHdmiCable);
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        let result = shown(&fixture.session).cable.result;
        let expected = tr(Language::English, Text::HdmiCableNotKept);
        assert_eq!(result.text, expected);
        fixture.receive_for(LONG_ENOUGH_TO_START).await;
        assert!(fixture.simulator.hdmi_test_sets().is_empty());
        assert!(!shown(&fixture.session).is_locked);
    }

    /// The question, its answer and what is left on the disk; nothing goes to the receiver.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn settings_left_can_be_kept_as_they_are() {
        let mut fixture = Fixture::with_settings_left().await;
        let before = fixture.simulator.hdmi_settings();
        let sets = fixture.simulator.hdmi_test_sets();
        fixture.ask(Action::AskToKeepHdmiSettings);
        let question = |session: &Session| keep_question(&session.models()[0], Language::English);
        fixture
            .receive_until(|session| question(session).is_some())
            .await;
        let asked = question(&fixture.session).expect("a question");
        let expected = "Media Player: Max. resolution 4K\u{a0}(18\u{a0}Gbit/s) → no limit";
        assert!(asked.contains(expected), "{asked}");
        assert_eq!(fixture.kept(), 1, "only asked");

        fixture.ask(Action::KeepHdmiSettings);
        assert_eq!(fixture.kept(), 0);
        assert!(shown(&fixture.session).left.is_none());
        assert!(shown(&fixture.session).cable.is_usable);
        fixture.receive_for(LONG_ENOUGH_TO_START).await;
        assert_eq!(fixture.simulator.hdmi_settings(), before);
        assert_eq!(fixture.simulator.hdmi_test_sets(), sets);
        let model = &fixture.session.models()[0];
        assert_eq!(model.history().entries().count(), 0);
    }

    /// Out of the file first: what it still holds would come back at the next start.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_entry_the_file_cannot_lose_stays_offered() {
        let mut fixture = Fixture::with_settings_left().await;
        let process = std::process::id();
        let temporary = format!("{STATE_FILE}.{process}.tmp");
        let in_its_way = fixture.folder.path().join(temporary);
        std::fs::create_dir(&in_its_way).expect("a folder");
        fixture.simulator.refuse_hdmi_limits(0);
        fixture.ask(Action::PutHdmiSettingsBack);
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        let says_so = |session: &Session| {
            let left = shown(session).left.expect("still offered");
            assert!(left.text.contains("could not be deleted"), "{}", left.text);
        };
        says_so(&fixture.session);
        fixture.ask(Action::AskToKeepHdmiSettings);
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        fixture.ask(Action::KeepHdmiSettings);
        says_so(&fixture.session);
        assert_eq!(fixture.kept(), 1);

        // Neither when the file cannot even be read now.
        let path = fixture.folder.path().join(STATE_FILE);
        let content = std::fs::read(&path).expect("a file");
        std::fs::write(&path, "[cable_tests").expect("write");
        fixture.ask(Action::AskToKeepHdmiSettings);
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        fixture.ask(Action::KeepHdmiSettings);
        says_so(&fixture.session);
        std::fs::write(&path, content).expect("write");

        std::fs::remove_dir(&in_its_way).expect("out of the way");
        fixture.ask(Action::PutHdmiSettingsBack);
        fixture
            .receive_until(|session| shown(session).left.is_none())
            .await;
        assert_eq!(fixture.kept(), 0);
    }

    /// Another window may have changed it, and one that cannot be read says nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn opening_the_window_reads_again_what_is_left() {
        let mut fixture = Fixture::with_settings_left().await;
        let path = fixture.folder.path().join(STATE_FILE);
        let content = std::fs::read(&path).expect("a file");
        let mut opened_with = |content: &[u8]| {
            std::fs::write(&path, content).expect("write");
            fixture.session.open_hdmi_diagnostics(DEVICE);
            shown(&fixture.session).left.is_some()
        };
        assert!(opened_with(b"[cable_tests"), "damaged, not empty");
        assert!(!opened_with(b"language = \"English\"\n"));
        assert!(opened_with(&content));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_entry_that_cannot_be_read_is_said_and_can_be_given_up() {
        let mut fixture = Fixture::with_settings_left().await;
        let path = fixture.folder.path().join(STATE_FILE);
        let content = std::fs::read_to_string(&path).expect("a file");
        std::fs::write(&path, content.replace("source =", "origin =")).expect("write");
        // Before the window has read it again, the test runs into it.
        fixture.session.left_settings.clear();
        fixture.session.offer_left_settings();
        fixture.ask(Action::TestHdmiCable);
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        let after = shown(&fixture.session);
        let not_kept = tr(Language::English, Text::HdmiCableNotKept);
        assert_ne!(after.cable.result.text, not_kept);
        let left = after.left.expect("said");
        assert!(left.text.contains("cannot be read"), "{}", left.text);
        assert_eq!((left.put_back, left.keep), (None, Some(true)));

        fixture.ask(Action::AskToKeepHdmiSettings);
        fixture.ask(Action::KeepHdmiSettings);
        assert_eq!(fixture.kept(), 0);
        assert!(shown(&fixture.session).left.is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_test_that_sent_nothing_leaves_no_claim() {
        let mut fixture = Fixture::with_settings_left().await;
        let record = fixture.session.left_settings[0].record.clone();
        fixture.session.apply(BridgeMessage::CableTest {
            device: DEVICE.to_owned(),
            record: Box::new(record.expect("readable")),
            result: Ok(CableTestRun {
                result: Err(CableTestFailure::NoResult(NoHdmiTestResult::Disconnected)),
                is_ended: true,
                restore: CableTestRestore::NothingSent,
            }),
        });
        fixture.session.receive();
        assert_eq!(fixture.kept(), 0);
        assert!(shown(&fixture.session).left.is_none());
    }

    /// Another receiver answered while the settings were read, which ended the request.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn settings_read_for_a_cable_test_nobody_waits_for_start_nothing() {
        let (mut fixture, _) = Fixture::before_a_cable_test().await;
        let record = "source = \"MPLAY\"
[receiver]
mac = \"0123456789abcdef\"
[settings]
limits = {}
formats = {}
hdcp = {}
lists = {}
";
        let record = toml::from_str(record).expect("a record");
        let late = Ok(Box::new(record));
        fixture.session.start_prepared_cable_test(DEVICE, late);
        assert_eq!(fixture.kept(), 0);
        assert!(!shown(&fixture.session).is_locked);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn settings_that_do_not_come_back_stay_offered() {
        let (mut fixture, settings) = Fixture::before_a_cable_test().await;
        fixture.simulator.refuse_hdmi_limits(usize::MAX);
        fixture.cable_test_started().await;
        fixture
            .receive_until(|session| !shown(session).is_locked)
            .await;
        let after = shown(&fixture.session);
        assert_eq!(after.cable.result.tone, Tone::Good, "told all the same");
        let left = after.left.expect("said");
        assert!(left.text.contains("did not work"), "{}", left.text);
        assert_eq!(fixture.kept(), 1);
        assert!(!after.cable.is_usable);

        fixture.simulator.refuse_hdmi_limits(0);
        fixture.ask(Action::PutHdmiSettingsBack);
        fixture
            .receive_until(|session| shown(session).left.is_none())
            .await;
        assert_eq!(fixture.kept(), 0);
        assert_eq!(fixture.simulator.hdmi_settings(), settings);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_settings_of_another_receiver_are_not_offered() {
        let (mut fixture, _) = Fixture::before_a_cable_test().await;
        fixture.cable_test_started().await;
        let info = fixture.simulator.device_info();
        let info = info.replace("MAC_REDACTED", "OTHER");
        fixture.simulator.replace_device_info(info);
        let mut fixture = fixture.started_again().await;
        let is_known = |session: &Session| session.models()[0].state.identity.is_some();
        fixture.receive_until(is_known).await;
        fixture.session.receive();
        assert!(shown(&fixture.session).left.is_none());
        assert_eq!(fixture.kept(), 1, "kept for the receiver it belongs to");
    }
}

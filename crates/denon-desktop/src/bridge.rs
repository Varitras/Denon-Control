//! Connects the window to the receivers: a background thread with its own tokio runtime keeps
//! every configured receiver connected and exchanges messages with the UI thread.
//!
//! The UI thread never blocks on the network. It reads `snapshot` synchronously, hands commands
//! to `submit` and collects what happened with `drain`; the waker tells the window that there
//! is something to collect.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use denon_core::{
    CableTestRecord, CableTestRestore, CableTestRun, Command, Configuration, Confirmation, Devices,
    DiracSlot, Error, Event, HdmiDifference, HdmiTest, HdmiTestRun, InputDefaults, InputSetupRead,
    KnownSoundModeCategory, LibraryPage, LibrarySection, OverviewPage, PlaybackCommand,
    QueryTarget, QueueCommand, ReceiverHandle, SetupQuery, SetupValueKind, Snapshot, SpeakerCurves,
    SpeakerSetupRead,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc as tokio_mpsc;
use tokio::sync::oneshot;

use crate::cover_image::{CoverImage, decode_cover, decode_library_picture};
use crate::model::library::LibraryChange;
use crate::model::pending::RequestId;
use crate::model::setup_overview::OverviewRead;
use crate::model::sources::{SourcesAnswer, SourcesRead};

/// How long closing the window waits for the receivers' connections to wind down.
pub const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(5);

/// Below `SHUTDOWN_DEADLINE`: blocking-pool work (name resolution) must not hold the thread.
const RUNTIME_SHUTDOWN_BUDGET: Duration = Duration::from_secs(2);

const THREAD_NAME: &str = "denon-bridge";

/// How a request was carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    /// The receiver had the value already, so nothing went out.
    AlreadySet,
}

/// What the background thread reports to the UI thread.
#[derive(Debug, Clone)]
pub enum BridgeMessage {
    Event {
        device: String,
        event: Event,
        told_at: Instant,
    },
    /// The UI fell too far behind the receiver's events: rebuild the device from `snapshot`.
    Resync { device: String },
    /// The outcome of a submitted command or menu selection, keyed by the id it was given.
    Result {
        device: String,
        request: RequestId,
        result: Result<Delivery, Error>,
    },
    /// The answer to `read_dirac_slots`.
    DiracSlots {
        device: String,
        result: Result<Vec<DiracSlot>, Error>,
    },
    /// The answer to `read_speaker_setup`, with the read's number.
    SpeakerSetup {
        device: String,
        read: u64,
        result: Result<SpeakerSetupRead, Error>,
    },
    /// The answer to `read_graphic_eq`, with the read's number: the queries the receiver answered.
    GraphicEq {
        device: String,
        read: u64,
        result: Result<Vec<QueryTarget>, Error>,
    },
    /// The answer to `read_hdmi_diagnostics`, as `GraphicEq`.
    HdmiDiagnostics {
        device: String,
        read: u64,
        result: Result<Vec<QueryTarget>, Error>,
    },
    /// What came of `run_hdmi_test`.
    HdmiTest {
        device: String,
        result: Result<HdmiTestRun, Error>,
    },
    /// The answer to `prepare_cable_test`: the settings to keep before `run_cable_test`.
    CableTestPrepared {
        device: String,
        result: Result<Box<CableTestRecord>, Error>,
    },
    /// What came of `run_cable_test` with `record`.
    CableTest {
        device: String,
        record: Box<CableTestRecord>,
        result: Result<CableTestRun, Error>,
    },
    /// What came of `restore_after_cable_test` with `record`.
    CableTestRestored {
        device: String,
        record: Box<CableTestRecord>,
        result: Result<CableTestRestore, Error>,
    },
    /// The answer to `compare_hdmi_settings`.
    HdmiSettingsCompared {
        device: String,
        result: Result<Vec<HdmiDifference>, Error>,
    },
    /// The answer to `read_input_setup` and to `set_input_defaults`, with the read's number.
    InputSetup {
        device: String,
        read: u64,
        result: Result<InputSetupRead, Error>,
    },
    /// The answer to `read_setup_value`, with the read's number.
    SetupValue {
        device: String,
        read: u64,
        result: Result<(), Error>,
    },
    /// The answer to `read_overview` for `read`.
    Overview {
        device: String,
        read: OverviewRead,
        result: Result<OverviewPage, Error>,
    },
    /// The answer to `read_library` for `section`.
    Library {
        device: String,
        section: LibrarySection,
        result: Result<LibraryPage, Error>,
    },
    /// The answer to `read_sources` for `read`.
    Sources {
        device: String,
        read: SourcesRead,
        result: Result<SourcesAnswer, Error>,
    },
    /// The outcome of a queue edit or page load: the queue revision that shows it.
    QueueResult {
        device: String,
        request: RequestId,
        result: Result<u64, Error>,
    },
    /// The answer to `fetch_cover` for `url`: the decoded cover or the reason it failed.
    Cover {
        device: String,
        url: String,
        result: Result<CoverImage, String>,
    },
    /// The same for `fetch_library_picture`.
    LibraryPicture {
        device: String,
        url: String,
        result: Result<CoverImage, String>,
    },
}

/// A command that was not handed to the bridge: no result will arrive, so the caller releases
/// its pending request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitError {
    UnknownDevice,
    /// The background thread has ended.
    Stopped,
}

/// A read that is only worth its time while somebody waits for it: dropping this ends the read
/// where it is, and no answer arrives.
#[derive(Debug)]
pub struct RunningRead {
    _wanted: oneshot::Sender<()>,
}

type Waker = Arc<dyn Fn() + Send + Sync>;
type Handles = BTreeMap<String, ReceiverHandle>;

struct Job {
    device: String,
    handle: ReceiverHandle,
    work: Work,
}

enum Work {
    Send {
        request: RequestId,
        command: Command,
        /// The user allowed volumes above the quiet limit when asking.
        loud: bool,
    },
    ReadDiracSlots,
    /// Answered by no message: the values arrive as events.
    RefreshHdmi,
    /// Answered by no message, as `RefreshHdmi`.
    RefreshSetupValues(BTreeSet<SetupQuery>),
    ReadSpeakerSetup(u64),
    ReadGraphicEq(u64),
    ReadHdmiDiagnostics(u64),
    RunHdmiTest(HdmiTest),
    PrepareCableTest,
    RunCableTest(Box<CableTestRecord>),
    RestoreAfterCableTest(Box<CableTestRecord>),
    CompareHdmiSettings(Box<CableTestRecord>),
    ReadInputSetup(u64),
    ReadSetupValue(SetupValueKind, u64),
    SetInputDefaults(InputDefaults, u64),
    SelectSoundModeEntry {
        request: RequestId,
        category: KnownSoundModeCategory,
        name: String,
    },
    SetEqualizerCurves {
        request: RequestId,
        curves: SpeakerCurves,
    },
    Playback {
        request: RequestId,
        command: PlaybackCommand,
    },
    Seek {
        request: RequestId,
        title: u64,
        position: Duration,
    },
    /// Ends early when the sender of the receiver beside it is dropped.
    ReadOverview(OverviewRead, oneshot::Receiver<()>),
    ReadLibrary(LibrarySection),
    ReadSources(SourcesRead),
    Library {
        request: RequestId,
        change: LibraryChange,
    },
    Queue {
        request: RequestId,
        command: QueueCommand,
        seen_revision: u64,
    },
    ExtendQueue {
        request: RequestId,
    },
    FetchCover {
        url: String,
    },
    FetchLibraryPicture {
        url: String,
    },
}

/// Posts messages to the UI thread and wakes it.
#[derive(Clone)]
struct Outbox {
    messages: mpsc::Sender<BridgeMessage>,
    waker: Waker,
}

impl Outbox {
    fn post(&self, message: BridgeMessage) {
        // The receiving end is gone only when the `Bridge` was dropped; nobody is left to wake.
        if self.messages.send(message).is_err() {
            return;
        }
        (self.waker)();
    }
}

pub struct Bridge {
    handles: Handles,
    jobs: tokio_mpsc::UnboundedSender<Job>,
    messages: mpsc::Receiver<BridgeMessage>,
    finished: mpsc::Receiver<()>,
    thread: JoinHandle<()>,
}

impl Bridge {
    /// Starts the thread and connects every device of `configuration`. With a configuration
    /// the core rejects (duplicate names) the bridge runs without devices and logs the reason.
    pub fn start(configuration: Configuration, waker: impl Fn() + Send + Sync + 'static) -> Self {
        Self::launch(configuration, Arc::new(waker), |configuration| {
            Devices::start(configuration)
        })
    }

    /// Like `start`, with other ports for the devices named in `ports`, for the simulator.
    #[cfg(feature = "test-support")]
    pub fn start_with_ports(
        configuration: Configuration,
        ports: BTreeMap<String, denon_core::DevicePorts>,
        waker: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::launch(configuration, Arc::new(waker), move |configuration| {
            Devices::start_with_ports(configuration, &ports)
        })
    }

    fn launch(
        configuration: Configuration,
        waker: Waker,
        start_devices: impl FnOnce(&Configuration) -> Result<Devices, Error> + Send + 'static,
    ) -> Self {
        let (message_sender, messages) = mpsc::channel();
        let (job_sender, job_receiver) = tokio_mpsc::unbounded_channel();
        let (ready_sender, ready) = mpsc::channel();
        let (finished_sender, finished) = mpsc::channel();
        let outbox = Outbox {
            messages: message_sender,
            waker,
        };
        let thread = thread::Builder::new()
            .name(THREAD_NAME.to_owned())
            .spawn(move || {
                run(
                    &configuration,
                    start_devices,
                    job_receiver,
                    &outbox,
                    &ready_sender,
                );
                drop(finished_sender);
            })
            .expect("the operating system starts a thread");
        // The thread ends without handing over a map only when it could not start the
        // receivers; the bridge then has no devices.
        let handles = ready.recv().unwrap_or_default();
        Self {
            handles,
            jobs: job_sender,
            messages,
            finished,
            thread,
        }
    }

    /// Synchronous; `None` for a device that is not configured.
    pub fn snapshot(&self, device: &str) -> Option<Snapshot> {
        self.handles.get(device).map(ReceiverHandle::snapshot)
    }

    /// Queues `command`; its outcome arrives as `BridgeMessage::Result` carrying `request`.
    /// `loud` lifts the core's quiet volume limit, which it checks again when the command's
    /// turn comes.
    pub fn submit(
        &self,
        device: &str,
        request: RequestId,
        command: Command,
        loud: bool,
    ) -> Result<(), SubmitError> {
        let work = Work::Send {
            request,
            command,
            loud,
        };
        self.queue(device, work)
    }

    /// Makes a sound mode menu entry active, in as many commands as the core needs; the
    /// outcome arrives as `BridgeMessage::Result` carrying `request`.
    pub fn select_sound_mode_entry(
        &self,
        device: &str,
        request: RequestId,
        category: KnownSoundModeCategory,
        name: String,
    ) -> Result<(), SubmitError> {
        self.queue(
            device,
            Work::SelectSoundModeEntry {
                request,
                category,
                name,
            },
        )
    }

    /// Brings each speaker to its curve, in as many commands as the core needs; the outcome
    /// arrives as `BridgeMessage::Result` carrying `request`.
    pub fn set_equalizer_curves(
        &self,
        device: &str,
        request: RequestId,
        curves: SpeakerCurves,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::SetEqualizerCurves { request, curves })
    }

    /// Edits the HEOS queue; the outcome arrives as `BridgeMessage::QueueResult` carrying
    /// `request`.
    pub fn control_queue(
        &self,
        device: &str,
        request: RequestId,
        command: QueueCommand,
        seen_revision: u64,
    ) -> Result<(), SubmitError> {
        let work = Work::Queue {
            request,
            command,
            seen_revision,
        };
        self.queue(device, work)
    }

    /// Reads the next queue page; the outcome arrives as `BridgeMessage::QueueResult`.
    pub fn extend_queue(&self, device: &str, request: RequestId) -> Result<(), SubmitError> {
        self.queue(device, Work::ExtendQueue { request })
    }

    /// Sends a HEOS playback command; the HEOS reply arrives as `BridgeMessage::Result`
    /// carrying `request`.
    pub fn control_playback(
        &self,
        device: &str,
        request: RequestId,
        command: PlaybackCommand,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::Playback { request, command })
    }

    /// Jumps within the HEOS title `title`; the outcome arrives as `BridgeMessage::Result` carrying
    /// `request`.
    pub fn seek(
        &self,
        device: &str,
        request: RequestId,
        title: u64,
        position: Duration,
    ) -> Result<(), SubmitError> {
        let work = Work::Seek {
            request,
            title,
            position,
        };
        self.queue(device, work)
    }

    /// Asks the core for a read of the TVs and the HDMI signal; the values arrive as events.
    pub fn refresh_hdmi(&self, device: &str) -> Result<(), SubmitError> {
        self.queue(device, Work::RefreshHdmi)
    }

    /// Asks the core for setup menu values again; a changed value arrives as an event.
    pub fn refresh_setup_values(
        &self,
        device: &str,
        queries: BTreeSet<SetupQuery>,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::RefreshSetupValues(queries))
    }

    /// Reads the Dirac slots with their channel gains and delays; the answer arrives as
    /// `BridgeMessage::DiracSlots`.
    pub fn read_dirac_slots(&self, device: &str) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadDiracSlots)
    }

    /// Reads the speaker setup; the values arrive as state changes, the distances page's unit
    /// and speakers as `BridgeMessage::SpeakerSetup`, numbered `read`.
    pub fn read_speaker_setup(&self, device: &str, read: u64) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadSpeakerSetup(read))
    }

    /// Reads the graphic EQ's setting and its curves; the snapshot holds them when the answer
    /// arrives as `BridgeMessage::GraphicEq`, numbered `read`.
    pub fn read_graphic_eq(&self, device: &str, read: u64) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadGraphicEq(read))
    }

    /// Reads the lists of the HDMI diagnostics; the snapshot holds them when the answer arrives as
    /// `BridgeMessage::HdmiDiagnostics`, numbered `read`.
    pub fn read_hdmi_diagnostics(&self, device: &str, read: u64) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadHdmiDiagnostics(read))
    }

    /// Runs one of the receiver's own HDMI tests, which takes seconds; the outcome arrives as
    /// `BridgeMessage::HdmiTest`.
    pub fn run_hdmi_test(&self, device: &str, test: HdmiTest) -> Result<(), SubmitError> {
        self.queue(device, Work::RunHdmiTest(test))
    }

    /// Reads the HDMI settings a cable test may change; they arrive as
    /// `BridgeMessage::CableTestPrepared`, to be kept on the disk before `run_cable_test`.
    pub fn prepare_cable_test(&self, device: &str) -> Result<(), SubmitError> {
        self.queue(device, Work::PrepareCableTest)
    }

    /// Runs the cable test and puts the settings of `record` back; the outcome arrives as
    /// `BridgeMessage::CableTest`.
    pub fn run_cable_test(
        &self,
        device: &str,
        record: Box<CableTestRecord>,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::RunCableTest(record))
    }

    /// Puts the settings of `record` back; the outcome arrives as
    /// `BridgeMessage::CableTestRestored`.
    pub fn restore_after_cable_test(
        &self,
        device: &str,
        record: Box<CableTestRecord>,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::RestoreAfterCableTest(record))
    }

    /// Reads what differs from `record`; it arrives as `BridgeMessage::HdmiSettingsCompared`.
    pub fn compare_hdmi_settings(
        &self,
        device: &str,
        record: Box<CableTestRecord>,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::CompareHdmiSettings(record))
    }

    /// Reads the source lists and the Inputs pages; the answer arrives as
    /// `BridgeMessage::InputSetup`.
    pub fn read_input_setup(&self, device: &str, read: u64) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadInputSetup(read))
    }

    /// Asks the receiver for one setup value; the snapshot holds it when the answer arrives as
    /// `BridgeMessage::SetupValue`, numbered `read`.
    pub fn read_setup_value(
        &self,
        device: &str,
        kind: SetupValueKind,
        read: u64,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadSetupValue(kind, read))
    }

    /// Sends the receiver's own reset, then reads the source setup again; the answer arrives as
    /// `BridgeMessage::InputSetup`.
    pub fn set_input_defaults(
        &self,
        device: &str,
        defaults: InputDefaults,
        read: u64,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::SetInputDefaults(defaults, read))
    }

    /// Reads one page of the receiver's overview; the answer arrives as
    /// `BridgeMessage::Overview` unless the returned `RunningRead` is dropped before. The
    /// receiver's other reads wait for this one, and one page takes it seconds.
    pub fn read_overview(
        &self,
        device: &str,
        read: OverviewRead,
    ) -> Result<RunningRead, SubmitError> {
        let (wanted, unwanted) = oneshot::channel();
        self.queue(device, Work::ReadOverview(read, unwanted))?;
        Ok(RunningRead { _wanted: wanted })
    }

    /// Reads one library section; the page arrives as `BridgeMessage::Library`.
    pub fn read_library(&self, device: &str, section: LibrarySection) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadLibrary(section))
    }

    /// Reads music sources, a level or a search page; the answer arrives as
    /// `BridgeMessage::Sources`.
    pub fn read_sources(&self, device: &str, read: SourcesRead) -> Result<(), SubmitError> {
        self.queue(device, Work::ReadSources(read))
    }

    /// Plays a library entry or changes the favourites; the HEOS reply arrives as
    /// `BridgeMessage::Result` carrying `request`.
    pub fn change_library(
        &self,
        device: &str,
        request: RequestId,
        change: LibraryChange,
    ) -> Result<(), SubmitError> {
        self.queue(device, Work::Library { request, change })
    }

    /// Downloads and decodes the cover at `url`; the answer arrives as `BridgeMessage::Cover`.
    pub fn fetch_cover(&self, device: &str, url: String) -> Result<(), SubmitError> {
        self.queue(device, Work::FetchCover { url })
    }

    /// Downloads and decodes the picture of a library entry; the answer arrives as
    /// `BridgeMessage::LibraryPicture`.
    pub fn fetch_library_picture(&self, device: &str, url: String) -> Result<(), SubmitError> {
        self.queue(device, Work::FetchLibraryPicture { url })
    }

    fn queue(&self, device: &str, work: Work) -> Result<(), SubmitError> {
        let handle = self.handles.get(device).ok_or(SubmitError::UnknownDevice)?;
        let job = Job {
            device: device.to_owned(),
            handle: handle.clone(),
            work,
        };
        self.jobs.send(job).map_err(|_| SubmitError::Stopped)
    }

    pub fn drain(&self) -> Vec<BridgeMessage> {
        self.messages.try_iter().collect()
    }

    /// Stops the receivers and the thread. Gives up waiting after `SHUTDOWN_DEADLINE`.
    pub fn shutdown(self) {
        // Closing the job channel is the signal for the thread to wind down.
        drop(self.jobs);
        match self.finished.recv_timeout(SHUTDOWN_DEADLINE) {
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!("the bridge thread did not stop in time; leaving it behind");
            }
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                if self.thread.join().is_err() {
                    tracing::error!("the bridge thread panicked");
                }
            }
        }
    }
}

fn run(
    configuration: &Configuration,
    start_devices: impl FnOnce(&Configuration) -> Result<Devices, Error>,
    mut jobs: tokio_mpsc::UnboundedReceiver<Job>,
    outbox: &Outbox,
    ready: &mpsc::Sender<Handles>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "cannot start the bridge runtime");
            return;
        }
    };
    runtime.block_on(async {
        let devices = match start_devices(configuration) {
            Ok(devices) => devices,
            Err(error) => {
                tracing::error!(%error, "cannot start the receivers");
                return;
            }
        };
        let handles: Handles = devices
            .names()
            .filter_map(|name| {
                let handle = devices.get(name)?;
                Some((name.to_owned(), handle.clone()))
            })
            .collect();
        // Subscribing before the first await: the actors cannot publish before then, so no
        // event of the first connection is missed.
        for (name, handle) in &handles {
            let events = handle.subscribe();
            tokio::spawn(forward_events(name.clone(), events, outbox.clone()));
        }
        if ready.send(handles).is_err() {
            return;
        }
        while let Some(job) = jobs.recv().await {
            tokio::spawn(run_job(job, outbox.clone()));
        }
        devices.shutdown().await;
    });
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN_BUDGET);
}

async fn forward_events(device: String, mut events: broadcast::Receiver<Event>, outbox: Outbox) {
    loop {
        let message = match events.recv().await {
            Ok(event) => BridgeMessage::Event {
                device: device.clone(),
                event,
                told_at: Instant::now(),
            },
            Err(RecvError::Lagged(missed)) => {
                tracing::warn!(device, missed, "events lost; asking for a resync");
                BridgeMessage::Resync {
                    device: device.clone(),
                }
            }
            Err(RecvError::Closed) => return,
        };
        outbox.post(message);
    }
}

async fn send_as_permitted(
    handle: &ReceiverHandle,
    command: Command,
    loud: bool,
) -> Result<Confirmation, Error> {
    if loud {
        return handle.send_allowing_loud(command).await;
    }
    handle.send(command).await
}

async fn run_job(job: Job, outbox: Outbox) {
    let message = match job.work {
        Work::Send {
            request,
            command,
            loud,
        } => BridgeMessage::Result {
            device: job.device,
            request,
            result: send_as_permitted(&job.handle, command, loud)
                .await
                .map(|confirmation| delivery(confirmation.sent)),
        },
        Work::SetEqualizerCurves { request, curves } => BridgeMessage::Result {
            device: job.device,
            request,
            result: job.handle.set_equalizer_curves(&curves).await.map(delivery),
        },
        Work::SelectSoundModeEntry {
            request,
            category,
            name,
        } => BridgeMessage::Result {
            device: job.device,
            request,
            result: sent(job.handle.select_sound_mode_entry(category, &name).await),
        },
        Work::Playback { request, command } => BridgeMessage::Result {
            device: job.device,
            request,
            result: sent(job.handle.control_playback(command).await),
        },
        Work::Seek {
            request,
            title,
            position,
        } => BridgeMessage::Result {
            device: job.device,
            request,
            result: sent(job.handle.seek(position, title).await),
        },
        Work::Queue {
            request,
            command,
            seen_revision,
        } => BridgeMessage::QueueResult {
            device: job.device,
            request,
            result: job.handle.control_queue(command, Some(seen_revision)).await,
        },
        Work::ExtendQueue { request } => BridgeMessage::QueueResult {
            device: job.device,
            request,
            result: job.handle.extend_queue().await,
        },
        Work::FetchCover { url } => BridgeMessage::Cover {
            device: job.device,
            result: load_picture(&url, decode_cover).await,
            url,
        },
        Work::FetchLibraryPicture { url } => BridgeMessage::LibraryPicture {
            device: job.device,
            result: load_picture(&url, decode_library_picture).await,
            url,
        },
        Work::RefreshHdmi => {
            if let Err(error) = job.handle.refresh_hdmi_information().await {
                tracing::warn!(device = %job.device, %error, "HDMI read refused");
            }
            return;
        }
        Work::RefreshSetupValues(queries) => {
            if let Err(error) = job.handle.refresh_setup_values(queries).await {
                tracing::warn!(device = %job.device, %error, "setup value read refused");
            }
            return;
        }
        Work::ReadDiracSlots => {
            // Asked again here: whether the receiver tells a new export by itself is not known.
            let layout = Command::Query(QueryTarget::DiracLayoutChanges);
            let (result, asked) =
                tokio::join!(job.handle.read_dirac_slots(), job.handle.send(layout));
            if let Err(error) = asked {
                tracing::debug!(device = %job.device, %error, "Dirac layout state not read");
            }
            BridgeMessage::DiracSlots {
                device: job.device,
                result,
            }
        }
        Work::ReadSpeakerSetup(read) => BridgeMessage::SpeakerSetup {
            device: job.device,
            read,
            result: job.handle.read_speaker_setup().await,
        },
        Work::ReadGraphicEq(read) => BridgeMessage::GraphicEq {
            device: job.device,
            read,
            result: job.handle.read_graphic_eq().await,
        },
        Work::ReadHdmiDiagnostics(read) => BridgeMessage::HdmiDiagnostics {
            device: job.device,
            read,
            result: job.handle.read_hdmi_diagnostics().await,
        },
        Work::RunHdmiTest(test) => BridgeMessage::HdmiTest {
            device: job.device,
            result: job.handle.run_hdmi_test(test).await,
        },
        Work::PrepareCableTest => BridgeMessage::CableTestPrepared {
            device: job.device,
            result: job.handle.prepare_cable_test().await.map(Box::new),
        },
        Work::RunCableTest(record) => BridgeMessage::CableTest {
            device: job.device,
            result: job.handle.run_cable_test(&record).await,
            record,
        },
        Work::RestoreAfterCableTest(record) => BridgeMessage::CableTestRestored {
            device: job.device,
            result: job.handle.restore_after_cable_test(&record).await,
            record,
        },
        Work::CompareHdmiSettings(record) => BridgeMessage::HdmiSettingsCompared {
            device: job.device,
            result: job.handle.differences_after_cable_test(&record).await,
        },
        Work::ReadInputSetup(read) => BridgeMessage::InputSetup {
            device: job.device,
            read,
            result: job.handle.read_input_setup().await,
        },
        Work::ReadSetupValue(kind, read) => {
            // Asked for by its kind, a list counts as answered with its first entry.
            let target = if kind.is_set_by_entry() {
                QueryTarget::SetupValues(kind.query())
            } else {
                QueryTarget::SetupValue(kind)
            };
            let query = Command::Query(target);
            BridgeMessage::SetupValue {
                device: job.device,
                read,
                result: job.handle.send(query).await.map(|_| ()),
            }
        }
        Work::SetInputDefaults(defaults, read) => {
            let reset = job.handle.set_input_defaults(defaults).await;
            let result = match reset {
                Ok(()) => job.handle.read_input_setup().await,
                Err(error) => Err(error),
            };
            BridgeMessage::InputSetup {
                device: job.device,
                read,
                result,
            }
        }
        Work::ReadOverview(read, unwanted) => {
            let result = tokio::select! {
                result = job.handle.read_overview(read.area) => result,
                _ = unwanted => return,
            };
            BridgeMessage::Overview {
                device: job.device,
                read,
                result,
            }
        }
        Work::ReadLibrary(section) => BridgeMessage::Library {
            device: job.device,
            section,
            result: job.handle.read_library(section).await,
        },
        Work::ReadSources(read) => BridgeMessage::Sources {
            device: job.device,
            result: read_sources(&job.handle, &read).await,
            read,
        },
        Work::Library { request, change } => BridgeMessage::Result {
            device: job.device,
            request,
            result: sent(change_library(&job.handle, change).await),
        },
    };
    outbox.post(message);
}

fn delivery(was_sent: bool) -> Delivery {
    if was_sent {
        return Delivery::Sent;
    }
    Delivery::AlreadySet
}

fn sent(result: Result<(), Error>) -> Result<Delivery, Error> {
    result.map(|()| Delivery::Sent)
}

async fn load_picture(
    url: &str,
    decode: fn(&[u8]) -> Result<CoverImage, String>,
) -> Result<CoverImage, String> {
    let url = url.to_owned();
    beside_the_receivers(async move {
        let bytes = denon_core::fetch_cover(&url)
            .await
            .map_err(|error| error.to_string())?;
        decode(&bytes)
    })
    .await
}

/// Runs `work` on a thread of its own. The bridge runtime is single-threaded and carries every
/// receiver connection: decoding a large picture blocks it, and so does Windows checking a
/// picture server's certificate, for seconds where the check cannot get through.
async fn beside_the_receivers<T: Send + 'static>(
    work: impl Future<Output = Result<T, String>> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?
            .block_on(work)
    })
    .await
    .map_err(|error| error.to_string())?
}

async fn change_library(handle: &ReceiverHandle, change: LibraryChange) -> Result<(), Error> {
    match change {
        LibraryChange::Play {
            item,
            switch_to_net: true,
        } => handle.select_source_and_play(&item).await,
        LibraryChange::Play {
            item,
            switch_to_net: false,
        } => handle.play_library_item(&item).await,
        LibraryChange::PlayBrowseEntry {
            entry,
            mode,
            switch_to_net: true,
        } => handle.select_source_and_play_entry(&entry, mode).await,
        LibraryChange::PlayBrowseEntry {
            entry,
            mode,
            switch_to_net: false,
        } => handle.play_entry(&entry, mode).await,
        LibraryChange::AddFavourite => handle.add_favourite().await,
        LibraryChange::RemoveFavourite(item) => handle.remove_favourite(&item).await,
    }
}

async fn read_sources(handle: &ReceiverHandle, read: &SourcesRead) -> Result<SourcesAnswer, Error> {
    match read {
        SourcesRead::List => Ok(SourcesAnswer::Sources(handle.music_sources().await?)),
        SourcesRead::Level { location, start } => {
            let page = handle.browse(location, *start).await?;
            if !read.reads_criteria() {
                return Ok(SourcesAnswer::Page(page));
            }
            let criteria = handle.search_criteria(location.source_id).await?;
            Ok(SourcesAnswer::TopLevel { page, criteria })
        }
        SourcesRead::Search {
            location,
            criterion,
            text,
            start,
        } => {
            let page = handle
                .search(location.source_id, criterion.id, text, *start)
                .await?;
            Ok(SourcesAnswer::Page(page))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::beside_the_receivers;

    #[test]
    fn a_blocking_picture_download_does_not_hold_up_the_receivers() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let (release, blocked) = std::sync::mpsc::channel();
            let download = tokio::spawn(beside_the_receivers(async move {
                let released = blocked.recv_timeout(Duration::from_secs(10));
                released.map_err(|_| "held up the receivers".to_owned())
            }));
            tokio::time::sleep(Duration::from_millis(20)).await;
            release.send(()).expect("the download still runs");
            assert_eq!(download.await.expect("no panic"), Ok(()));
        });
    }
}

//! The session as Kotlin uses it: from a thread without any runtime, on the real clock.

use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::Thread;
use std::time::{Duration, Instant};

use denon_core::{SimulatedReceiver, SimulatorProfile};
use denon_mobile::{
    CommandOutcome, Connection, CoverError, CurvesState, DeviceError, EqualizerSpeakerChoice,
    FoundDevice, FoundStatus, ReceiverListener, ReceiverView, Session, SettingChange, SettingId,
    SettingOption, SimulatedNetwork, ZoneId,
};
use tempfile::TempDir;

const DEADLINE: Duration = Duration::from_secs(30);
const HOST: &str = "127.0.0.1";

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs one call the way Kotlin's coroutines do: polled on a thread that knows no tokio.
fn wait<T>(call: impl Future<Output = T>) -> T {
    let mut call = std::pin::pin!(call);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    loop {
        if let Poll::Ready(result) = call.as_mut().poll(&mut Context::from_waker(&waker)) {
            return result;
        }
        std::thread::park();
    }
}

struct Sender(Mutex<mpsc::Sender<ReceiverView>>);

impl ReceiverListener for Sender {
    fn changed(&self, view: ReceiverView) {
        // The test may have ended.
        let _ = self.0.lock().unwrap().send(view);
    }
}

fn listener() -> (Arc<Sender>, mpsc::Receiver<ReceiverView>) {
    let (sender, views) = mpsc::channel();
    (Arc::new(Sender(Mutex::new(sender))), views)
}

fn wait_for(
    views: &mpsc::Receiver<ReceiverView>,
    wanted: impl Fn(&ReceiverView) -> bool,
) -> ReceiverView {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let view = views.recv_timeout(left).expect("told in time");
        if wanted(&view) {
            return view;
        }
    }
}

struct Bench {
    receiver: SimulatedReceiver,
    folder: TempDir,
    session: Arc<Session>,
    /// Last, so that the simulator still runs while the session ends.
    _simulator: tokio::runtime::Runtime,
}

impl Bench {
    fn new() -> Self {
        let simulator = tokio::runtime::Runtime::new().unwrap();
        let receiver = simulator.block_on(SimulatedReceiver::start(SimulatorProfile::X3800h));
        let folder = tempfile::tempdir().unwrap();
        let network = SimulatedNetwork {
            ports: receiver.device_ports(),
            search_address: receiver.ssdp_address(),
        };
        let files = folder.path().to_str().unwrap().to_owned();
        Self {
            session: Session::with_simulator(files, network),
            receiver,
            folder,
            _simulator: simulator,
        }
    }

    fn found(&self) -> FoundDevice {
        let found = self.session.check_address(format!(" {HOST} "));
        wait(found).expect("the simulator answers")
    }

    fn write_configuration(&self, text: &str) {
        std::fs::write(self.configuration(), text).unwrap();
    }

    fn configuration(&self) -> std::path::PathBuf {
        self.folder.path().join("config.toml")
    }

    fn names(&self) -> Vec<String> {
        let devices = wait(self.session.devices()).unwrap();
        devices.into_iter().map(|device| device.name).collect()
    }
}

fn files_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name());
    names.map(|name| name.into_string().unwrap()).collect()
}

#[test]
fn a_receiver_is_found_saved_opened_and_set_from_a_plain_thread() {
    let bench = Bench::new();
    assert!(bench.names().is_empty());
    let found = bench.found();
    assert_eq!(found.status, FoundStatus::New);
    let device = wait(bench.session.add_device(found)).unwrap();
    let (listener, views) = listener();
    let number = wait(bench.session.open(device.name, listener)).unwrap();
    wait_for(&views, |view| view.main.takes_commands);
    let set = wait(bench.session.set_volume_dragging(ZoneId::Main, -33.0));
    assert_eq!(set, CommandOutcome::Confirmed);
    let view = wait_for(&views, |view| view.main.volume == Some(-33.0));
    assert_eq!(view.session, number);
    wait(bench.session.disconnect());
    wait_for(&views, |view| view.connection == Connection::Disconnected);
    let after = wait(bench.session.set_muted(ZoneId::Main, true));
    assert_eq!(after, CommandOutcome::NotConnected);
}

#[test]
fn settings_levels_and_curves_are_changed_from_a_plain_thread() {
    let bench = Bench::new();
    let found = bench.found();
    wait(bench.session.add_device(found.clone())).unwrap();
    let (listener, views) = listener();
    wait(bench.session.open(found.name, listener)).unwrap();
    wait_for(&views, |view| view.connection == Connection::Online);
    let confirmed = CommandOutcome::Confirmed;
    assert_eq!(wait(bench.session.select_dirac_slot(None)), confirmed);
    let bright = SettingChange::Option {
        option: SettingOption::Bright,
    };
    let dimmer = bench.session.set_setting(SettingId::Dimmer, bright);
    assert_eq!(wait(dimmer), confirmed);
    let step = bench.session.step_channel_level("FL".to_owned(), true);
    assert_eq!(wait(step), confirmed);
    bench.session.show_equalizer(true);
    let is_ready = |view: &ReceiverView| {
        let equalizer = view.equalizer.as_ref();
        equalizer.is_some_and(|it| it.state == CurvesState::Read && it.block.is_none())
    };
    let reading = wait_for(&views, is_ready).equalizer.unwrap().reading;
    let all = EqualizerSpeakerChoice::All;
    let set = bench
        .session
        .set_equalizer_band(reading, all.clone(), 0, 30);
    assert_eq!(wait(set), confirmed);
    let flat = bench.session.flatten_equalizer(reading, all.clone());
    assert_eq!(wait(flat), confirmed);
    bench.session.read_equalizer_again();
    let is_newer = |view: &ReceiverView| {
        is_ready(view)
            && view
                .equalizer
                .as_ref()
                .is_some_and(|it| it.reading > reading)
    };
    let view = wait_for(&views, is_newer);
    assert_eq!(view.equalizer.unwrap().curves[0].bands, [0; 9]);
}

#[test]
fn the_search_tells_new_saved_and_moved_receivers_apart() {
    let bench = Bench::new();
    let search = || {
        let mut found = wait(bench.session.search());
        assert_eq!(found.len(), 1, "{found:?}");
        found.remove(0)
    };
    let found = search();
    assert_eq!(found.status, FoundStatus::New);
    let device = wait(bench.session.add_device(found.clone())).unwrap();
    assert_eq!(device.host, HOST);
    assert_eq!(search().status, FoundStatus::Saved);
    let again = wait(bench.session.add_device(found)).unwrap();
    assert_eq!(again, device, "not saved twice");
    let text = std::fs::read_to_string(bench.configuration()).unwrap();
    bench.write_configuration(&text.replace(HOST, "192.0.2.10"));
    let moved = search();
    let name = device.name.clone();
    let host = "192.0.2.10".to_owned();
    assert_eq!(moved.status, FoundStatus::Moved { name, host });
    let corrected = wait(bench.session.add_device(moved)).unwrap();
    assert_eq!(corrected, device);
    assert_eq!(bench.names().len(), 1);
}

#[test]
fn an_address_without_a_receiver_finds_nothing() {
    let bench = Bench::new();
    bench.receiver.set_http_available(false);
    let nothing = wait(bench.session.check_address(HOST.to_owned()));
    assert_eq!(nothing, None);
}

const TWO_DEVICES: &str = "# My receivers\n[[devices]]\nname = \"Living room\"\nhost = \"192.0.2.10\"\n\n[[devices]]\nname = \"Bedroom\"\nhost = \"192.0.2.11\"\n";

#[test]
fn a_receiver_is_renamed_unless_the_name_cannot_be_used() {
    let bench = Bench::new();
    bench.write_configuration(TWO_DEVICES);
    let rename = |name: &str, new_name: &str| {
        let session = &bench.session;
        wait(session.rename_device(name.to_owned(), new_name.to_owned()))
    };
    assert_eq!(rename("Bedroom", " Kitchen "), Ok(()));
    assert_eq!(bench.names(), ["Living room", "Kitchen"]);
    assert_eq!(
        rename("Kitchen", "living ROOM"),
        Err(DeviceError::NameTaken)
    );
    assert_eq!(rename("Kitchen", "  "), Err(DeviceError::NameEmpty));
    assert_eq!(rename("Kitchen", "all"), Err(DeviceError::NameReserved));
    assert_eq!(rename("Attic", "Cellar"), Err(DeviceError::NoSuchDevice));
    let text = std::fs::read_to_string(bench.configuration()).unwrap();
    assert!(text.starts_with("# My receivers"), "{text}");
}

#[test]
fn removing_the_last_receiver_keeps_its_file_as_a_copy() {
    let bench = Bench::new();
    bench.write_configuration(TWO_DEVICES);
    let remove = |name: &str| wait(bench.session.remove_device(name.to_owned()));
    assert_eq!(remove("Living room"), Ok(()));
    assert_eq!(bench.names(), ["Bedroom"]);
    assert_eq!(remove("Bedroom"), Ok(()));
    assert!(bench.names().is_empty());
    assert!(!bench.configuration().exists());
    let copies = files_in(bench.folder.path());
    let texts = copies
        .iter()
        .map(|name| std::fs::read_to_string(bench.folder.path().join(name)).unwrap());
    assert!(texts.into_iter().any(|text| !text.contains("Living room")));
    assert_eq!(remove("Bedroom"), Err(DeviceError::NoSuchDevice));
}

#[test]
fn removing_the_open_receiver_ends_its_connection() {
    let bench = Bench::new();
    let device = wait(bench.session.add_device(bench.found())).unwrap();
    let (listener, views) = listener();
    wait(bench.session.open(device.name.clone(), listener)).unwrap();
    let renamed = "Kitchen".to_owned();
    wait(bench.session.rename_device(device.name, renamed.clone())).unwrap();
    wait(bench.session.remove_device(renamed)).unwrap();
    wait_for(&views, |view| view.connection == Connection::Disconnected);
}

#[test]
fn a_damaged_file_is_told_and_can_be_put_aside() {
    let bench = Bench::new();
    bench.write_configuration("[[devices]\nnot a list");
    let damaged = wait(bench.session.devices());
    assert!(
        matches!(damaged, Err(DeviceError::Damaged { .. })),
        "{damaged:?}"
    );
    let found = bench.found();
    let refused = wait(bench.session.add_device(found.clone()));
    assert!(matches!(refused, Err(DeviceError::Damaged { .. })));
    wait(bench.session.reset_devices()).unwrap();
    assert!(bench.names().is_empty());
    assert_eq!(files_in(bench.folder.path()).len(), 1, "the copy");
    wait(bench.session.add_device(found)).unwrap();
    assert_eq!(bench.names().len(), 1);
}

#[test]
fn a_cover_that_cannot_be_loaded_says_so() {
    let bench = Bench::new();
    let refused = wait(bench.session.cover("file:///cover.png".to_owned()));
    assert!(matches!(refused, Err(CoverError::Failed { .. })));
}

/// The last reference may go while a listener still hangs, and on any thread.
#[test]
fn dropping_the_session_waits_for_nothing() {
    struct Hanging(Mutex<mpsc::Receiver<()>>);
    impl ReceiverListener for Hanging {
        fn changed(&self, _: ReceiverView) {
            let _ = self.0.lock().unwrap().recv_timeout(DEADLINE);
        }
    }
    let Bench {
        receiver: _receiver,
        folder: _folder,
        session,
        _simulator,
    } = {
        let bench = Bench::new();
        wait(bench.session.add_device(bench.found())).unwrap();
        bench
    };
    let name = wait(session.devices()).unwrap().remove(0).name;
    let (_release, held) = mpsc::channel();
    let hanging = Arc::new(Hanging(Mutex::new(held)));
    wait(session.open(name, hanging)).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    drop(session);
    assert!(started.elapsed() < Duration::from_secs(1));
}

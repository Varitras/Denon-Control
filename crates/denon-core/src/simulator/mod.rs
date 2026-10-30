//! A receiver on localhost for tests. Telnet, HTTP and HEOS reproduce the behaviour measured
//! on the real devices, fed from the sanitised fixtures of `denon-protocol`.

mod heos;
mod http;
mod sound_mode_menu;
mod ssdp;
mod telnet;

pub use ssdp::SsdpAnswer;

use std::collections::HashMap;
use std::future::Future;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

use crate::actor::DevicePorts;
use crate::telnet_io::{LineBuffer, LineTooLong, READ_CHUNK_LENGTH};

/// Relative to this file, so the fixtures are compiled in and `cargo test` works from anywhere.
macro_rules! fixture {
    ($path:literal) => {
        include_str!(concat!("../../../denon-protocol/tests/fixtures/", $path))
    };
}
use fixture;

const SIMULATOR_HOST: &str = "127.0.0.1";
/// Small enough that a fragment ends inside one line and another starts inside the next.
const SPLIT_FRAGMENT_LENGTH: usize = 3;
/// Without a pause the fragments would coalesce again in the socket buffers.
const SPLIT_FRAGMENT_PAUSE: Duration = Duration::from_millis(5);
/// Long enough for a real clock to move, short enough not to slow a test's start.
const CLOCK_PROBE: Duration = Duration::from_millis(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimulatorProfile {
    /// Dirac model with Web Control on 11080.
    X3800h,
    /// Audyssey model without Dirac, with Web Control over TLS on 10443.
    X3600h,
}

struct AjaxFixture {
    area: &'static str,
    config_type: &'static str,
    body: &'static str,
}

struct Fixtures {
    telnet: &'static str,
    /// The sound mode menu the simulator starts from; `None` replays the capture's lines only.
    sound_mode_menu: Option<&'static str>,
    /// Answers to the sound detail queries; a model without it answers none of them.
    sound_details: Option<&'static str>,
    /// Answers to the device detail queries; a model without it answers none of them.
    device_details: Option<&'static str>,
    /// Zone 2 setting answers the Telnet capture lacks; replayed like the capture's lines.
    zone2_settings: Option<&'static str>,
    /// Speaker distances and the `SSTTL` mirror the Telnet capture lacks.
    speaker_setup: Option<&'static str>,
    device_info: &'static str,
    status_lite: &'static str,
    ajax: &'static [AjaxFixture],
    dirac_slots: Option<&'static str>,
    /// Address placeholder of this model's entry in the sanitised HEOS player list.
    heos_player_address: &'static str,
}

impl SimulatorProfile {
    fn fixtures(self) -> Fixtures {
        match self {
            Self::X3800h => Fixtures {
                telnet: fixture!("telnet/x3800h.txt"),
                sound_mode_menu: Some(fixture!("telnet/x3800h_sound_mode_menu.txt")),
                sound_details: Some(fixture!("telnet/x3800h_sound_details.txt")),
                device_details: Some(fixture!("telnet/x3800h_device_details.txt")),
                zone2_settings: Some(fixture!("telnet/x3800h_zone2_settings.txt")),
                speaker_setup: Some(fixture!("telnet/x3800h_speaker_setup.txt")),
                device_info: fixture!("http/deviceinfo_x3800h.xml"),
                status_lite: fixture!("http/statuslite_x3800h.xml"),
                ajax: &[
                    AjaxFixture {
                        area: "globals",
                        config_type: "4",
                        body: fixture!("http/ajax_globals_4_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "audio",
                        config_type: "9",
                        body: fixture!("http/ajax_audio_9_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "globals",
                        config_type: "12",
                        body: fixture!("http/ajax_globals_12_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "info",
                        config_type: "2",
                        body: fixture!("http/ajax_info_2_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "speakers",
                        config_type: "4",
                        body: fixture!("http/ajax_speakers_4_x3800h.xml"),
                    },
                ],
                dirac_slots: Some(fixture!("http/dirac_slots.json")),
                heos_player_address: "HOST_1",
            },
            Self::X3600h => Fixtures {
                telnet: fixture!("telnet/x3600h.txt"),
                sound_mode_menu: None,
                sound_details: None,
                device_details: None,
                zone2_settings: None,
                speaker_setup: None,
                device_info: fixture!("http/deviceinfo_x3600h.xml"),
                status_lite: fixture!("http/statuslite_x3600h.xml"),
                ajax: &[
                    AjaxFixture {
                        area: "globals",
                        config_type: "4",
                        body: fixture!("http/ajax_globals_4_x3600h.xml"),
                    },
                    AjaxFixture {
                        area: "audio",
                        config_type: "9",
                        body: fixture!("http/ajax_audio_9_x3600h.xml"),
                    },
                    AjaxFixture {
                        area: "globals",
                        config_type: "12",
                        body: fixture!("http/ajax_globals_12_x3600h.xml"),
                    },
                ],
                dirac_slots: None,
                heos_player_address: "HOST_2",
            },
        }
    }
}

pub struct SimulatedReceiver {
    profile: SimulatorProfile,
    telnet: Arc<telnet::TelnetSide>,
    http: Arc<http::HttpSide>,
    heos: Arc<heos::HeosSide>,
    ssdp: Arc<ssdp::SsdpSide>,
    telnet_address: SocketAddr,
    http_address: SocketAddr,
    tls_address: SocketAddr,
    /// Accepts and drops every connection, like a Web Control port the model does not have.
    closed_address: SocketAddr,
    heos_address: SocketAddr,
    acceptors: Vec<JoinHandle<()>>,
}

impl SimulatedReceiver {
    /// Binds Telnet, HTTP, HTTPS and HEOS to free ports on 127.0.0.1; call inside a tokio
    /// runtime.
    pub async fn start(profile: SimulatorProfile) -> Self {
        let real_clock = runtime_clock_is_real();
        let fixtures = profile.fixtures();
        let telnet = Arc::new(telnet::TelnetSide::new(
            fixtures.telnet,
            fixtures.sound_mode_menu,
            fixtures.sound_details,
            fixtures.device_details,
            fixtures.zone2_settings,
            fixtures.speaker_setup,
        ));
        let heos = Arc::new(heos::HeosSide::new(
            fixtures.heos_player_address,
            SIMULATOR_HOST,
        ));
        let http = Arc::new(http::HttpSide::new(fixtures, Arc::clone(&telnet)));
        let tls = http::tls_acceptor();
        let (telnet_listener, telnet_address) = bind().await;
        let (http_listener, http_address) = bind().await;
        let (tls_listener, tls_address) = bind().await;
        let (closed_listener, closed_address) = bind().await;
        let (heos_listener, heos_address) = bind().await;
        let ssdp_socket = UdpSocket::bind((SIMULATOR_HOST, 0))
            .await
            .expect("simulator binds a localhost UDP port");
        let ssdp = Arc::new(ssdp::SsdpSide::new(
            ssdp_socket
                .local_addr()
                .expect("bound socket has an address"),
        ));

        let telnet_side = Arc::clone(&telnet);
        let http_side = Arc::clone(&http);
        let tls_side = Arc::clone(&http);
        let heos_side = Arc::clone(&heos);
        let acceptors = vec![
            tokio::spawn(accept_loop(telnet_listener, move |stream| {
                telnet::serve(stream, Arc::clone(&telnet_side), real_clock)
            })),
            tokio::spawn(accept_loop(http_listener, move |stream| {
                http::serve(stream, Arc::clone(&http_side))
            })),
            tokio::spawn(accept_loop(tls_listener, move |stream| {
                http::serve_tls(stream, tls.clone(), Arc::clone(&tls_side))
            })),
            tokio::spawn(accept_loop(closed_listener, |stream| async move {
                drop(stream);
            })),
            tokio::spawn(accept_loop(heos_listener, move |stream| {
                heos::serve(stream, Arc::clone(&heos_side), real_clock)
            })),
            tokio::spawn(ssdp::serve(
                ssdp_socket,
                Arc::clone(&ssdp),
                format!("http://{http_address}/"),
            )),
        ];
        Self {
            profile,
            telnet,
            http,
            heos,
            ssdp,
            telnet_address,
            http_address,
            tls_address,
            closed_address,
            heos_address,
            acceptors,
        }
    }

    /// The ports a `Receiver` needs to reach this simulator. Web Control answers on the
    /// candidate the profile's model uses; the other candidate drops every connection.
    pub fn device_ports(&self) -> DevicePorts {
        let (web_control_http, web_control_https) = match self.profile {
            SimulatorProfile::X3800h => (self.http_address.port(), self.closed_address.port()),
            SimulatorProfile::X3600h => (self.closed_address.port(), self.tls_address.port()),
        };
        DevicePorts {
            telnet: self.telnet_address.port(),
            device_info: self.http_address.port(),
            web_control_http,
            web_control_https,
            dirac: self.http_address.port(),
            heos: self.heos_address.port(),
        }
    }

    /// Web Control over TLS with a self-signed certificate generated at start; every profile
    /// has it, `device_ports` only points the X3600H at it.
    pub fn web_control_tls_address(&self) -> SocketAddr {
        self.tls_address
    }

    pub fn telnet_address(&self) -> SocketAddr {
        self.telnet_address
    }

    pub fn http_address(&self) -> SocketAddr {
        self.http_address
    }

    /// `http://127.0.0.1:<port>`; Device info, AppCommand, `/ajax` and Dirac share this server.
    pub fn http_base(&self) -> String {
        format!("http://{}", self.http_address)
    }

    /// The UDP address an `M-SEARCH` can be sent to; it answers like the receiver's SSDP.
    pub fn ssdp_address(&self) -> SocketAddr {
        self.ssdp.address
    }

    /// Later searches get `answer` instead of the default device types.
    pub fn set_ssdp_answer(&self, answer: SsdpAnswer) {
        self.ssdp.set_answer(answer);
    }

    pub fn heos_address(&self) -> SocketAddr {
        self.heos_address
    }

    /// `true` acts like `PWSTANDBY` from the remote, `false` like `PWON`; both are broadcast.
    pub fn set_standby(&self, standby: bool) {
        self.telnet.set_standby(standby);
    }

    /// Closes every Telnet and HEOS connection; new connections are still accepted.
    pub fn drop_connections(&self) {
        self.telnet.clients.close_all();
        self.heos.close_all();
    }

    /// Serves `body` as `Deviceinfo.xml` from now on, like another model; set it before a
    /// client connects, because the capabilities are read once per synchronisation.
    pub fn replace_device_info(&self, body: String) {
        self.http.replace_device_info(body);
    }

    /// The profile's `Deviceinfo.xml`.
    pub fn device_info(&self) -> &'static str {
        self.profile.fixtures().device_info
    }

    /// Serves `body` for the Web Control page `area` / `type=config_type` from now on, like a
    /// receiver whose page content changed.
    pub fn replace_ajax_page(&self, area: &str, config_type: &str, body: String) {
        self.http.replace_ajax_page(area, config_type, body);
    }

    /// How often the Web Control page `area` / `type=config_type` was requested.
    pub fn ajax_reads(&self, area: &str, config_type: &str) -> usize {
        self.http.ajax_reads(area, config_type)
    }

    /// Answers Web Control sound mode sets without acting on them, like a receiver that ignores
    /// the app.
    pub fn set_web_sound_mode_ignored(&self, ignored: bool) {
        self.http.set_web_sound_mode_ignored(ignored);
    }

    /// Web Control sound mode sets (entry or category) the simulator applied.
    pub fn web_sound_mode_sets(&self) -> usize {
        self.http.web_sound_mode_sets()
    }

    /// Sends `line` to every Telnet client and applies it, like a change made with the remote.
    pub fn inject_line(&self, line: &str) {
        self.telnet.inject_line(line);
    }

    /// Every line the Telnet clients sent, dropped ones included, with its arrival time.
    pub fn sent_lines(&self) -> Vec<(Instant, String)> {
        self.telnet.sent_lines()
    }

    /// How many Telnet commands were dropped for following the previous one, of any client,
    /// too closely.
    pub fn lost_commands(&self) -> usize {
        self.telnet.lost_commands()
    }

    /// While `false`, Telnet commands are recorded but never answered, like a receiver whose
    /// network stack hung with the connection still open.
    pub fn set_answering(&self, answering: bool) {
        self.telnet.answering.store(answering, Ordering::SeqCst);
    }

    /// Delivers outgoing Telnet bytes in small fragments, so lines straddle reads.
    pub fn set_split_reads(&self, split: bool) {
        self.telnet.split_reads.store(split, Ordering::SeqCst);
    }

    /// Serves `body` for the AppCommand `name` from now on, instead of the fixture.
    pub fn replace_app_command(&self, name: &str, body: String) {
        self.http.replace_app_command(name, body);
    }

    /// How often the AppCommand `name` was requested.
    pub fn app_command_reads(&self, name: &str) -> usize {
        self.http.app_command_reads(name)
    }

    /// The request targets (path and query) answered with 503, in order.
    pub fn http_refused_paths(&self) -> Vec<String> {
        self.http.refused_targets()
    }

    /// While `false`, every HTTP request is answered with 503.
    pub fn set_http_available(&self, available: bool) {
        self.http.set_available(available);
    }

    /// Sends a raw HEOS event line to the clients registered for change events.
    pub fn inject_heos_event(&self, line: &str) {
        self.heos.inject_event(line);
    }

    /// Later now-playing answers name `song` instead of the fixture's title.
    pub fn set_now_playing_song(&self, song: &str) {
        self.heos.set_now_playing_song(song);
    }

    /// The now-playing `type`: `station` (the fixture's) or `song` for a track source.
    pub fn set_heos_media_kind(&self, kind: &str) {
        self.heos.set_media_kind(kind);
    }

    /// Plays the first of `songs` and lists them all as the queue.
    pub fn set_heos_queue(&self, songs: &[&str]) {
        self.heos.set_queue(songs);
    }

    /// Sends a progress event for the receiver's player to registered clients.
    pub fn inject_heos_progress(&self, position_milliseconds: u64, duration_milliseconds: u64) {
        self.heos
            .inject_progress(position_milliseconds, duration_milliseconds);
    }

    /// Every playback command line received (set_play_state, play_next, play_previous,
    /// set_play_mode), in order.
    pub fn heos_playback_requests(&self) -> Vec<String> {
        self.heos.playback_requests()
    }

    /// How often `command` was requested over HEOS since start.
    pub fn heos_command_count(&self, command: &str) -> usize {
        self.heos.command_count(command)
    }

    /// Every later HEOS answer, with the events it causes, waits `delay`.
    pub fn set_heos_reply_delay(&self, delay: Duration) {
        self.heos.set_reply_delay(delay);
    }

    /// The next request of `command` answers `fail` with `text`.
    pub fn fail_heos_command(&self, command: &str, text: &str) {
        self.heos.fail_command(command, text);
    }

    pub fn heos_connections(&self) -> usize {
        self.heos.connections.count()
    }

    /// Every HEOS connection accepted since start, closed ones included.
    pub fn heos_connections_opened(&self) -> u64 {
        self.heos.connections.opened()
    }

    /// Closes every HEOS connection, Telnet stays up.
    pub fn drop_heos_connections(&self) {
        self.heos.close_all();
    }

    /// Resolves once exactly `count` HEOS clients are connected.
    pub async fn wait_for_heos_connections(&self, count: usize) {
        self.heos.connections.wait_for_exactly(count).await;
    }

    /// Resolves once at least `count` Telnet clients are connected; a finished TCP handshake
    /// alone does not mean the simulator has registered the client yet.
    pub async fn wait_for_telnet_clients(&self, count: usize) {
        self.telnet.clients.wait_for(count).await;
    }

    /// Resolves once exactly `count` Telnet clients are connected, for example none after a
    /// client has shut down.
    pub async fn wait_for_telnet_clients_exactly(&self, count: usize) {
        self.telnet.clients.wait_for_exactly(count).await;
    }
}

impl Drop for SimulatedReceiver {
    fn drop(&mut self) {
        for acceptor in &self.acceptors {
            acceptor.abort();
        }
        self.drop_connections();
    }
}

async fn bind() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind((SIMULATOR_HOST, 0))
        .await
        .expect("simulator binds a localhost port");
    let address = listener
        .local_addr()
        .expect("bound listener has an address");
    (listener, address)
}

/// Connection tasks live in the loop's `JoinSet`, so aborting the loop on drop also ends
/// every connection it accepted.
async fn accept_loop<Serve, Connection>(listener: TcpListener, serve: Serve)
where
    Serve: Fn(TcpStream) -> Connection,
    Connection: Future<Output = ()> + Send + 'static,
{
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { return };
                connections.spawn(serve(stream));
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Outgoing {
    Bytes(Vec<u8>),
    Close,
}

pub(super) type ClientId = u64;

/// Connected clients of one port, so the simulator can broadcast and disconnect them.
#[derive(Default)]
struct Clients {
    table: Mutex<ClientTable>,
    count: watch::Sender<usize>,
}

#[derive(Default)]
struct ClientTable {
    next_id: ClientId,
    senders: HashMap<ClientId, UnboundedSender<Outgoing>>,
}

impl Clients {
    fn add(&self, sender: UnboundedSender<Outgoing>) -> ClientId {
        let mut table = lock(&self.table);
        let id = table.next_id;
        table.next_id += 1;
        table.senders.insert(id, sender);
        self.count.send_replace(table.senders.len());
        id
    }

    fn insert(&self, id: ClientId, sender: UnboundedSender<Outgoing>) {
        let mut table = lock(&self.table);
        table.senders.insert(id, sender);
        self.count.send_replace(table.senders.len());
    }

    fn remove(&self, id: ClientId) {
        let mut table = lock(&self.table);
        table.senders.remove(&id);
        self.count.send_replace(table.senders.len());
    }

    fn broadcast(&self, bytes: &[u8]) {
        let mut table = lock(&self.table);
        table
            .senders
            .retain(|_, sender| sender.send(Outgoing::Bytes(bytes.to_vec())).is_ok());
        self.count.send_replace(table.senders.len());
    }

    fn close_all(&self) {
        let mut table = lock(&self.table);
        for (_, sender) in table.senders.drain() {
            // A client that is already gone needs no close.
            let _ = sender.send(Outgoing::Close);
        }
        self.count.send_replace(0);
    }

    async fn wait_for(&self, count: usize) {
        self.wait_until(|connected| connected >= count).await;
    }

    async fn wait_for_exactly(&self, count: usize) {
        self.wait_until(|connected| connected == count).await;
    }

    async fn wait_until(&self, wanted: impl Fn(usize) -> bool) {
        let mut receiver = self.count.subscribe();
        receiver
            .wait_for(|connected| wanted(*connected))
            .await
            .expect("the count sender lives as long as the registry");
    }

    fn count(&self) -> usize {
        *self.count.borrow()
    }

    fn opened(&self) -> ClientId {
        lock(&self.table).next_id
    }
}

/// Runs one line-based client connection until either side closes it. Every complete line
/// goes to `handle_line` together with the sender for direct replies.
/// When a line arrived, by the runtime's clock (virtual in paused tests) and by the wall clock;
/// the wall stamp is `None` when the line was already waiting before the reader looked.
#[derive(Debug, Clone, Copy)]
pub(super) struct Arrival {
    pub(super) runtime: Instant,
    wall: Option<std::time::Instant>,
}

impl Arrival {
    fn now() -> Self {
        Self {
            runtime: Instant::now(),
            wall: Some(std::time::Instant::now()),
        }
    }

    /// The larger of both gaps: in paused tests only the runtime clock moves, on the real clock
    /// only the wall stamp taken on arrival is exact (the runtime may read late). `None` when
    /// either arrival is unknown: such a gap is not judged.
    pub(super) fn since(&self, earlier: &Self) -> Option<Duration> {
        let wall = self.wall?.duration_since(earlier.wall?);
        Some(self.runtime.duration_since(earlier.runtime).max(wall))
    }
}

/// A paused test clock stands still while the runtime does not park, a real one moves with a
/// sleep of the thread.
fn runtime_clock_is_real() -> bool {
    let before = Instant::now();
    std::thread::sleep(CLOCK_PROBE);
    Instant::now() > before
}

async fn serve_lines<Handle>(
    stream: TcpStream,
    clients: &Clients,
    split_reads: Option<Arc<AtomicBool>>,
    real_clock: bool,
    handle_line: Handle,
) where
    Handle: FnMut(ClientId, &UnboundedSender<Outgoing>, Vec<u8>, Arrival),
{
    // Losing Nagle only delays echoes; the simulator still works.
    let _ = stream.set_nodelay(true);
    let (sender, outgoing) = unbounded_channel();
    let id = clients.add(sender.clone());
    let connection = Connection {
        id,
        sender: &sender,
        outgoing,
        split_reads,
    };
    if real_clock {
        serve_on_threads(stream, connection, handle_line).await;
    } else {
        serve_on_runtime(stream, connection, handle_line).await;
    }
    clients.remove(id);
}

struct Connection<'a> {
    id: ClientId,
    sender: &'a UnboundedSender<Outgoing>,
    outgoing: UnboundedReceiver<Outgoing>,
    split_reads: Option<Arc<AtomicBool>>,
}

fn splits(split_reads: Option<&Arc<AtomicBool>>) -> bool {
    split_reads.is_some_and(|flag| flag.load(Ordering::SeqCst))
}

/// Paused tests: everything on the runtime, so its clock cannot run ahead of a read.
async fn serve_on_runtime<Handle>(
    stream: TcpStream,
    connection: Connection<'_>,
    mut handle_line: Handle,
) where
    Handle: FnMut(ClientId, &UnboundedSender<Outgoing>, Vec<u8>, Arrival),
{
    let Connection {
        id,
        sender,
        mut outgoing,
        split_reads,
    } = connection;
    let (mut read_half, mut write_half) = stream.into_split();
    // Reading and writing run side by side: a command is stamped when it arrives, not after a
    // long answer has been written (otherwise commands 120 ms apart looked simultaneous).
    let reading = async {
        let mut buffer = LineBuffer::default();
        let mut chunk = [0_u8; READ_CHUNK_LENGTH];
        loop {
            let count = match read_half.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(count) => count,
            };
            buffer.extend(&chunk[..count]);
            loop {
                match buffer.next_line() {
                    Ok(Some(line)) => handle_line(id, sender, line, Arrival::now()),
                    Ok(None) => break,
                    // A client that never ends its line is cut off, as the reader does.
                    Err(LineTooLong) => return,
                }
            }
        }
    };
    let writing = async {
        while let Some((bytes, closing)) = next_bytes(outgoing.recv().await, &mut outgoing) {
            let split = splits(split_reads.as_ref());
            if write(&mut write_half, &bytes, split).await.is_err() || closing {
                return;
            }
        }
    };
    tokio::select! {
        () = reading => {}
        () = writing => {}
    }
}

/// Real clock: a thread per direction, so a command is stamped when its bytes arrive even while
/// the runtime is starved of CPU (measured 2026-10-30: two commands 150 ms apart were read at once
/// and counted as too soon). Blocking mode belongs to the socket, not to one handle, so the
/// writer moves to a thread too.
async fn serve_on_threads<Handle>(
    stream: TcpStream,
    connection: Connection<'_>,
    mut handle_line: Handle,
) where
    Handle: FnMut(ClientId, &UnboundedSender<Outgoing>, Vec<u8>, Arrival),
{
    let Connection {
        id,
        sender,
        outgoing,
        split_reads,
    } = connection;
    let Ok(socket) = stream.into_std() else {
        return;
    };
    let clones = socket
        .set_nonblocking(false)
        .and_then(|()| Ok((socket.try_clone()?, socket.try_clone()?)));
    let Ok((reading, writing)) = clones else {
        return;
    };
    // Ends both threads when this task ends or is aborted with the simulator.
    let _closer = ShutdownOnDrop(socket);
    let (lines, mut arrived) = unbounded_channel();
    std::thread::spawn(move || read_lines(reading, &lines));
    std::thread::spawn(move || write_lines(writing, outgoing, split_reads.as_ref()));
    while let Some((line, wall)) = arrived.recv().await {
        let arrival = Arrival {
            runtime: Instant::now(),
            wall,
        };
        handle_line(id, sender, line, arrival);
    }
}

struct ShutdownOnDrop(std::net::TcpStream);

impl Drop for ShutdownOnDrop {
    fn drop(&mut self) {
        // The peer may already be gone.
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

/// A read that returns sooner than this found its bytes already waiting: they came while the
/// thread was not watching (late start, descheduled), so their arrival time is unknown.
const WAITED_READ: Duration = Duration::from_millis(1);

fn read_lines(
    mut socket: std::net::TcpStream,
    lines: &UnboundedSender<(Vec<u8>, Option<std::time::Instant>)>,
) {
    let mut buffer = LineBuffer::default();
    let mut chunk = [0_u8; READ_CHUNK_LENGTH];
    loop {
        let watching_since = std::time::Instant::now();
        let count = match socket.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(count) => count,
        };
        let read_at = std::time::Instant::now();
        let waited = read_at.duration_since(watching_since) >= WAITED_READ;
        let wall = waited.then_some(read_at);
        buffer.extend(&chunk[..count]);
        loop {
            match buffer.next_line() {
                Ok(Some(line)) => {
                    if lines.send((line, wall)).is_err() {
                        return;
                    }
                }
                Ok(None) => break,
                // A client that never ends its line is cut off, as the reader does.
                Err(LineTooLong) => {
                    let _ = socket.shutdown(Shutdown::Both);
                    return;
                }
            }
        }
    }
}

fn write_lines(
    mut socket: std::net::TcpStream,
    mut outgoing: UnboundedReceiver<Outgoing>,
    split_reads: Option<&Arc<AtomicBool>>,
) {
    while let Some((bytes, closing)) = next_bytes(outgoing.blocking_recv(), &mut outgoing) {
        let split = splits(split_reads);
        let written = if split {
            bytes
                .chunks(SPLIT_FRAGMENT_LENGTH)
                .try_for_each(|fragment| {
                    socket.write_all(fragment)?;
                    std::thread::sleep(SPLIT_FRAGMENT_PAUSE);
                    Ok::<(), std::io::Error>(())
                })
        } else {
            socket.write_all(&bytes)
        };
        if written.is_err() || closing {
            break;
        }
    }
    // The peer may already be gone.
    let _ = socket.shutdown(Shutdown::Both);
}

/// The bytes of `first` plus everything already queued, and whether a close came with them;
/// `None` once the connection is to end.
fn next_bytes(
    first: Option<Outgoing>,
    outgoing: &mut UnboundedReceiver<Outgoing>,
) -> Option<(Vec<u8>, bool)> {
    let Some(Outgoing::Bytes(mut bytes)) = first else {
        return None;
    };
    while let Ok(next) = outgoing.try_recv() {
        match next {
            Outgoing::Bytes(more) => bytes.extend_from_slice(&more),
            Outgoing::Close => return Some((bytes, true)),
        }
    }
    Some((bytes, false))
}

async fn write(write_half: &mut OwnedWriteHalf, bytes: &[u8], split: bool) -> std::io::Result<()> {
    if !split {
        return write_half.write_all(bytes).await;
    }
    for fragment in bytes.chunks(SPLIT_FRAGMENT_LENGTH) {
        write_half.write_all(fragment).await?;
        tokio::time::sleep(SPLIT_FRAGMENT_PAUSE).await;
    }
    Ok(())
}

//! A receiver on localhost for tests. Telnet, HTTP and HEOS reproduce the behaviour measured
//! on the real devices, fed from the sanitised fixtures of `denon-protocol`.

mod cable_test;
mod hdmi_tests;
mod heos;
mod heos_browse;
mod heos_library;
mod http;
mod sound_mode_menu;
mod ssdp;
mod telnet;
mod transport;

pub use ssdp::SsdpAnswer;

use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use denon_protocol::LibrarySection;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

pub use self::heos::QueueReads;
pub use self::heos_browse::SimulatedMusic;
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
    /// Answers to the setup value queries the Telnet capture lacks.
    setup_values: &'static str,
    device_info: &'static str,
    status_lite: &'static str,
    ajax: &'static [AjaxFixture],
    dirac_slots: Option<&'static str>,
    has_hdmi_tests: bool,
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
                setup_values: concat!(
                    fixture!("telnet/x3800h_setup_values.txt"),
                    fixture!("telnet/x3800h_hdmi_diagnostics.txt")
                ),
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
                    AjaxFixture {
                        area: "inputs",
                        config_type: "2",
                        body: fixture!("http/ajax_inputs_2_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "inputs",
                        config_type: "3",
                        body: fixture!("http/ajax_inputs_3_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "inputs",
                        config_type: "4",
                        body: fixture!("http/ajax_inputs_4_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "audio",
                        config_type: "15",
                        body: fixture!("http/ajax_audio_15_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "video",
                        config_type: "15",
                        body: fixture!("http/ajax_video_15_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "inputs",
                        config_type: "7",
                        body: fixture!("http/ajax_inputs_7_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "speakers",
                        config_type: "21",
                        body: fixture!("http/ajax_speakers_21_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "network",
                        config_type: "14",
                        body: fixture!("http/ajax_network_14_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "account",
                        config_type: "10",
                        body: fixture!("http/ajax_account_10_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "general",
                        config_type: "24",
                        body: fixture!("http/ajax_general_24_x3800h.xml"),
                    },
                    AjaxFixture {
                        area: "advanced",
                        config_type: "17",
                        body: fixture!("http/ajax_advanced_17_x3800h.xml"),
                    },
                ],
                dirac_slots: Some(fixture!("http/dirac_slots.json")),
                has_hdmi_tests: true,
                heos_player_address: "HOST_1",
            },
            Self::X3600h => Fixtures {
                telnet: fixture!("telnet/x3600h.txt"),
                sound_mode_menu: None,
                sound_details: Some(fixture!("telnet/x3600h_sound_details.txt")),
                // It is assumed to take the sets the X3800H does; tried were those of Bluetooth.
                device_details: Some(fixture!("telnet/x3600h_device_details.txt")),
                zone2_settings: None,
                speaker_setup: None,
                setup_values: concat!(
                    fixture!("telnet/x3600h_setup_values.txt"),
                    fixture!("telnet/x3600h_sound_settings.txt")
                ),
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
                has_hdmi_tests: false,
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
        let mut telnet = telnet::TelnetSide::new(
            fixtures.telnet,
            fixtures.sound_mode_menu,
            fixtures.sound_details,
            fixtures.device_details,
            fixtures.zone2_settings,
            fixtures.speaker_setup,
            fixtures.setup_values,
        );
        if profile == SimulatorProfile::X3800h {
            telnet.send_curves_after_equalizer_speakers();
        }
        telnet.set_audyssey_calibrated(profile == SimulatorProfile::X3600h);
        let telnet = Arc::new(telnet);
        let heos = Arc::new(heos::HeosSide::new(
            fixtures.heos_player_address,
            SIMULATOR_HOST,
        ));
        let http = Arc::new(http::HttpSide::new(
            fixtures,
            Arc::clone(&telnet),
            transport::Transport::new(Arc::clone(&heos)),
        ));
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
            upnp: self.http_address.port(),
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

    /// Answers `Deviceinfo.xml` only after `delay` from now on, like a real receiver, which can take
    /// a second or more for it.
    pub fn delay_device_info(&self, delay: Duration) {
        self.http.delay_device_info(delay);
    }

    /// Serves `body` as the Dirac slot list from now on.
    pub fn replace_dirac_slots(&self, body: String) {
        self.http.replace_dirac_slots(body);
    }

    /// The profile's `Deviceinfo.xml`.
    pub fn device_info(&self) -> &'static str {
        self.profile.fixtures().device_info
    }

    /// Whether the receiver has an Audyssey calibration, as its web page tells it: without one every
    /// set of Audyssey is ignored. The X3600H profile has one at first, the X3800H profile never.
    pub fn set_audyssey_calibrated(&self, calibrated: bool) {
        let told = if calibrated { "1" } else { "2" };
        let page = format!("<Audyssey><Setup>{told}</Setup></Audyssey>");
        self.replace_ajax_page("audio", "9", page);
        self.telnet.set_audyssey_calibrated(calibrated);
    }

    /// Serves `body` for the Web Control page `area` / `type=config_type` from now on, like a
    /// receiver whose page content changed.
    pub fn replace_ajax_page(&self, area: &str, config_type: &str, body: String) {
        self.http.replace_ajax_page(area, config_type, body);
    }

    /// Answers the Web Control page `area` / `type=config_type` only after `delay`, like the
    /// speaker overview of the real receiver.
    pub fn delay_ajax_page(&self, area: &str, config_type: &str, delay: Duration) {
        self.http.delay_ajax_page(area, config_type, delay);
    }

    /// How often the Web Control page `area` / `type=config_type` was requested.
    pub fn ajax_reads(&self, area: &str, config_type: &str) -> usize {
        self.http.ajax_reads(area, config_type)
    }

    /// Like `ajax_reads`, but counting a request as soon as it arrives, before any delay.
    pub fn ajax_arrivals(&self, area: &str, config_type: &str) -> usize {
        self.http.ajax_arrivals(area, config_type)
    }

    /// Answers Web Control sound mode sets without acting on them, like a receiver that ignores
    /// the app.
    pub fn set_web_sound_mode_ignored(&self, ignored: bool) {
        self.http.set_web_sound_mode_ignored(ignored);
    }

    /// The queries of the Web Control Inputs sets received (`type=…&data=…`), in order.
    pub fn input_set_requests(&self) -> Vec<String> {
        self.http.input_set_requests()
    }

    fn hdmi_tests(&self) -> &hdmi_tests::HdmiTests {
        let tests = self.http.hdmi_tests.as_ref();
        tests.expect("only the X3800H profile has the HDMI tests")
    }

    /// The sets of the HDMI test pages received, as `type data`, in order.
    pub fn hdmi_test_sets(&self) -> Vec<String> {
        self.hdmi_tests().sets()
    }

    /// Tests of the page `type=page` end with `status` from now on instead of passing.
    pub fn set_hdmi_test_outcome(&self, page: &str, status: u16) {
        self.hdmi_tests().set_outcome(page, status);
    }

    /// The page tells `status` until it is started or ended, `None` that nothing runs: a test or a
    /// result of another client, or its acknowledgement.
    pub fn show_hdmi_test_status(&self, page: &str, status: Option<u16>) {
        self.hdmi_tests().show(page, status);
    }

    /// The page leaves every request unanswered while its test runs or shows a result.
    pub fn silence_hdmi_test(&self, page: &str) {
        self.hdmi_tests().silence(page);
    }

    /// Starts of HDMI tests are carried out from now on, but their answer never arrives.
    pub fn lose_hdmi_test_start_answers(&self) {
        self.hdmi_tests().lose_start_answers();
    }

    /// Starts of HDMI tests are carried out from now on, but answered with an error.
    pub fn fail_hdmi_test_start_answers(&self) {
        self.hdmi_tests().fail_start_answers();
    }

    /// Starts and ends of HDMI tests are answered from now on, but the page stays as it is.
    pub fn ignore_hdmi_test_sets(&self) {
        self.hdmi_tests().ignore_sets();
    }

    /// Ends of HDMI tests are answered with an error from now on.
    pub fn refuse_hdmi_test_ends(&self) {
        self.hdmi_tests().refuse_ends();
    }

    /// Every limit, 4K/8K format and HDCP setting of the HDMI inputs, as Telnet lines and as the
    /// codes of the web page.
    pub fn hdmi_settings(&self) -> Vec<String> {
        let mut settings = self.telnet.hdmi_settings();
        settings.extend(self.http.cable_test.codes());
        settings
    }

    /// Changes the 4K/8K format and the maximum resolution of the source `token` without telling
    /// it, as in the receiver's own menu.
    pub fn set_hdmi_format(&self, token: &str, format: &str, maximum: &str) {
        self.change_in_setup_menu(&format!("SS48K{token}"), format);
        self.change_in_setup_menu(&format!("SYHDDMAX{token}"), maximum);
        self.http.cable_test.set_maximum(token, maximum);
    }

    /// The 4K/8K format changes, and is told, only `delay` after a limit of its source is set.
    pub fn delay_custom_format(&self, delay: Duration) {
        self.http.cable_test.delay_formats(delay);
    }

    /// The next `count` sets of a limit are answered with an error and not carried out.
    pub fn refuse_hdmi_limits(&self, count: usize) {
        self.http.cable_test.refuse_sets(count);
    }

    /// Sets of a limit are carried out from now on, but their answer never arrives.
    pub fn lose_hdmi_limit_answers(&self) {
        self.http.cable_test.lose_answers();
    }

    /// How long a cable test takes from now on, for tests on the real clock.
    pub fn set_cable_test_time(&self, time: Duration) {
        self.hdmi_tests().set_cable_test_time(time);
    }

    /// Cable tests find no rate that passes from now on.
    pub fn fail_cable_rates(&self) {
        self.http.cable_test.fail_every_rate();
    }

    /// Web Control sound mode sets (entry or category) the simulator applied.
    pub fn web_sound_mode_sets(&self) -> usize {
        self.http.web_sound_mode_sets()
    }

    /// Sends `line` to every Telnet client and applies it, like a change made with the remote.
    pub fn inject_line(&self, line: &str) {
        self.telnet.inject_line(line);
    }

    /// Offers the sound modes of `list`, lines of `OPSMLALL` with one of them active, and tells
    /// every client, as the receiver does when a signal of another kind arrives.
    pub fn replace_sound_mode_menu(&self, list: &str) {
        self.telnet.replace_sound_mode_menu(list);
    }

    /// Applies `line` like `inject_line`, but tells no client yet.
    pub fn change_unseen(&self, line: &str) {
        self.telnet.change_unseen(line);
    }

    /// Changes what the query of a setup value answers without sending it: the receiver does not
    /// tell a change made in its own setup menu (X3800H, 2026-12-19).
    pub fn change_in_setup_menu(&self, name: &str, value: &str) {
        self.telnet.change_in_setup_menu(name, value);
    }

    /// Changes what `SSINFAISFOR ?` answers without sending it: the receiver reports a new
    /// layout only when asked (413 answers, 1 unsolicited line in 66 captures, 2026-11-14).
    pub fn set_channel_layout(&self, layout: &str) {
        self.telnet.set_channel_layout(layout);
    }

    /// Changes what `SSINFSIGRES ?` answers without sending it: the receiver sent no resolution
    /// line within 10 s of a source switch, but answered the new one when asked (2026-11-14).
    pub fn set_resolution(&self, input: &str, output: &str) {
        self.telnet.set_resolution(input, output);
    }

    /// Changes what `SSINFSIGHDR ?` answers without sending it; `---` stands for a plain picture.
    pub fn set_hdr(&self, input: &str, output: &str) {
        self.telnet.set_hdr(input, output);
    }

    /// Every line the Telnet clients sent, dropped ones included, with its arrival time.
    pub fn sent_lines(&self) -> Vec<(Instant, String)> {
        self.telnet.sent_lines()
    }

    /// How many Telnet commands, of all clients, were dropped for following that client's
    /// previous command too closely.
    pub fn lost_commands(&self) -> usize {
        self.telnet.lost_commands()
    }

    /// While `false`, Telnet commands are recorded but never answered, like a receiver whose
    /// network stack hung with the connection still open.
    pub fn set_answering(&self, answering: bool) {
        self.telnet.answering.store(answering, Ordering::SeqCst);
    }

    /// These exact command lines are recorded but never answered from now on, everything else
    /// is answered: a receiver that skips one list of a read. An empty list answers all again.
    pub fn set_unanswered(&self, lines: &[&str]) {
        self.telnet.set_unanswered(lines);
    }

    /// These exact command lines are carried out from now on without any echo.
    pub fn set_silently_taken(&self, lines: &[&str]) {
        self.telnet.set_silently_taken(lines);
    }

    /// Answers `query` from now on with the first line at once and the others `tail_after` later.
    pub fn set_slow_list(&self, query: &str, tail_after: Duration) {
        self.telnet.set_slow_list(query, tail_after);
    }

    /// While `false`, the HDMI field queries go unanswered and everything else is answered, like
    /// a model without them or a receiver that stopped answering them.
    pub fn set_hdmi_answering(&self, answering: bool) {
        self.telnet
            .hdmi_answering
            .store(answering, Ordering::SeqCst);
    }

    /// `true` models a receiver whose Dirac filters are valid for its speaker layout: it takes a
    /// slot set while another slot is active. By default the filters have lost that validity, as
    /// on the X3800H in the probes of 2026-12-13, and such a slot drops to Off.
    pub fn set_dirac_filters_valid(&self, valid: bool) {
        self.telnet
            .dirac_filters_valid
            .store(valid, Ordering::SeqCst);
    }

    /// Delivers outgoing Telnet bytes in small fragments, so lines straddle reads.
    pub fn set_split_reads(&self, split: bool) {
        self.telnet.split_reads.store(split, Ordering::SeqCst);
    }

    /// Serves `body` for the AppCommand `name` from now on, instead of the fixture.
    pub fn replace_app_command(&self, name: &str, body: String) {
        self.http.replace_app_command(name, body);
    }

    /// What the UPnP service says about the Bluetooth headphones from now on: `CONNECTED`,
    /// `CONNECTING` or `DISCONNECTED`; `None` leaves the question without an answer.
    pub fn set_bluetooth_status(&self, status: Option<&'static str>) {
        self.http.set_bluetooth_status(status);
    }

    /// How often the UPnP service was asked about the Bluetooth headphones.
    pub fn bluetooth_status_reads(&self) -> usize {
        self.http.bluetooth_status_reads()
    }

    /// Every later AppCommand0300 answer waits `delay`.
    pub fn delay_app_command_0300(&self, delay: Duration) {
        self.http.delay_app_command_0300(delay);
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

    /// Replaces the HEOS favourites; entries get the ids `favourite-1`, `favourite-2`, ...
    pub fn set_heos_favourites(&self, names: &[&str]) {
        self.heos.set_favourites(names);
    }

    /// Replaces the HEOS history; ids `history-n` for stations, `track-n` for tracks.
    pub fn set_heos_history(&self, stations: &[&str], tracks: &[&str]) {
        self.heos.set_history(stations, tracks);
    }

    /// Replaces the HEOS playlists; ids (`cid`) `playlist-1`, `playlist-2`, ...
    pub fn set_heos_playlists(&self, names: &[&str]) {
        self.heos.set_playlists(names);
    }

    /// While `false`, every library request fails as not logged in.
    pub fn set_heos_signed_in(&self, signed_in: bool) {
        self.heos.set_signed_in(signed_in);
    }

    /// Replaces one list of the HEOS library, pictures included.
    pub fn set_heos_library(&self, section: LibrarySection, entries: Vec<SimulatedMusic>) {
        self.heos.set_library(section, entries);
    }

    /// Replaces one level of a music source: its top, or what `container` holds.
    pub fn set_heos_level(
        &self,
        source_id: i64,
        container: Option<&str>,
        entries: Vec<SimulatedMusic>,
    ) {
        self.heos.set_level(source_id, container, entries);
    }

    /// Replaces how `source_id` can be searched: number and name of each kind, and what it can
    /// find (by name, without case).
    pub fn set_heos_searches(&self, source_id: i64, kinds: &[(i64, &str, Vec<SimulatedMusic>)]) {
        self.heos.set_searches(source_id, kinds);
    }

    /// While set, every page of a level or search claims to start there.
    pub fn set_heos_page_start(&self, start: Option<usize>) {
        self.heos.set_claimed_start(start);
    }

    /// The picture of a music source in the list of sources.
    pub fn set_heos_source_picture(&self, source_id: i64, url: &str) {
        self.heos.set_source_picture(source_id, url);
    }

    /// Replaces the stations a search in `source_id` finds (by name, without case).
    pub fn set_heos_search_results(&self, source_id: i64, names: &[&str]) {
        self.heos.set_search_results(source_id, names);
    }

    /// Amazon (13) refuses by default, as measured without a sign-in.
    pub fn set_heos_service_refusing(&self, source_id: i64, refusing: bool) {
        self.heos.set_service_refusing(source_id, refusing);
    }

    /// Every `browse/…` request except the music source list, in order.
    pub fn heos_library_requests(&self) -> Vec<String> {
        self.heos.library_requests()
    }

    /// Sends a raw HEOS event line to the clients registered for change events.
    pub fn inject_heos_event(&self, line: &str) {
        self.heos.inject_event(line);
    }

    /// Later now-playing answers name `song` instead of the fixture's title.
    pub fn set_now_playing_song(&self, song: &str) {
        self.heos.set_now_playing_song(song);
    }

    /// HEOS has no title any more, as after its start, and announces it.
    pub fn play_nothing_on_heos(&self) {
        self.heos.play_nothing();
    }

    /// Later now-playing answers name `url` as the cover.
    pub fn set_heos_image_url(&self, url: &str) {
        self.heos.set_now_playing_image_url(url);
    }

    /// The now-playing `type`: `station` (the fixture's) or `song` for a track source.
    pub fn set_heos_media_kind(&self, kind: &str) {
        self.heos.set_media_kind(kind);
    }

    /// Plays the first of `songs` and lists them all as the queue.
    pub fn set_heos_queue(&self, songs: &[&str]) {
        self.heos.set_queue(songs);
    }

    /// `set_heos_queue` without a word to anyone, as when HEOS has told it already.
    pub fn replace_heos_queue(&self, songs: &[&str]) {
        self.heos.replace_queue(songs);
    }

    /// Sends a progress event for the receiver's player to registered clients.
    pub fn inject_heos_progress(&self, position_milliseconds: u64, duration_milliseconds: u64) {
        self.heos
            .inject_progress(position_milliseconds, duration_milliseconds);
    }

    /// HEOS tells that it stopped playing; synthetic after the HEOS CLI specification.
    pub fn inject_heos_playback_error(&self, reason: Option<&str>) {
        self.heos.inject_playback_error(reason);
    }

    /// Whether a title offers a jump from now on, as the UPnP service tells; a station never does.
    pub fn set_seek_offered(&self, offered: bool) {
        self.http.transport.set_offers_seek(offered);
    }

    /// While `true`, the UPnP service offers the jump and refuses each one.
    pub fn set_seek_refused(&self, refused: bool) {
        self.http.transport.set_refuses_seek(refused);
    }

    /// While `false`, the UPnP service knows nothing of what plays.
    pub fn set_transport_answering(&self, answering: bool) {
        self.http.transport.set_answering(answering);
    }

    /// Every later answer about what plays waits `delay`; a jump is carried out before.
    pub fn delay_transport(&self, delay: Duration) {
        self.http.transport.set_delay(delay);
    }

    /// How often the UPnP service was asked what it offers for the title that plays.
    pub fn seek_offer_reads(&self) -> usize {
        self.http.transport.offer_reads()
    }

    /// The target of every jump asked for, refused ones included, in order.
    pub fn seeks(&self) -> Vec<String> {
        self.http.transport.seeks()
    }

    /// Every queue editing line received (play_queue, remove_from_queue, move_queue_item,
    /// clear_queue, save_queue), in order.
    pub fn heos_queue_requests(&self) -> Vec<String> {
        self.heos.queue_requests()
    }

    /// The simulated queue's songs, in order.
    pub fn heos_queue(&self) -> Vec<String> {
        self.heos.queue()
    }

    /// How HEOS answers the reads of the queue from now on.
    pub fn set_heos_queue_reads(&self, reads: QueueReads) {
        self.heos.set_queue_reads(reads);
    }

    /// While `false`, queue edits raise no `player_queue_changed`.
    pub fn set_heos_queue_events(&self, on: bool) {
        self.heos.set_queue_events(on);
    }

    /// While `false`, the queue lists its songs without their qid, so none of them can be used.
    pub fn set_heos_queue_ids(&self, listed: bool) {
        self.heos.set_queue_ids(listed);
    }

    /// While `true`, a queue edit takes effect only when its `player_queue_changed` goes out,
    /// shortly after the success reply, as on the X3800H; by default it is applied before.
    pub fn set_heos_queue_edits_after_reply(&self, after: bool) {
        self.heos.set_edits_after_reply(after);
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

/// When a line was read, and whether that is its arrival. Only the paused clock gives exact
/// gaps: on the real clock a busy machine delays the simulator's reads by tens of milliseconds,
/// so commands that left the core 120 ms apart looked 18-99 ms apart (measured 2026-10-30), and the
/// 100 ms rule is not judged there.
#[derive(Debug, Clone, Copy)]
pub(super) struct Arrival {
    pub(super) at: Instant,
    known: bool,
}

impl Arrival {
    /// `None` when either arrival is unknown: such a gap is not judged.
    pub(super) fn since(&self, earlier: &Self) -> Option<Duration> {
        let both_known = self.known && earlier.known;
        both_known.then(|| self.at.duration_since(earlier.at))
    }
}

/// A paused test clock stands still while the runtime does not park, a real one moves with a
/// sleep of the thread.
fn runtime_clock_is_real() -> bool {
    let before = Instant::now();
    std::thread::sleep(CLOCK_PROBE);
    Instant::now() > before
}

/// Runs one line-based client connection until either side closes it. Every complete line
/// goes to `handle_line` together with the sender for direct replies.
async fn serve_lines<Handle>(
    stream: TcpStream,
    clients: &Clients,
    split_reads: Option<&AtomicBool>,
    real_clock: bool,
    mut handle_line: Handle,
) where
    Handle: FnMut(ClientId, &UnboundedSender<Outgoing>, Vec<u8>, Arrival),
{
    // Losing Nagle only delays echoes; the simulator still works.
    let _ = stream.set_nodelay(true);
    let (sender, mut outgoing) = unbounded_channel();
    let id = clients.add(sender.clone());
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
                    Ok(Some(line)) => {
                        let arrival = Arrival {
                            at: Instant::now(),
                            known: !real_clock,
                        };
                        handle_line(id, &sender, line, arrival);
                    }
                    Ok(None) => break,
                    // A client that never ends its line is cut off, as the reader does.
                    Err(LineTooLong) => return,
                }
            }
        }
    };
    let writing = async {
        while let Some(Outgoing::Bytes(mut bytes)) = outgoing.recv().await {
            let mut closing = false;
            while let Ok(next) = outgoing.try_recv() {
                match next {
                    Outgoing::Bytes(more) => bytes.extend_from_slice(&more),
                    Outgoing::Close => {
                        closing = true;
                        break;
                    }
                }
            }
            let split = split_reads.is_some_and(|flag| flag.load(Ordering::SeqCst));
            if write(&mut write_half, &bytes, split).await.is_err() || closing {
                return;
            }
        }
    };
    tokio::select! {
        () = reading => {}
        () = writing => {}
    }
    clients.remove(id);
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

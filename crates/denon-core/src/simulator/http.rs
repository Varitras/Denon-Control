use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};

use denon_protocol::{
    AV_TRANSPORT_PATH, HDMI_TESTS_AREA, INPUTS_AREA, KnownSoundModeCategory, WEB_SOUND_MODE_AREA,
    WEB_SOUND_MODE_LIST_TYPE, web_category_number,
};

use super::cable_test::{CABLE_TYPE, CableTest, LIMITS_TYPE};
use super::hdmi_tests::{HdmiTests, IDLE, Taken, telnet_line};
use super::sound_mode_menu::WebSoundModeSet;
use super::telnet::TelnetSide;
use super::transport::{Transport, TransportAnswer};
use super::{Fixtures, fixture, lock};
use crate::auxiliary::{
    AJAX_PREFIX, AJAX_SET_SUFFIX, AJAX_SUFFIX, AJAX_TYPE_PARAMETER, APP_COMMAND_PATH,
    DEVICE_INFO_PATH, DIRAC_SLOTS_PATH, STATUS_LITE_PATH,
};

/// Measured: the receiver answers a single-line AppCommand body with this empty `<rx>`.
const EMPTY_APP_COMMAND_RESPONSE: &str =
    "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<rx>\n</rx>\n";
/// The measured answer to an unknown AppCommand.
const APP_COMMAND_ERROR: &str = fixture!("http/appcommand_error.xml");
/// The answer to more than `MAXIMUM_APP_COMMANDS_PER_REQUEST` commands in one body.
const APP_COMMAND_TOO_MANY: &str = fixture!("http/appcommand_error_too_many.xml");
const EQ_SETTING: &str = "GetEQSetting";
/// The X3800H with Dirac off (measured 2026-11-14/15): `eqenable` offered with control 2.
const EQ_SETTING_OFFERED: &str = fixture!("http/appcommand0300_GetEQSetting_offered.xml");
const APP_COMMAND_FIXTURES: &[(&str, &str)] = &[
    (
        "GetAllZonePowerStatus",
        fixture!("http/appcommand_GetAllZonePowerStatus.xml"),
    ),
    (
        "GetAllZoneVolume",
        fixture!("http/appcommand_GetAllZoneVolume.xml"),
    ),
    ("GetZoneName", fixture!("http/appcommand_GetZoneName.xml")),
    (
        "GetQuickSelectName",
        fixture!("http/appcommand_GetQuickSelectName.xml"),
    ),
    (
        "GetSourceRename",
        fixture!("http/appcommand_GetSourceRename.xml"),
    ),
    // Answers of the X3800H (signal and device reads, measured 2026-10-24).
    ("GetAirPlay", fixture!("http/appcommand0300_GetAirPlay.xml")),
    ("GetSpotify", fixture!("http/appcommand0300_GetSpotify.xml")),
    (
        "GetSetupLock",
        fixture!("http/appcommand0300_GetSetupLock.xml"),
    ),
    (
        "GetMenuLock",
        fixture!("http/appcommand0300_GetMenuLock.xml"),
    ),
    // Answers of the X3800H in Multi Ch In with Dirac on (sound detail reads, measured 2026-10-24).
    (
        "GetDialogEnhancer",
        fixture!("http/appcommand0300_GetDialogEnhancer.xml"),
    ),
    (
        "GetAudioDelay",
        fixture!("http/appcommand0300_GetAudioDelay.xml"),
    ),
    (
        "GetRestorerMode",
        fixture!("http/appcommand0300_GetRestorerMode.xml"),
    ),
    (
        "GetBassSync",
        fixture!("http/appcommand0300_GetBassSync.xml"),
    ),
    (EQ_SETTING, fixture!("http/appcommand0300_GetEQSetting.xml")),
    (
        "GetSurroundParameter",
        fixture!("http/appcommand0300_GetSurroundParameter.xml"),
    ),
    (
        "GetAudyssey",
        fixture!("http/appcommand0300_GetAudyssey.xml"),
    ),
];
const RESPONSE_OPEN: &str = "<rx>\n";
const RESPONSE_CLOSE: &str = "</rx>";
const COMMAND_OPEN: &str = "<cmd";
const COMMAND_CLOSE: &str = "</cmd>";
const NAME_OPEN: &str = "<name>";
const NAME_CLOSE: &str = "</name>";

const GET: &str = "GET";
const POST: &str = "POST";
const APP_COMMAND_0300_PATH: &str = "/goform/AppCommand0300.xml";

const BLUETOOTH_STATUS_PATH: &str = "/ACT/control";
/// Recorded 2026-12-26 on the X3800H while it looked for headphones that were switched off.
const CONNECTING_HEADPHONES: &str = include_str!(
    "../../../denon-protocol/tests/fixtures/http/upnp_bluetooth_status_connecting.xml"
);

const XML_CONTENT_TYPE: &str = "text/xml; charset=utf-8";
const JSON_CONTENT_TYPE: &str = "application/json";
const TEXT_CONTENT_TYPE: &str = "text/plain";
const HEADER_END: &[u8] = b"\r\n\r\n";
const CONTENT_LENGTH_HEADER: &str = "content-length";
/// Far above any request the client sends; stops a broken peer from growing the buffer.
const MAXIMUM_HEADER_LENGTH: usize = 16 * 1024;
const READ_CHUNK_LENGTH: usize = 4096;
/// AppCommand bodies are a few hundred bytes; anything far larger is a broken client.
const MAXIMUM_BODY_LENGTH: usize = 64 * 1024;
const DATA_PARAMETER: &str = "data=";
const SOUND_MODE_ELEMENT: &str = "SoundMode";
const CATEGORY_ELEMENT: &str = "Genre";
/// A client that stalls mid-request must not keep a simulator task alive forever.
const HTTP_READ_DEADLINE: Duration = Duration::from_secs(2);
/// Deliberately not the test host: the client must accept the certificate because it is the
/// configured host's, not because the name in it matches.
const CERTIFICATE_NAME: &str = "receiver.invalid";

/// Longer than any client waits for an answer.
const NO_ANSWER: Duration = Duration::from_secs(60);

/// Web Control page key: area and `type` parameter.
type AjaxPage = (String, String);

pub(super) struct HttpSide {
    fixtures: Fixtures,
    /// The menu model behind the Web Control sound mode page lives with the Telnet state.
    telnet: Arc<TelnetSide>,
    web_sound_mode_sets: AtomicUsize,
    /// Answers sound mode sets without acting on them, like a receiver that ignores the app.
    web_sound_mode_ignored: AtomicBool,
    available: AtomicBool,
    /// Pages a test replaced, served instead of the fixture.
    replaced_ajax: Mutex<HashMap<AjaxPage, String>>,
    /// Pages answered only after a while.
    delayed_ajax: Mutex<HashMap<AjaxPage, Duration>>,
    ajax_reads: Mutex<HashMap<AjaxPage, usize>>,
    /// Pages asked for, counted before their delay: a request still waiting counts.
    ajax_arrivals: Mutex<HashMap<AjaxPage, usize>>,
    /// AppCommand answers a test replaced, by command name.
    replaced_app_commands: Mutex<HashMap<String, String>>,
    app_command_0300_delay: Mutex<Duration>,
    app_command_reads: Mutex<HashMap<String, usize>>,
    bluetooth_status: Mutex<Option<&'static str>>,
    bluetooth_status_reads: AtomicUsize,
    pub(super) transport: Transport,
    /// `Deviceinfo.xml` a test replaced, served instead of the fixture.
    replaced_device_info: Mutex<Option<String>>,
    device_info_delay: Mutex<Duration>,
    replaced_dirac_slots: Mutex<Option<String>>,
    /// Targets answered 503 while HTTP was unavailable, in order.
    refused_targets: Mutex<Vec<String>>,
    /// Queries of `/ajax/inputs/set_config` requests, in order; answered without acting, as
    /// the receiver's reset is not measured.
    input_set_requests: Mutex<Vec<String>>,
    /// `None` for a model without these pages.
    pub(super) hdmi_tests: Option<HdmiTests>,
    /// The cable test beside them, which also changes the limits of the inputs.
    pub(super) cable_test: CableTest,
}

impl HttpSide {
    pub(super) fn new(fixtures: Fixtures, telnet: Arc<TelnetSide>, transport: Transport) -> Self {
        let hdmi_tests = fixtures.has_hdmi_tests.then(HdmiTests::default);
        Self {
            hdmi_tests,
            cable_test: CableTest::default(),
            fixtures,
            telnet,
            web_sound_mode_sets: AtomicUsize::new(0),
            web_sound_mode_ignored: AtomicBool::new(false),
            available: AtomicBool::new(true),
            replaced_ajax: Mutex::new(HashMap::new()),
            delayed_ajax: Mutex::new(HashMap::new()),
            ajax_reads: Mutex::new(HashMap::new()),
            ajax_arrivals: Mutex::new(HashMap::new()),
            replaced_app_commands: Mutex::new(HashMap::new()),
            app_command_0300_delay: Mutex::new(Duration::ZERO),
            app_command_reads: Mutex::new(HashMap::new()),
            bluetooth_status: Mutex::new(Some("CONNECTED")),
            bluetooth_status_reads: AtomicUsize::new(0),
            transport,
            replaced_device_info: Mutex::new(None),
            device_info_delay: Mutex::new(Duration::ZERO),
            replaced_dirac_slots: Mutex::new(None),
            refused_targets: Mutex::new(Vec::new()),
            input_set_requests: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn set_bluetooth_status(&self, status: Option<&'static str>) {
        *lock(&self.bluetooth_status) = status;
    }

    pub(super) fn bluetooth_status_reads(&self) -> usize {
        self.bluetooth_status_reads.load(Ordering::SeqCst)
    }

    pub(super) fn input_set_requests(&self) -> Vec<String> {
        lock(&self.input_set_requests).clone()
    }

    pub(super) fn set_web_sound_mode_ignored(&self, ignored: bool) {
        self.web_sound_mode_ignored.store(ignored, Ordering::SeqCst);
    }

    pub(super) fn web_sound_mode_sets(&self) -> usize {
        self.web_sound_mode_sets.load(Ordering::SeqCst)
    }

    pub(super) fn replace_device_info(&self, body: String) {
        *lock(&self.replaced_device_info) = Some(body);
    }

    pub(super) fn delay_device_info(&self, delay: Duration) {
        *lock(&self.device_info_delay) = delay;
    }

    pub(super) fn replace_dirac_slots(&self, body: String) {
        *lock(&self.replaced_dirac_slots) = Some(body);
    }

    pub(super) fn replace_ajax_page(&self, area: &str, config_type: &str, body: String) {
        lock(&self.replaced_ajax).insert((area.to_owned(), config_type.to_owned()), body);
    }

    pub(super) fn delay_ajax_page(&self, area: &str, config_type: &str, delay: Duration) {
        lock(&self.delayed_ajax).insert((area.to_owned(), config_type.to_owned()), delay);
    }

    /// Counts the page `request` asks for and says how long it waits before its answer.
    fn arrive(&self, request: &Request) -> Option<Duration> {
        if request.target == APP_COMMAND_0300_PATH {
            return Some(*lock(&self.app_command_0300_delay));
        }
        if request.target == DEVICE_INFO_PATH {
            return Some(*lock(&self.device_info_delay));
        }
        let (path, query) = request.target.split_once('?')?;
        let page = ajax_page(path, query)?;
        *lock(&self.ajax_arrivals).entry(page.clone()).or_default() += 1;
        let (area, kind) = &page;
        let tests = self.hdmi_tests.as_ref();
        let is_silent = area == HDMI_TESTS_AREA && tests.is_some_and(|tests| tests.is_silent(kind));
        if is_silent {
            return Some(NO_ANSWER);
        }
        lock(&self.delayed_ajax).get(&page).copied()
    }

    pub(super) fn ajax_arrivals(&self, area: &str, config_type: &str) -> usize {
        let page = (area.to_owned(), config_type.to_owned());
        lock(&self.ajax_arrivals).get(&page).copied().unwrap_or(0)
    }

    pub(super) fn ajax_reads(&self, area: &str, config_type: &str) -> usize {
        let page = (area.to_owned(), config_type.to_owned());
        lock(&self.ajax_reads).get(&page).copied().unwrap_or(0)
    }

    pub(super) fn replace_app_command(&self, name: &str, body: String) {
        lock(&self.replaced_app_commands).insert(name.to_owned(), body);
    }

    pub(super) fn delay_app_command_0300(&self, delay: Duration) {
        *lock(&self.app_command_0300_delay) = delay;
    }

    pub(super) fn app_command_reads(&self, name: &str) -> usize {
        lock(&self.app_command_reads)
            .get(name)
            .copied()
            .unwrap_or(0)
    }

    pub(super) fn refused_targets(&self) -> Vec<String> {
        lock(&self.refused_targets).clone()
    }

    pub(super) fn set_available(&self, available: bool) {
        self.available.store(available, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Ok,
    BadRequest,
    NotFound,
    InternalServerError,
    ServiceUnavailable,
}

impl Status {
    fn line(self) -> &'static str {
        match self {
            Self::Ok => "200 OK",
            Self::BadRequest => "400 Bad Request",
            Self::NotFound => "404 Not Found",
            Self::InternalServerError => "500 Internal Server Error",
            Self::ServiceUnavailable => "503 Service Unavailable",
        }
    }
}

struct Request {
    method: String,
    target: String,
    body: String,
}

struct Response {
    status: Status,
    content_type: &'static str,
    body: String,
    /// Sent only after this long, with the request already carried out.
    after: Duration,
}

impl Response {
    fn ok(content_type: &'static str, body: &str) -> Self {
        Self {
            status: Status::Ok,
            content_type,
            body: body.to_owned(),
            after: Duration::ZERO,
        }
    }

    fn empty(status: Status) -> Self {
        Self {
            status,
            content_type: TEXT_CONTENT_TYPE,
            body: String::new(),
            after: Duration::ZERO,
        }
    }

    fn encode(&self) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.status.line(),
            self.content_type,
            self.body.len()
        );
        [head.as_bytes(), self.body.as_bytes()].concat()
    }
}

/// A fresh self-signed certificate, like the receivers ship for Web Control on 10443.
pub(super) fn tls_acceptor() -> TlsAcceptor {
    let certified = rcgen::generate_simple_self_signed(vec![CERTIFICATE_NAME.to_owned()])
        .expect("self-signed certificate");
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified.signing_key.serialize_der(),
    ));
    let provider = Arc::new(crate::tls::ring_provider());
    let configuration = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports the default protocol versions")
        .with_no_client_auth()
        .with_single_cert(vec![certified.cert.der().clone()], key)
        .expect("generated key matches its certificate");
    TlsAcceptor::from(Arc::new(configuration))
}

/// A failed handshake (the client refused the certificate) ends the connection unanswered.
pub(super) async fn serve_tls(stream: TcpStream, acceptor: TlsAcceptor, side: Arc<HttpSide>) {
    let Ok(Ok(stream)) = tokio::time::timeout(HTTP_READ_DEADLINE, acceptor.accept(stream)).await
    else {
        return;
    };
    serve(stream, side).await;
}

/// One request per connection, answered with `Connection: close`.
pub(super) async fn serve<Stream>(mut stream: Stream, side: Arc<HttpSide>)
where
    Stream: AsyncRead + AsyncWrite + Unpin,
{
    let request = tokio::time::timeout(HTTP_READ_DEADLINE, read_request(&mut stream))
        .await
        .ok()
        .flatten();
    if let Some(delay) = request.as_ref().and_then(|request| side.arrive(request)) {
        tokio::time::sleep(delay).await;
    }
    // Taken only now: a stalled request must still run into its read deadline.
    let mut hold = Some(ClockHold::start());
    let available = side.available.load(Ordering::SeqCst);
    let response = match request {
        None => Response::empty(Status::BadRequest),
        Some(request) if !available => {
            lock(&side.refused_targets).push(request.target.clone());
            Response::empty(Status::ServiceUnavailable)
        }
        Some(request) => route(&side, &request),
    };
    if !response.after.is_zero() {
        hold.take();
        tokio::time::sleep(response.after).await;
    }
    // The client may already be gone; there is nobody left to tell.
    let _ = stream.write_all(&response.encode()).await;
    let _ = stream.shutdown().await;
    wait_for_client_close(&mut stream).await;
}

/// Keeps tokio's paused clock still while it lives; a running clock is unaffected.
///
/// A paused runtime with nothing to do jumps to its next timer, even while bytes it already
/// wrote are still in transit on loopback: a large response (`Deviceinfo.xml`, 55 kB) then
/// timed out in the client after milliseconds of real time. Tokio does not auto-advance while
/// a blocking task runs, so the hold is a blocking task that ends when the hold is dropped.
struct ClockHold {
    _release: std::sync::mpsc::Sender<()>,
}

impl ClockHold {
    fn start() -> Self {
        let (release, released) = std::sync::mpsc::channel();
        tokio::task::spawn_blocking(move || {
            // Nothing is ever sent: `recv` returns once the sender is dropped.
            let _ = released.recv();
        });
        Self { _release: release }
    }
}

/// The client closes after reading a `Connection: close` response, so its end of stream
/// marks the response as delivered; an error ends the connection all the same.
async fn wait_for_client_close<Stream>(stream: &mut Stream)
where
    Stream: AsyncRead + Unpin,
{
    let mut chunk = [0_u8; READ_CHUNK_LENGTH];
    while let Ok(count) = stream.read(&mut chunk).await {
        if count == 0 {
            return;
        }
    }
}

async fn read_request<Stream>(stream: &mut Stream) -> Option<Request>
where
    Stream: AsyncRead + Unpin,
{
    let mut received = Vec::new();
    let mut chunk = [0_u8; READ_CHUNK_LENGTH];
    let header_length = loop {
        if let Some(position) = find(&received, HEADER_END) {
            break position + HEADER_END.len();
        }
        if received.len() > MAXIMUM_HEADER_LENGTH {
            return None;
        }
        let count = stream.read(&mut chunk).await.ok()?;
        if count == 0 {
            return None;
        }
        received.extend_from_slice(&chunk[..count]);
    };
    let head = String::from_utf8_lossy(&received[..header_length]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?.to_owned();
    let target = request_line.next()?.to_owned();
    request_line.next()?;
    let content_length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case(CONTENT_LENGTH_HEADER))
        .map_or(Some(0), |(_, value)| value.trim().parse::<usize>().ok())?;
    if content_length > MAXIMUM_BODY_LENGTH {
        return None;
    }
    let mut body = received[header_length..].to_vec();
    while body.len() < content_length {
        let count = stream.read(&mut chunk).await.ok()?;
        if count == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..count]);
    }
    body.truncate(content_length);
    Some(Request {
        method,
        target,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn route(side: &HttpSide, request: &Request) -> Response {
    let fixtures = &side.fixtures;
    let (path, query) = request
        .target
        .split_once('?')
        .unwrap_or((&request.target, ""));
    let not_found = || Response::empty(Status::NotFound);
    match (request.method.as_str(), path) {
        (GET, DEVICE_INFO_PATH) => {
            let replaced = lock(&side.replaced_device_info).clone();
            let body = replaced.as_deref().unwrap_or(fixtures.device_info);
            Response::ok(XML_CONTENT_TYPE, body)
        }
        (GET, STATUS_LITE_PATH) => Response::ok(XML_CONTENT_TYPE, fixtures.status_lite),
        (POST, APP_COMMAND_PATH | APP_COMMAND_0300_PATH) => {
            Response::ok(XML_CONTENT_TYPE, &app_command_response(side, &request.body))
        }
        (POST, BLUETOOTH_STATUS_PATH) if request.body.contains("GetBluetoothStatus") => {
            side.bluetooth_status_reads.fetch_add(1, Ordering::SeqCst);
            let status = *lock(&side.bluetooth_status);
            status.map_or_else(not_found, |status| {
                let answer = CONNECTING_HEADPHONES.replace("CONNECTING", status);
                Response::ok(XML_CONTENT_TYPE, &answer)
            })
        }
        (POST, AV_TRANSPORT_PATH) => transport_response(side, &request.body),
        (GET, DIRAC_SLOTS_PATH) => {
            let replaced = lock(&side.replaced_dirac_slots).clone();
            replaced
                .as_deref()
                .or(fixtures.dirac_slots)
                .map_or_else(not_found, |slots| Response::ok(JSON_CONTENT_TYPE, slots))
        }
        (GET, path) if is_web_sound_mode_set(path) => web_sound_mode_set(side, query),
        (GET, path) if is_input_set(path) => {
            lock(&side.input_set_requests).push(query.to_owned());
            Response::ok(XML_CONTENT_TYPE, "")
        }
        (GET, path) if is_hdmi_test_set(path) => {
            hdmi_test_set(side, query).unwrap_or_else(not_found)
        }
        (GET, path) => ajax_response(side, path, query).unwrap_or_else(not_found),
        _ => not_found(),
    }
}

fn transport_response(side: &HttpSide, body: &str) -> Response {
    let (status, body) = match side.transport.answer(body) {
        TransportAnswer::Done(answer) => (Status::Ok, answer),
        TransportAnswer::Refused(fault) => (Status::InternalServerError, fault),
        TransportAnswer::Unknown => return Response::empty(Status::NotFound),
    };
    Response {
        status,
        content_type: XML_CONTENT_TYPE,
        body,
        after: side.transport.delay(),
    }
}

/// The area a `set_config` request is for.
fn set_area(path: &str) -> Option<&str> {
    path.strip_prefix(AJAX_PREFIX)?
        .strip_suffix(AJAX_SET_SUFFIX)
}

fn is_input_set(path: &str) -> bool {
    set_area(path) == Some(INPUTS_AREA)
}

fn is_web_sound_mode_set(path: &str) -> bool {
    set_area(path) == Some(WEB_SOUND_MODE_AREA)
}

fn is_hdmi_test_set(path: &str) -> bool {
    set_area(path) == Some(HDMI_TESTS_AREA)
}

fn hdmi_test_set(side: &HttpSide, query: &str) -> Option<Response> {
    let tests = side.hdmi_tests.as_ref()?;
    let value = |name: &str| {
        let mut parameters = query.split('&');
        parameters.find_map(|parameter| parameter.strip_prefix(name))
    };
    let page = value(AJAX_TYPE_PARAMETER)?;
    let data = percent_decode(value(DATA_PARAMETER)?);
    if page == LIMITS_TYPE {
        tests.note(page, &data);
        return Some(limit_set(side, &data));
    }
    let taken = tests.set(page, &data);
    let lifts_a_limit =
        page == CABLE_TYPE && matches!(taken, Taken::Started) && !tests.ignores_sets();
    if lifts_a_limit {
        let playing = side.telnet.main_source();
        side.cable_test.lift(&playing);
        tell_maximum(side, &playing);
    }
    if let Some(line) = telnet_line(page, &taken) {
        side.telnet.inject_line(&line);
    }
    let mut response = Response::ok(XML_CONTENT_TYPE, "");
    match taken {
        Taken::Refused => return Some(Response::empty(Status::ServiceUnavailable)),
        Taken::Started if tests.fails_start_answers() => {
            return Some(Response::empty(Status::ServiceUnavailable));
        }
        Taken::Started if tests.loses_start_answers() => response.after = NO_ANSWER,
        Taken::Started | Taken::Ended => {}
    }
    Some(response)
}

/// Measured: the format of the source becomes custom, told with the whole list, then the limit.
fn limit_set(side: &HttpSide, data: &str) -> Response {
    let Some(source) = side.cable_test.set(data) else {
        return Response::empty(Status::ServiceUnavailable);
    };
    let delay = side.cable_test.format_delay();
    let telnet = Arc::clone(&side.telnet);
    let maximum = side.cable_test.maximum_word(&source);
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        telnet.make_format_custom(&source);
        if let Some(word) = maximum {
            telnet.tell_value(&format!("SYHDDMAX{source}"), word);
        }
    });
    let mut response = Response::ok(XML_CONTENT_TYPE, "");
    if side.cable_test.loses_answers() {
        response.after = NO_ANSWER;
    }
    response
}

fn tell_maximum(side: &HttpSide, source: &str) {
    if let Some(word) = side.cable_test.maximum_word(source) {
        let name = format!("SYHDDMAX{source}");
        side.telnet.tell_value(&name, word);
    }
}

/// `data=` holds `<SoundMode>n</SoundMode>` or `<Genre>n</Genre>`, percent-encoded by the app.
fn web_sound_mode_set(side: &HttpSide, query: &str) -> Response {
    if side.web_sound_mode_ignored.load(Ordering::SeqCst) {
        return Response::ok(XML_CONTENT_TYPE, "");
    }
    let set = query
        .split('&')
        .find_map(|parameter| parameter.strip_prefix(DATA_PARAMETER))
        .map(percent_decode)
        .and_then(|data| parse_web_sound_mode_set(&data));
    let applied = set.is_some_and(|set| side.telnet.apply_web_sound_mode(set));
    if !applied {
        return Response::empty(Status::NotFound);
    }
    side.web_sound_mode_sets.fetch_add(1, Ordering::SeqCst);
    Response::ok(XML_CONTENT_TYPE, "")
}

fn parse_web_sound_mode_set(data: &str) -> Option<WebSoundModeSet> {
    let element_value = |element: &str| {
        data.strip_prefix(&format!("<{element}>"))?
            .strip_suffix(&format!("</{element}>"))?
            .parse::<u16>()
            .ok()
    };
    if let Some(position) = element_value(SOUND_MODE_ELEMENT) {
        return Some(WebSoundModeSet::Entry(position));
    }
    let number = element_value(CATEGORY_ELEMENT)?;
    KnownSoundModeCategory::ALL
        .iter()
        .copied()
        .find(|category| u16::from(web_category_number(*category)) == number)
        .map(WebSoundModeSet::Category)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut position = 0;
    while position < bytes.len() {
        let escaped = (bytes[position] == b'%')
            .then(|| bytes.get(position + 1..position + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                decoded.push(byte);
                position += 3;
            }
            None => {
                decoded.push(bytes[position]);
                position += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn ajax_page(path: &str, query: &str) -> Option<AjaxPage> {
    let area = path.strip_prefix(AJAX_PREFIX)?.strip_suffix(AJAX_SUFFIX)?;
    let config_type = query
        .split('&')
        .find_map(|parameter| parameter.strip_prefix(AJAX_TYPE_PARAMETER))?;
    Some((area.to_owned(), config_type.to_owned()))
}

fn ajax_response(side: &HttpSide, path: &str, query: &str) -> Option<Response> {
    let page = ajax_page(path, query)?;
    let (area, config_type) = (page.0.as_str(), page.1.as_str());
    *lock(&side.ajax_reads).entry(page.clone()).or_default() += 1;
    if let Some(body) = lock(&side.replaced_ajax).get(&page) {
        return Some(Response::ok(XML_CONTENT_TYPE, body));
    }
    let is_sound_mode_page =
        area == WEB_SOUND_MODE_AREA && config_type == WEB_SOUND_MODE_LIST_TYPE.to_string();
    if is_sound_mode_page && let Some(page) = side.telnet.web_sound_mode_page() {
        return Some(Response::ok(XML_CONTENT_TYPE, &page));
    }
    let tests = side.hdmi_tests.as_ref();
    let test_page = tests.filter(|_| area == HDMI_TESTS_AREA);
    if let Some(tests) = test_page
        && config_type == CABLE_TYPE
    {
        let status = tests.status(CABLE_TYPE).unwrap_or(IDLE);
        let playing = side.telnet.main_source();
        let page = side.cable_test.cable_page(status, &playing);
        return Some(Response::ok(XML_CONTENT_TYPE, &page));
    }
    if test_page.is_some() && config_type == LIMITS_TYPE {
        let page = side.cable_test.limits_page();
        return Some(Response::ok(XML_CONTENT_TYPE, &page));
    }
    if let Some(page) = test_page.and_then(|tests| tests.page(config_type)) {
        return Some(Response::ok(XML_CONTENT_TYPE, &page));
    }
    let fixture = side
        .fixtures
        .ajax
        .iter()
        .find(|fixture| fixture.area == area && fixture.config_type == config_type)?;
    Some(Response::ok(XML_CONTENT_TYPE, fixture.body))
}

/// Answers every requested command from its fixture; one unknown command makes the whole
/// answer the measured `<error>2</error>`.
fn app_command_response(side: &HttpSide, body: &str) -> String {
    let names = command_names(body);
    if names.is_empty() || !is_multi_line(body) {
        return EMPTY_APP_COMMAND_RESPONSE.to_owned();
    }
    if names.len() > denon_protocol::MAXIMUM_APP_COMMANDS_PER_REQUEST {
        return APP_COMMAND_TOO_MANY.to_owned();
    }
    let replaced = lock(&side.replaced_app_commands).clone();
    let mut response = String::new();
    for name in names {
        *lock(&side.app_command_reads)
            .entry(name.to_owned())
            .or_default() += 1;
        let offered_eq = name == EQ_SETTING && !side.telnet.room_correction_active();
        let fixture = replaced.get(name).map(String::as_str).or_else(|| {
            if offered_eq {
                return Some(EQ_SETTING_OFFERED);
            }
            APP_COMMAND_FIXTURES
                .iter()
                .find(|(known, _)| *known == name)
                .map(|(_, fixture)| *fixture)
        });
        let Some(fixture) = fixture else {
            return APP_COMMAND_ERROR.to_owned();
        };
        let Some((declaration, content)) = fixture.split_once(RESPONSE_OPEN) else {
            return APP_COMMAND_ERROR.to_owned();
        };
        if response.is_empty() {
            response.push_str(declaration);
            response.push_str(RESPONSE_OPEN);
        }
        let inner = content
            .rsplit_once(RESPONSE_CLOSE)
            .map_or(content, |(inner, _)| inner);
        response.push_str(inner);
    }
    response.push_str(RESPONSE_CLOSE);
    response.push('\n');
    response
}

/// Every `<cmd` must start on its own line; the measured device ignores single-line bodies.
fn is_multi_line(body: &str) -> bool {
    body.match_indices(COMMAND_OPEN).all(|(position, _)| {
        body[..position]
            .trim_end_matches([' ', '\t'])
            .ends_with('\n')
    })
}

/// `<cmd id="1">Name</cmd>` for AppCommand, `<cmd id="3"><name>Name</name>…</cmd>` for 0300.
fn command_names(body: &str) -> Vec<&str> {
    body.split(COMMAND_OPEN)
        .skip(1)
        .filter_map(|element| {
            let (_, content) = element.split_once('>')?;
            let (content, _) = content.split_once(COMMAND_CLOSE)?;
            let name = match content.split_once(NAME_OPEN) {
                Some((_, rest)) => rest.split_once(NAME_CLOSE)?.0,
                None => content,
            };
            Some(name.trim())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use super::super::heos::HeosSide;
    use super::*;
    use crate::simulator::{SimulatedReceiver, SimulatorProfile};

    const TEST_DEADLINE: Duration = Duration::from_secs(2);
    /// Lets the accept loop pick up the connection before the test acts on it.
    const SETTLE: Duration = Duration::from_millis(50);
    /// Real time a client waits before reading; an idle runtime auto-advances long before.
    const SLOW_READER_PAUSE: Duration = Duration::from_millis(200);
    const SINGLE_LINE_BODY: &str =
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><tx><cmd id=\"1\">GetAllZoneVolume</cmd></tx>";

    fn http_side(profile: SimulatorProfile) -> HttpSide {
        let fixtures = profile.fixtures();
        let telnet = Arc::new(TelnetSide::new(
            fixtures.telnet,
            fixtures.sound_mode_menu,
            fixtures.sound_details,
            fixtures.device_details,
            fixtures.zone2_settings,
            fixtures.speaker_setup,
            fixtures.setup_values,
        ));
        let heos = HeosSide::new(fixtures.heos_player_address, "127.0.0.1");
        HttpSide::new(fixtures, telnet, Transport::new(Arc::new(heos)))
    }

    fn route_get(profile: SimulatorProfile, target: &str) -> Response {
        route(
            &http_side(profile),
            &Request {
                method: GET.into(),
                target: target.into(),
                body: String::new(),
            },
        )
    }

    fn route_post(profile: SimulatorProfile, target: &str, body: &str) -> Response {
        route(
            &http_side(profile),
            &Request {
                method: POST.into(),
                target: target.into(),
                body: body.into(),
            },
        )
    }

    async fn exchange(address: SocketAddr, request: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(address).await.expect("connect");
        stream.write_all(request.as_bytes()).await.expect("write");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.expect("read");
        let text = String::from_utf8(raw).expect("utf-8 response");
        let (head, body) = text.split_once("\r\n\r\n").expect("header end");
        let status = head
            .split(' ')
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("status code");
        (status, body.to_owned())
    }

    fn get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: simulator\r\n\r\n")
    }

    fn post(path: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: simulator\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn device_info_and_status_come_from_the_profile() {
        let fixtures = SimulatorProfile::X3600h.fixtures();
        let info = route_get(SimulatorProfile::X3600h, "/goform/Deviceinfo.xml");
        assert_eq!(info.status, Status::Ok);
        assert_eq!(info.body, fixtures.device_info);
        let status = route_get(
            SimulatorProfile::X3600h,
            "/goform/formMainZone_MainZoneXmlStatusLite.xml",
        );
        assert_eq!(status.body, fixtures.status_lite);
    }

    #[test]
    fn multi_line_app_command_answers_from_fixtures() {
        let body =
            denon_protocol::app_command_request(&["GetAllZonePowerStatus", "GetAllZoneVolume"]);
        let response = route_post(SimulatorProfile::X3800h, "/goform/AppCommand.xml", &body);
        assert_eq!(response.status, Status::Ok);
        let elements =
            denon_protocol::parse_app_command_response(&response.body).expect("valid rx");
        assert_eq!(elements.len(), 2);
    }

    #[test]
    fn single_line_app_command_gets_an_empty_rx() {
        let response = route_post(
            SimulatorProfile::X3800h,
            "/goform/AppCommand.xml",
            SINGLE_LINE_BODY,
        );
        assert_eq!(response.status, Status::Ok);
        assert_eq!(response.body, EMPTY_APP_COMMAND_RESPONSE);
    }

    #[test]
    fn unknown_app_command_reports_error_two() {
        let body = denon_protocol::app_command_request(&["GetNothing"]);
        let response = route_post(SimulatorProfile::X3800h, "/goform/AppCommand.xml", &body);
        let result = denon_protocol::parse_app_command_response(&response.body);
        assert_eq!(
            result,
            Err(denon_protocol::ProtocolError::DeviceReported { code: 2 })
        );
    }

    #[test]
    fn six_app_commands_in_one_body_report_error_one() {
        let names = ["GetAllZoneVolume"; denon_protocol::MAXIMUM_APP_COMMANDS_PER_REQUEST + 1];
        let body = denon_protocol::app_command_request(&names);
        let response = route_post(SimulatorProfile::X3800h, "/goform/AppCommand.xml", &body);
        let result = denon_protocol::parse_app_command_response(&response.body);
        assert_eq!(
            result,
            Err(denon_protocol::ProtocolError::DeviceReported { code: 1 })
        );
    }

    #[test]
    fn app_command_0300_answers_by_name() {
        let body = denon_protocol::app_command_0300_request("GetSourceRename", &["CD"]);
        let response = route_post(
            SimulatorProfile::X3800h,
            "/goform/AppCommand0300.xml",
            &body,
        );
        let elements =
            denon_protocol::parse_app_command_response(&response.body).expect("valid rx");
        assert_eq!(elements.len(), 1);
    }

    #[test]
    fn ajax_and_dirac_follow_the_profile() {
        let ajax = route_get(SimulatorProfile::X3800h, "/ajax/globals/get_config?type=12");
        assert_eq!(ajax.status, Status::Ok);
        let missing_type = route_get(SimulatorProfile::X3800h, "/ajax/globals/get_config?type=99");
        assert_eq!(missing_type.status, Status::NotFound);
        let slots = route_get(SimulatorProfile::X3800h, "/api/list-slots");
        assert_eq!(slots.status, Status::Ok);
        let audyssey_model = route_get(SimulatorProfile::X3600h, "/api/list-slots");
        assert_eq!(audyssey_model.status, Status::NotFound);
    }

    #[test]
    fn unknown_paths_and_methods_are_not_found() {
        assert_eq!(
            route_get(SimulatorProfile::X3800h, "/goform/nothing.xml").status,
            Status::NotFound
        );
        assert_eq!(
            route_post(SimulatorProfile::X3800h, "/goform/Deviceinfo.xml", "").status,
            Status::NotFound
        );
    }

    #[tokio::test]
    async fn serves_get_and_post_over_tcp() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let address = receiver.http_address();
        let (status, body) = exchange(address, &get("/goform/Deviceinfo.xml")).await;
        assert_eq!(status, 200);
        assert_eq!(body, SimulatorProfile::X3800h.fixtures().device_info);
        let request = denon_protocol::app_command_request(&["GetAllZonePowerStatus"]);
        let (status, body) = exchange(address, &post("/goform/AppCommand.xml", &request)).await;
        assert_eq!(status, 200);
        assert!(body.contains("<zone1>ON</zone1>"), "{body}");
        let (status, _) = exchange(address, &get("/missing")).await;
        assert_eq!(status, 404);
        assert!(receiver.http_base().starts_with("http://127.0.0.1:"));
    }

    #[tokio::test]
    async fn unavailable_http_answers_service_unavailable() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_http_available(false);
        let (status, _) = exchange(receiver.http_address(), &get("/goform/Deviceinfo.xml")).await;
        assert_eq!(status, 503);
        receiver.set_http_available(true);
        let (status, _) = exchange(receiver.http_address(), &get("/goform/Deviceinfo.xml")).await;
        assert_eq!(status, 200);
    }

    #[tokio::test]
    async fn oversized_body_is_rejected() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let request = format!(
            "POST {APP_COMMAND_PATH} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAXIMUM_BODY_LENGTH + 1
        );
        let (status, _) =
            tokio::time::timeout(TEST_DEADLINE, exchange(receiver.http_address(), &request))
                .await
                .expect("answer before deadline");
        assert_eq!(status, 400);
    }

    #[tokio::test]
    async fn stalled_request_times_out() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let deadline = HTTP_READ_DEADLINE + TEST_DEADLINE;
        let partial = "GET /goform/Deviceinfo.xml HTTP/1.1\r\n";
        let (status, _) =
            tokio::time::timeout(deadline, exchange(receiver.http_address(), partial))
                .await
                .expect("answer before deadline");
        assert_eq!(status, 400);
    }

    #[tokio::test]
    async fn open_connections_close_when_the_simulator_is_dropped() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut stream = TcpStream::connect(receiver.http_address())
            .await
            .expect("connect");
        stream.write_all(b"GET /").await.expect("write");
        tokio::time::sleep(SETTLE).await;
        drop(receiver);
        let mut rest = Vec::new();
        let closed = tokio::time::timeout(HTTP_READ_DEADLINE / 2, stream.read_to_end(&mut rest))
            .await
            .expect("connection closed before the read deadline");
        assert!(closed.is_err() || rest.is_empty(), "{rest:?}");
    }

    /// Incident: on the paused clock the runtime auto-advanced while a written response was
    /// still in transit, so the actor's read of `Deviceinfo.xml` hit its deadline after
    /// milliseconds of real time. The client runs on its own thread, so the runtime sees none
    /// of its I/O and would idle while it reads.
    #[tokio::test(start_paused = true)]
    async fn response_in_transit_holds_the_paused_clock() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let address = receiver.http_address();
        let request = get("/ajax/globals/get_config?type=4");
        let (done, finished) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let mut stream = std::net::TcpStream::connect(address).expect("connect");
            std::io::Write::write_all(&mut stream, request.as_bytes()).expect("write");
            std::thread::sleep(SLOW_READER_PAUSE);
            let mut raw = Vec::new();
            std::io::Read::read_to_end(&mut stream, &mut raw).expect("read");
            // Before closing, because the close releases the hold. The test may have failed
            // and gone already.
            let _ = done.send(raw);
            drop(stream);
        });
        // Yielding instead of sleeping, so no virtual time passes before the response.
        while receiver.ajax_reads("globals", "4") == 0 {
            tokio::task::yield_now().await;
        }
        let raw = tokio::time::timeout(TEST_DEADLINE, finished)
            .await
            .expect("response read before the deadline")
            .expect("reader thread");
        assert!(raw.starts_with(b"HTTP/1.1 200"), "{raw:?}");
    }

    #[tokio::test]
    async fn malformed_request_is_rejected() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (status, _) = exchange(receiver.http_address(), "NONSENSE\r\n\r\n").await;
        assert_eq!(status, 400);
    }
}

//! Everything besides Telnet: reads of device info on 8080, Web Control `/ajax`, AppCommand,
//! Dirac Live and HEOS now playing, the HEOS library and queue, and the writes beside Telnet: the
//! Web Control sound mode selection and the factory reset of the inputs (both `set_config`), and
//! the HEOS commands for playback, the queue and the library. The HDMI tests are in `hdmi_test`.

mod heos_browse;
mod heos_library;
mod heos_playback;
mod heos_seek;
mod queue_patience;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use denon_protocol::{
    Availability, BLUETOOTH_STATUS_ACTION, BLUETOOTH_STATUS_PATH, Capabilities, DeviceServices,
    DiracSlot, HIDE_SOURCES_TYPE, HdmiOutput, INPUT_ASSIGN_TYPE, INPUTS_AREA, InputDefaults,
    InputSetupPage, KnownSoundModeCategory, KnownSource, MAXIMUM_APP_COMMANDS_PER_REQUEST,
    NowPlaying, OverviewArea, OverviewPage, ReceiverNames, ResolutionEntry,
    SOUND_DETAIL_AVAILABILITY, SOURCE_RENAME_TYPE, SoundDetailKind, Source, SpeakerMap,
    VolumeDisplay, WEB_SOUND_MODE_AREA, WEB_SOUND_MODE_LIST_TYPE, XmlElement, app_command_request,
    bluetooth_status_request, device_services_request, input_defaults_request,
    parse_app_command_response, parse_audyssey_setup, parse_device_info, parse_device_services,
    parse_dirac_slots, parse_hdmi_resolutions, parse_headphones_searched, parse_input_setup,
    parse_overview_page, parse_receiver_names, parse_sound_detail_availability, parse_speaker_map,
    parse_status_lite, parse_web_sound_mode_list, parse_xml_tree, receiver_names_request,
    sound_detail_availability_requests, web_sound_mode_category_query, web_sound_mode_entry_query,
};
use tokio::sync::{Mutex, MutexGuard, OnceCell, mpsc, watch};

use crate::actor::DevicePorts;
use crate::configuration::DeviceConfiguration;
use crate::error::Error;
use crate::heos_link::HeosLink;
use crate::http::{
    DeviceHttp, HTTP_DEADLINE, INFORMATION_PAGE_DEADLINE, SPEAKER_OVERVIEW_DEADLINE,
    detect_web_control,
};
use crate::queue::QueueLoad;

use heos_playback::SessionRequest;
pub(crate) use heos_playback::{HeosSession, HeosUpdate, is_session_end};
use queue_patience::QueuePatience;

pub(crate) const DEVICE_INFO_PATH: &str = "/goform/Deviceinfo.xml";
pub(crate) const STATUS_LITE_PATH: &str = "/goform/formMainZone_MainZoneXmlStatusLite.xml";
pub(crate) const APP_COMMAND_PATH: &str = "/goform/AppCommand.xml";
const APP_COMMAND_0300_PATH: &str = "/goform/AppCommand0300.xml";
/// Prefix of the AppCommand names that only read.
const APP_COMMAND_QUERY_PREFIX: &str = "Get";
pub(crate) const DIRAC_SLOTS_PATH: &str = "/api/list-slots";
/// A Web Control setup page is `{AJAX_PREFIX}{area}{AJAX_SUFFIX}?{AJAX_TYPE_PARAMETER}{kind}`.
pub(crate) const AJAX_PREFIX: &str = "/ajax/";
pub(crate) const AJAX_SUFFIX: &str = "/get_config";
/// The app's setter for the same areas: `{AJAX_PREFIX}{area}{AJAX_SET_SUFFIX}?type=…&data=…`.
pub(crate) const AJAX_SET_SUFFIX: &str = "/set_config";
pub(crate) const AJAX_TYPE_PARAMETER: &str = "type=";
/// The Web Control areas measured on the X3800H; the area becomes a path segment, so only
/// these names are ever put into a URL.
const SETUP_AREAS: &[&str] = &[
    "globals", "info", "audio", "inputs", "speakers", "video", "network", "general", "option",
    "control", "advanced", "account",
];
/// The info page with the input-signal and active-speaker grids.
const SPEAKER_MAP_AREA: &str = "info";
const SPEAKER_MAP_KIND: u16 = 2;
const HTTPS_PREFIX: &str = "https://";
/// The audio page with the Audyssey settings and whether Audyssey is calibrated.
const AUDYSSEY_AREA: &str = "audio";
const AUDYSSEY_KIND: u16 = 9;
/// The information page with the signal, the TVs and the zones.
const INFORMATION_AREA: &str = "general";
const INFORMATION_KIND: u16 = 12;

/// Why a write over HTTP is refused while Telnet is down.
pub(crate) const NOT_ONLINE: &str = "receiver is not online";

/// What a Web Control sound mode selection did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WebSelection {
    /// The entry set went out; the Telnet menu confirms it.
    Sent,
    /// The entry was active, possibly after the category switch selected it as the default.
    AlreadyActive,
}

/// Shared by the actor and every handle of one receiver.
pub(crate) struct Auxiliary {
    host: String,
    ports: DevicePorts,
    http: Result<DeviceHttp, Error>,
    configured_web_control: Option<String>,
    web_control: OnceCell<String>,
    /// Serialises the auxiliary reads and writes of this receiver.
    pub(crate) turn: Mutex<()>,
    /// Held while an HDMI test runs; each of its requests still takes a turn of its own.
    pub(crate) hdmi_test: Mutex<()>,
    queue_load: watch::Receiver<QueueLoad>,
    capabilities: watch::Receiver<Option<Capabilities>>,
    /// The actor's HEOS session has delivered media and keeps the snapshot current.
    following_media: AtomicBool,
    /// The request channel of the actor's HEOS session while one runs.
    session_requests: std::sync::Mutex<Option<mpsc::Sender<SessionRequest>>>,
    queue_patience: std::sync::Mutex<QueuePatience>,
}

impl Auxiliary {
    pub(crate) fn new(
        device: &DeviceConfiguration,
        ports: DevicePorts,
        queue_load: watch::Receiver<QueueLoad>,
        capabilities: watch::Receiver<Option<Capabilities>>,
    ) -> Self {
        Self {
            host: device.host.clone(),
            ports,
            http: DeviceHttp::new(&device.host, ports),
            configured_web_control: device.web_control_url.clone(),
            web_control: OnceCell::new(),
            turn: Mutex::new(()),
            hdmi_test: Mutex::new(()),
            queue_load,
            capabilities,
            following_media: AtomicBool::new(false),
            session_requests: std::sync::Mutex::new(None),
            queue_patience: std::sync::Mutex::default(),
        }
    }

    pub(crate) fn set_following_media(&self, following: bool) {
        self.following_media.store(following, Ordering::SeqCst);
    }

    pub(crate) fn following_media(&self) -> bool {
        self.following_media.load(Ordering::SeqCst)
    }

    fn set_session_requests(&self, requests: Option<mpsc::Sender<SessionRequest>>) {
        *lock_commands(&self.session_requests) = requests;
    }

    /// Clears the channel only when it is still `requests`'s own.
    fn forget_session_requests(&self, requests: &mpsc::Sender<SessionRequest>) {
        let mut registered = lock_commands(&self.session_requests);
        let is_own = registered
            .as_ref()
            .is_some_and(|current| current.same_channel(requests));
        if is_own {
            *registered = None;
        }
    }

    fn queue_patience(&self) -> std::sync::MutexGuard<'_, QueuePatience> {
        lock_commands(&self.queue_patience)
    }

    fn session_requests(&self) -> Option<mpsc::Sender<SessionRequest>> {
        lock_commands(&self.session_requests).clone()
    }

    /// Exempt from the turn: synchronisation waits for it, and it is plain HTTP on 8080,
    /// not `/ajax`.
    pub(crate) async fn read_capabilities(&self) -> Result<Capabilities, Error> {
        fetch_capabilities(self.http()?).await
    }

    /// Exempt from the turn for the same reason as `read_capabilities`.
    pub(crate) async fn read_volume_display(&self) -> Result<VolumeDisplay, Error> {
        let body = self
            .get_plain(self.ports.device_info, STATUS_LITE_PATH)
            .await?;
        parse_status_lite(&body)?
            .volume_display
            .ok_or_else(|| Error::Malformed("status lacks a known volume display".to_owned()))
    }

    /// Whether the receiver still looks for the Bluetooth headphones. Exempt from the turn: the
    /// streaming module answers, not the receiver's web server.
    pub(crate) async fn read_headphones_searched(&self) -> Result<bool, Error> {
        let http = self.http()?;
        let url = http.url(self.ports.upnp, BLUETOOTH_STATUS_PATH);
        let answer = http
            .post_soap(&url, BLUETOOTH_STATUS_ACTION, bluetooth_status_request())
            .await?;
        Ok(parse_headphones_searched(&answer)?)
    }

    pub(crate) async fn read_setup(&self, area: &str, kind: u16) -> Result<XmlElement, Error> {
        let body = self.read_setup_page(area, kind).await?;
        Ok(parse_xml_tree(&body)?)
    }

    pub(crate) async fn read_speaker_map(&self) -> Result<SpeakerMap, Error> {
        let body = self
            .read_setup_page(SPEAKER_MAP_AREA, SPEAKER_MAP_KIND)
            .await?;
        Ok(parse_speaker_map(&body)?)
    }

    pub(crate) async fn read_hdmi_resolutions(
        &self,
    ) -> Result<BTreeMap<HdmiOutput, Vec<ResolutionEntry>>, Error> {
        let body = self
            .read_setup_page_within(
                INFORMATION_AREA,
                INFORMATION_KIND,
                INFORMATION_PAGE_DEADLINE,
            )
            .await?;
        Ok(parse_hdmi_resolutions(&body)?)
    }

    pub(crate) async fn read_audyssey_calibrated(&self) -> Result<bool, Error> {
        let body = self.read_setup_page(AUDYSSEY_AREA, AUDYSSEY_KIND).await?;
        Ok(parse_audyssey_setup(&body)?)
    }

    /// One page of the receiver's overview.
    pub(crate) async fn read_overview(&self, area: OverviewArea) -> Result<OverviewPage, Error> {
        self.web_control_base().await?;
        if self.offers_setup_overview() == Some(false) {
            return Err(Error::Unsupported(
                "this Web Control has no pages of all setup values".to_owned(),
            ));
        }
        let deadline = match area {
            OverviewArea::Speakers => SPEAKER_OVERVIEW_DEADLINE,
            _ => HTTP_DEADLINE,
        };
        let (name, kind) = area.page();
        let body = self.read_setup_page_within(name, kind, deadline).await?;
        Ok(parse_overview_page(&body)?)
    }

    async fn read_setup_page(&self, area: &str, kind: u16) -> Result<String, Error> {
        self.read_setup_page_within(area, kind, HTTP_DEADLINE).await
    }

    async fn read_setup_page_within(
        &self,
        area: &str,
        kind: u16,
        deadline: Duration,
    ) -> Result<String, Error> {
        if !SETUP_AREAS.contains(&area) {
            return Err(Error::Unsupported(format!("unknown setup area {area:?}")));
        }
        let _turn = self.take_turn().await?;
        let base = self.web_control_base().await?;
        let url = format!("{base}{AJAX_PREFIX}{area}{AJAX_SUFFIX}?{AJAX_TYPE_PARAMETER}{kind}");
        self.http()?.get_within(&url, deadline).await
    }

    /// Only the Web Control of the 2022 generation (plain HTTP, measured on the X3800H) has the
    /// pages that print all setup values. The older one (HTTPS, X3600H) lacks them, and pages it
    /// does not know hung its web server (2026-12-17). `None` until Web Control was found.
    pub(crate) fn offers_setup_overview(&self) -> Option<bool> {
        let base = self.web_control.get()?;
        Some(is_overview_generation(base))
    }

    /// Detected once per receiver: HTTP on 11080 or HTTPS on 10443, or the configured URL.
    pub(crate) async fn web_control_base(&self) -> Result<&String, Error> {
        let http = self.http()?;
        self.web_control
            .get_or_try_init(|| detect_web_control(http, self.configured_web_control.as_deref()))
            .await
    }

    /// The Inputs pages (assignment, rename, hide), each read in a turn of its own: another Web
    /// Control request may land between them.
    pub(crate) async fn read_input_pages(&self) -> Result<InputSetupPage, Error> {
        let assign = self.read_setup(INPUTS_AREA, INPUT_ASSIGN_TYPE).await?;
        let rename = self.read_setup(INPUTS_AREA, SOURCE_RENAME_TYPE).await?;
        let hide = self.read_setup(INPUTS_AREA, HIDE_SOURCES_TYPE).await?;
        Ok(parse_input_setup(&assign, &rename, &hide)?)
    }

    /// The receiver's own factory reset of the assignment or of the names. `is_online` is asked
    /// once the turn is held, right before the request: the turn can wait behind Telnet reads,
    /// and a dropped connection frees it.
    pub(crate) async fn set_input_defaults(
        &self,
        defaults: InputDefaults,
        is_online: impl Fn() -> bool,
    ) -> Result<(), Error> {
        let _turn = self.take_turn().await?;
        let base = self.web_control_base().await?;
        if !is_online() {
            return Err(Error::Connection(NOT_ONLINE.to_owned()));
        }
        let query = input_defaults_request(defaults);
        self.http()?
            .get(&format!(
                "{base}{AJAX_PREFIX}{INPUTS_AREA}{AJAX_SET_SUFFIX}?{query}"
            ))
            .await?;
        Ok(())
    }

    /// Sets the entry `name` of `category` over Web Control: the list of the category the
    /// receiver shows, a category set first when it is another one, then the entry by name. One
    /// turn for the whole exchange, so no other Web Control read lands between. `is_online` is
    /// asked once the turn is held, as for `set_input_defaults`.
    pub(crate) async fn select_web_sound_mode(
        &self,
        category: KnownSoundModeCategory,
        name: &str,
        is_online: impl Fn() -> bool,
    ) -> Result<WebSelection, Error> {
        let _turn = self.take_turn_after_all().await?;
        let base = self.web_control_base().await?;
        // Each set is a write: a connection that dropped after the first one sends no second.
        let online = || {
            is_online()
                .then_some(())
                .ok_or_else(|| Error::Connection(NOT_ONLINE.to_owned()))
        };
        let http = self.http()?;
        let list_url = format!(
            "{base}{AJAX_PREFIX}{WEB_SOUND_MODE_AREA}{AJAX_SUFFIX}?{AJAX_TYPE_PARAMETER}{WEB_SOUND_MODE_LIST_TYPE}"
        );
        let set_url = |query: String| {
            format!("{base}{AJAX_PREFIX}{WEB_SOUND_MODE_AREA}{AJAX_SET_SUFFIX}?{query}")
        };
        let mut list = parse_web_sound_mode_list(&http.get(&list_url).await?)?;
        if list.category != category {
            online()?;
            http.get(&set_url(web_sound_mode_category_query(category)))
                .await?;
            list = parse_web_sound_mode_list(&http.get(&list_url).await?)?;
        }
        // The probes read the page back only after ~4 s; a page still showing the old category
        // has its shared names at the same positions, so an entry set would land there.
        if list.category != category {
            return Err(Error::Unsupported(
                "the Web Control page does not show the category yet".to_owned(),
            ));
        }
        let entry = list
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .ok_or_else(|| {
                Error::Unsupported(format!(
                    "{name:?} is not in the Web Control sound mode list"
                ))
            })?;
        if entry.active {
            return Ok(WebSelection::AlreadyActive);
        }
        online()?;
        http.get(&set_url(web_sound_mode_entry_query(entry.index)))
            .await?;
        Ok(WebSelection::Sent)
    }

    pub(crate) async fn read_dirac_slots(&self) -> Result<Vec<DiracSlot>, Error> {
        let has_dirac = self
            .capabilities
            .borrow()
            .as_ref()
            .map(|capabilities| capabilities.has_dirac);
        match has_dirac {
            None => return Err(Error::Unsupported("capabilities not yet known".to_owned())),
            Some(false) => {
                return Err(Error::Unsupported("no Dirac Live on this model".to_owned()));
            }
            Some(true) => {}
        }
        let _turn = self.take_turn().await?;
        let body = self.get_plain(self.ports.dirac, DIRAC_SLOTS_PATH).await?;
        parse_dirac_slots(&body)?.ok_or(Error::DiracSlotsMissing)
    }

    pub(crate) async fn read_app_command(
        &self,
        commands: &[&str],
    ) -> Result<Vec<XmlElement>, Error> {
        if let Some(invalid) = commands.iter().find(|command| !is_query_name(command)) {
            return Err(Error::Unsupported(format!(
                "not an AppCommand query: {invalid:?}; only `{APP_COMMAND_QUERY_PREFIX}…` names are read"
            )));
        }
        let _turn = self.take_turn().await?;
        let http = self.http()?;
        let url = http.url(self.ports.device_info, APP_COMMAND_PATH);
        let mut elements = Vec::new();
        for chunk in commands.chunks(MAXIMUM_APP_COMMANDS_PER_REQUEST) {
            let body = http.post_xml(&url, app_command_request(chunk)).await?;
            elements.extend(parse_app_command_response(&body)?);
        }
        Ok(elements)
    }

    /// Whether each sound detail applies in the current mode. Only `Get…` commands, like
    /// `read_app_command`.
    pub(crate) async fn read_sound_detail_availability(
        &self,
    ) -> Result<BTreeMap<SoundDetailKind, Availability>, Error> {
        if let Some((invalid, _, _)) = SOUND_DETAIL_AVAILABILITY
            .iter()
            .find(|(command, _, _)| !is_query_name(command))
        {
            return Err(Error::Unsupported(format!(
                "not an AppCommand0300 query: {invalid:?}"
            )));
        }
        let _turn = self.take_turn().await?;
        let http = self.http()?;
        let url = http.url(self.ports.device_info, APP_COMMAND_0300_PATH);
        let mut commands = Vec::new();
        for request in sound_detail_availability_requests() {
            let body = http.post_xml(&url, request).await?;
            commands.extend(parse_app_command_response(&body)?);
        }
        Ok(parse_sound_detail_availability(&commands))
    }

    /// AirPlay, Spotify Connect and the locks; the request holds only `Get…` commands.
    pub(crate) async fn read_device_services(&self) -> Result<DeviceServices, Error> {
        let _turn = self.take_turn().await?;
        let http = self.http()?;
        let url = http.url(self.ports.device_info, APP_COMMAND_0300_PATH);
        let body = http.post_xml(&url, device_services_request()).await?;
        Ok(parse_device_services(&parse_app_command_response(&body)?))
    }

    pub(crate) async fn read_receiver_names(&self) -> Result<ReceiverNames, Error> {
        let _turn = self.take_turn().await?;
        let http = self.http()?;
        let url = http.url(self.ports.device_info, APP_COMMAND_PATH);
        let body = http.post_xml(&url, receiver_names_request()).await?;
        Ok(parse_receiver_names(&parse_app_command_response(&body)?))
    }

    pub(crate) async fn read_now_playing(&self) -> Result<Option<NowPlaying>, Error> {
        let _turn = self.take_heos_turn().await?;
        let mut link = HeosLink::connect(&self.host, self.ports.heos).await?;
        link.find_own_player(&self.host).await?;
        link.now_playing().await
    }

    /// `/ajax` reads make the receiver emit extra Telnet lines and delay its answers (measured:
    /// delayed, not lost), so no auxiliary read starts while Telnet commands are ready to go. A
    /// source request held behind a quick select recall may wait for seconds and holds nothing
    /// up here.
    pub(crate) async fn take_turn(&self) -> Result<MutexGuard<'_, ()>, Error> {
        self.take_turn_when(|load| matches!(load, QueueLoad::Empty | QueueLoad::OnlyHeld))
            .await
    }

    /// For HEOS, which answers on a connection of its own. It lets commands go first, but does not
    /// wait for the queries after connecting, which take some twenty seconds.
    pub(crate) async fn take_heos_turn(&self) -> Result<MutexGuard<'_, ()>, Error> {
        self.take_turn_when(|load| load != QueueLoad::Sending).await
    }

    /// For a write that belongs to the source the Telnet commands before it choose.
    pub(crate) async fn take_turn_after_all(&self) -> Result<MutexGuard<'_, ()>, Error> {
        self.take_turn_when(|load| load == QueueLoad::Empty).await
    }

    async fn take_turn_when(
        &self,
        is_free: impl Fn(QueueLoad) -> bool,
    ) -> Result<MutexGuard<'_, ()>, Error> {
        let mut queue_load = self.queue_load.clone();
        loop {
            let turn = self.turn.lock().await;
            if is_free(*queue_load.borrow_and_update()) {
                return Ok(turn);
            }
            // Released while waiting, so a turn that may start earlier is not kept back.
            drop(turn);
            queue_load.changed().await.map_err(|_| Error::Shutdown)?;
        }
    }

    pub(crate) fn http(&self) -> Result<&DeviceHttp, Error> {
        self.http.as_ref().map_err(Clone::clone)
    }

    async fn get_plain(&self, port: u16, path: &str) -> Result<String, Error> {
        let http = self.http()?;
        http.get(&http.url(port, path)).await
    }
}

/// Reads and parses `Deviceinfo.xml` through `http`; shared with discovery, which confirms
/// candidates before any actor exists.
pub(crate) async fn fetch_capabilities(http: &DeviceHttp) -> Result<Capabilities, Error> {
    let url = http.url(http.ports().device_info, DEVICE_INFO_PATH);
    let body = http.get(&url).await?;
    Ok(parse_device_info(&body)?)
}

/// Whether the main zone plays what HEOS controls: HEOS starts its streaming module, not the
/// receiver's source.
///
/// Only `NET`: the Telnet sheet folds every network source into it and the X3800H reports
/// `SINET` for "HEOS Music". Whether Bluetooth or USB playback also shows up as HEOS media is
/// unverified, so those sources do not open a HEOS connection.
pub fn is_heos_source(source: Option<&Source>) -> bool {
    matches!(source, Some(Source::Known(KnownSource::Network)))
}

/// The name becomes element text of the request body; letters and digits only, as every
/// documented AppCommand name is. Only `Get…` names are let through, so this path stays
/// read-only: the other AppCommand names are undocumented setters.
fn is_query_name(command: &str) -> bool {
    command.starts_with(APP_COMMAND_QUERY_PREFIX)
        && command
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
}

fn lock_commands<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The Web Control at `base` is the 2022 generation, see `offers_setup_overview`.
fn is_overview_generation(base: &str) -> bool {
    !base.starts_with(HTTPS_PREFIX)
}

/// Whether the Web Control of `device` is the generation with the pages of all setup values.
/// The older one (HTTPS, such as the AVR-X3600H) has none of them and can stop its web
/// interface for many minutes on a page type it does not know. Found over HTTP alone: no
/// Telnet or HEOS connection is opened, so a question about the answer holds none open.
pub async fn setup_overview_offered(device: &DeviceConfiguration) -> Result<bool, Error> {
    setup_overview_offered_at(device, DevicePorts::default()).await
}

#[cfg(feature = "test-support")]
pub async fn setup_overview_offered_with_ports(
    device: &DeviceConfiguration,
    ports: DevicePorts,
) -> Result<bool, Error> {
    setup_overview_offered_at(device, ports).await
}

async fn setup_overview_offered_at(
    device: &DeviceConfiguration,
    ports: DevicePorts,
) -> Result<bool, Error> {
    let http = DeviceHttp::new(&device.host, ports)?;
    let base = detect_web_control(&http, device.web_control_url.as_deref()).await?;
    Ok(is_overview_generation(&base))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use denon_protocol::{HeosPlayback, KnownSoundModeCategory, QueueCommand};

    use super::*;
    use crate::simulator::{SimulatedReceiver, SimulatorProfile};

    /// Real time; long enough for a ready future to have completed.
    const SETTLE: Duration = Duration::from_millis(100);

    struct Harness {
        auxiliary: Arc<Auxiliary>,
        queue_load: watch::Sender<QueueLoad>,
        _capabilities: watch::Sender<Option<Capabilities>>,
    }

    fn harness(receiver: &SimulatedReceiver) -> Harness {
        let device = DeviceConfiguration {
            name: "Simulated".to_owned(),
            host: receiver.telnet_address().ip().to_string(),
            mac: None,
            web_control_url: None,
        };
        let (queue_load, load_receiver) = watch::channel(QueueLoad::Empty);
        let (capabilities, capabilities_receiver) = watch::channel(None);
        let auxiliary = Auxiliary::new(
            &device,
            receiver.device_ports(),
            load_receiver,
            capabilities_receiver,
        );
        Harness {
            auxiliary: Arc::new(auxiliary),
            queue_load,
            _capabilities: capabilities,
        }
    }

    /// The scheme of a URL is case-insensitive, so a configured `HTTPS://` names the older Web
    /// Control too, whose web server hung on the overview pages.
    #[tokio::test]
    async fn an_uppercase_https_url_offers_no_overview() {
        let device = DeviceConfiguration {
            name: "Configured".to_owned(),
            host: "receiver.invalid".to_owned(),
            mac: None,
            web_control_url: Some("HTTPS://Receiver.invalid:10443/".to_owned()),
        };
        let (_queue_load, load_receiver) = watch::channel(QueueLoad::Empty);
        let (_capabilities, capabilities_receiver) = watch::channel(None);
        let auxiliary = Auxiliary::new(
            &device,
            DevicePorts::default(),
            load_receiver,
            capabilities_receiver,
        );
        auxiliary.web_control_base().await.expect("configured URL");
        assert_eq!(auxiliary.offers_setup_overview(), Some(false));
    }

    #[tokio::test]
    async fn reads_capabilities_and_volume_display() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3600h).await;
        let harness = harness(&receiver);
        let capabilities = harness
            .auxiliary
            .read_capabilities()
            .await
            .expect("device info");
        assert_eq!(capabilities.model, "AVR-X3600H");
        let display = harness
            .auxiliary
            .read_volume_display()
            .await
            .expect("status lite");
        assert_eq!(display, VolumeDisplay::Relative);
    }

    #[tokio::test]
    async fn web_sound_mode_sets_an_entry_of_the_active_category() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let selection = harness(&receiver)
            .auxiliary
            .select_web_sound_mode(KnownSoundModeCategory::Movie, "Multi In + DSurr", || true)
            .await;
        assert_eq!(selection, Ok(WebSelection::Sent));
        assert_eq!(receiver.web_sound_mode_sets(), 1);
    }

    #[tokio::test]
    async fn web_sound_mode_switches_the_category_first() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let selection = harness(&receiver)
            .auxiliary
            .select_web_sound_mode(KnownSoundModeCategory::Music, "Multi In + Neural:X", || {
                true
            })
            .await;
        assert_eq!(selection, Ok(WebSelection::Sent));
        assert_eq!(receiver.web_sound_mode_sets(), 2);
    }

    /// The category switch lands on the category's default; when that is the target, the entry
    /// set is not sent.
    #[tokio::test]
    async fn switching_to_the_target_category_default_sets_nothing_more() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let selection = harness(&receiver)
            .auxiliary
            .select_web_sound_mode(KnownSoundModeCategory::Music, "Stereo", || true)
            .await;
        assert_eq!(selection, Ok(WebSelection::AlreadyActive));
        assert_eq!(receiver.web_sound_mode_sets(), 1);
    }

    /// The page read right after the category set may still show the
    /// old category, whose entries sit at the same positions; an entry set then lands in the
    /// wrong category.
    #[tokio::test]
    async fn category_switch_not_yet_on_the_page_sets_no_entry() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let movie_page = harness(&receiver)
            .auxiliary
            .read_setup_page(WEB_SOUND_MODE_AREA, WEB_SOUND_MODE_LIST_TYPE)
            .await
            .expect("page");
        receiver.replace_ajax_page(WEB_SOUND_MODE_AREA, "9", movie_page);
        let selection = harness(&receiver)
            .auxiliary
            .select_web_sound_mode(KnownSoundModeCategory::Music, "Multi In + Neural:X", || {
                true
            })
            .await;
        assert!(selection.is_err(), "{selection:?}");
        assert_eq!(receiver.web_sound_mode_sets(), 1, "only the category set");
    }

    /// The connection dropped after the category set: the entry set still went out, while
    /// the selection reported an error.
    #[tokio::test]
    async fn a_drop_after_the_category_set_sends_no_entry() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let checks = AtomicUsize::new(0);
        let online_for_the_first_check = || checks.fetch_add(1, Ordering::SeqCst) == 0;
        let selection = harness(&receiver)
            .auxiliary
            .select_web_sound_mode(
                KnownSoundModeCategory::Music,
                "Multi In + Neural:X",
                online_for_the_first_check,
            )
            .await;
        assert!(
            matches!(selection, Err(Error::Connection(_))),
            "{selection:?}"
        );
        assert_eq!(receiver.web_sound_mode_sets(), 1, "only the category set");
    }

    #[tokio::test]
    async fn web_sound_mode_name_missing_is_unsupported() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let selection = harness(&receiver)
            .auxiliary
            .select_web_sound_mode(KnownSoundModeCategory::Movie, "Rock Arena", || true)
            .await;
        assert!(
            matches!(selection, Err(Error::Unsupported(_))),
            "{selection:?}"
        );
        assert_eq!(receiver.web_sound_mode_sets(), 0);
    }

    #[tokio::test]
    async fn web_sound_mode_without_http_fails() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_http_available(false);
        let selection = harness(&receiver)
            .auxiliary
            .select_web_sound_mode(KnownSoundModeCategory::Movie, "Multi In + DSurr", || true)
            .await;
        assert!(selection.is_err(), "{selection:?}");
    }

    #[tokio::test]
    async fn unavailable_port_is_device_reported() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_http_available(false);
        let result = harness(&receiver).auxiliary.read_capabilities().await;
        assert!(
            matches!(result, Err(Error::DeviceReported(_))),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn auxiliary_read_waits_for_an_empty_telnet_queue() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let harness = harness(&receiver);
        harness.queue_load.send_replace(QueueLoad::Sending);
        let auxiliary = Arc::clone(&harness.auxiliary);
        let read =
            tokio::spawn(async move { auxiliary.read_app_command(&["GetAllZoneVolume"]).await });
        tokio::time::sleep(SETTLE).await;
        assert!(
            !read.is_finished(),
            "read started while commands were queued"
        );
        harness.queue_load.send_replace(QueueLoad::Empty);
        let elements = read
            .await
            .expect("task")
            .expect("read after the queue emptied");
        assert_eq!(elements.len(), 1);
    }

    #[tokio::test]
    async fn a_web_read_waits_for_the_queries_after_connecting_too() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let harness = harness(&receiver);
        harness.queue_load.send_replace(QueueLoad::OnlyQueries);
        let auxiliary = Arc::clone(&harness.auxiliary);
        let read = tokio::spawn(async move { auxiliary.read_overview(OverviewArea::Audio).await });
        tokio::time::sleep(SETTLE).await;
        assert!(
            !read.is_finished(),
            "read started while queries were queued"
        );
        harness.queue_load.send_replace(QueueLoad::Empty);
        assert!(read.await.expect("task").is_ok());
    }

    #[tokio::test]
    async fn an_overview_read_waits_for_an_empty_telnet_queue() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let harness = harness(&receiver);
        harness.queue_load.send_replace(QueueLoad::Sending);
        let auxiliary = Arc::clone(&harness.auxiliary);
        let read = tokio::spawn(async move { auxiliary.read_overview(OverviewArea::Audio).await });
        tokio::time::sleep(SETTLE).await;
        assert!(
            !read.is_finished(),
            "read started while commands were queued"
        );
        harness.queue_load.send_replace(QueueLoad::Empty);
        let page = read.await.expect("task");
        assert!(page.is_ok(), "{page:?}");
    }

    #[tokio::test]
    async fn device_info_read_ignores_the_telnet_queue() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let harness = harness(&receiver);
        harness.queue_load.send_replace(QueueLoad::Sending);
        let capabilities = harness.auxiliary.read_capabilities().await;
        assert!(capabilities.is_ok(), "{capabilities:?}");
    }

    #[tokio::test]
    async fn unknown_setup_area_is_never_requested() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let result = harness(&receiver)
            .auxiliary
            .read_setup("../goform/Deviceinfo.xml?", 1)
            .await;
        assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    }

    #[tokio::test]
    async fn app_command_names_are_letters_and_digits() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let result = harness(&receiver)
            .auxiliary
            .read_app_command(&["GetAllZoneVolume</cmd><cmd>"])
            .await;
        assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    }

    #[tokio::test]
    async fn app_command_refuses_names_that_are_not_get_queries() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let harness = harness(&receiver);
        let refused = harness
            .auxiliary
            .read_app_command(&["GetAllZoneVolume", "SetAudyssey"])
            .await;
        assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");
        let query = harness
            .auxiliary
            .read_app_command(&["GetAllZoneVolume"])
            .await;
        assert!(query.is_ok(), "{query:?}");
    }

    #[tokio::test]
    async fn dirac_read_waits_for_capabilities() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let result = harness(&receiver).auxiliary.read_dirac_slots().await;
        assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    }

    async fn next_playback(session: &mut HeosSession) -> HeosPlayback {
        loop {
            let update = session.updates.recv().await.expect("session runs");
            if let HeosUpdate::Playback(playback) = update {
                return playback;
            }
        }
    }

    /// The queue changed while the edit waited for its turn; the event had arrived, but the
    /// edit was checked against the queue followed before it.
    #[tokio::test]
    async fn an_edit_that_waited_for_its_turn_is_checked_against_the_queue_changed_meanwhile() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_queue(&["A", "B"]);
        let harness = harness(&receiver);
        let mut session = HeosSession::start(Arc::clone(&harness.auxiliary));
        let seen = next_playback(&mut session).await.queue_revision;
        let updates = tokio::spawn(async move { while session.updates.recv().await.is_some() {} });
        harness.queue_load.send_replace(QueueLoad::Sending);
        let auxiliary = Arc::clone(&harness.auxiliary);
        let edit = tokio::spawn(async move {
            auxiliary
                .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(seen))
                .await
        });
        tokio::time::sleep(SETTLE).await;
        receiver.set_heos_queue(&["X", "Y"]);
        tokio::time::sleep(SETTLE).await;
        harness.queue_load.send_replace(QueueLoad::Empty);
        let result = edit.await.expect("task");
        updates.abort();
        assert!(matches!(result, Err(Error::QueueChanged(_))), "{result:?}");
        assert_eq!(receiver.heos_queue(), ["X", "Y"]);
    }
}

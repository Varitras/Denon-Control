//! One HTTP client per receiver for port 8080, Web Control and Dirac Live.

use std::error::Error as _;
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, SignatureScheme};

use crate::actor::DevicePorts;
use crate::configuration::same_host;
use crate::error::Error;

pub(crate) const DEVICE_INFO_PORT: u16 = 8080;
/// Web Control of the 2022 generation (X3800H).
pub(crate) const WEB_CONTROL_HTTP_PORT: u16 = 11080;
/// Web Control of older models (X3600H), always with a self-signed certificate.
pub(crate) const WEB_CONTROL_HTTPS_PORT: u16 = 10443;
pub(crate) const DIRAC_PORT: u16 = 8090;
pub(crate) const UPNP_PORT: u16 = 60006;
/// Port 8080 can hang for about a minute (measured after the tuner page). The first round of
/// queries waits for the device info read there, so this stays well inside `CONNECT_DEADLINE`; the
/// round then has a deadline of its own.
pub(crate) const HTTP_DEADLINE: Duration = Duration::from_secs(3);
/// The overview of the speakers lists distances, levels and crossovers once per speaker preset
/// and Dirac slot, "off" included; each such set takes the X3800H about 2.2 s (measured
/// 2026-12-16: 11.9 s for five sets, 5.1 s for two; the other overview pages 0.3 to 0.7 s). Two
/// presets with "off" and three slots, the most it can have, take about 19 s. Every other read
/// of the receiver waits behind it.
pub(crate) const SPEAKER_OVERVIEW_DEADLINE: Duration = Duration::from_secs(30);
/// The information page took the X3600H 5.0 s (2026-12-17).
pub(crate) const INFORMATION_PAGE_DEADLINE: Duration = Duration::from_secs(15);
const HTTP_SCHEME: &str = "http";
const HTTPS_SCHEME: &str = "https";
/// Answers on both generations and is cheap: the zone power flags.
const WEB_CONTROL_PROBE_PATH: &str = "/ajax/globals/get_config?type=4";
const XML_CONTENT_TYPE: &str = "text/xml";
/// The probes of both UPnP services (2026-11-15, 2027-01-02) named the character set.
const SOAP_CONTENT_TYPE: &str = "text/xml; charset=\"utf-8\"";
const SOAP_ACTION_HEADER: &str = "SOAPACTION";

pub(crate) struct DeviceHttp {
    client: reqwest::Client,
    host: String,
    ports: DevicePorts,
}

impl DeviceHttp {
    pub(crate) fn new(host: &str, ports: DevicePorts) -> Result<Self, Error> {
        let provider = Arc::new(crate::tls::ring_provider());
        let verifier = ConfiguredHostVerifier {
            host: host.to_owned(),
            provider: Arc::clone(&provider),
        };
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| Error::Connection(format!("TLS setup: {error}")))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            // The receiver sits in the local network; a proxy from the environment cannot reach it.
            .no_proxy()
            .timeout(HTTP_DEADLINE)
            .build()
            .map_err(|error| Error::Connection(format!("HTTP client: {error}")))?;
        Ok(Self {
            client,
            host: host.to_owned(),
            ports,
        })
    }

    pub(crate) fn ports(&self) -> DevicePorts {
        self.ports
    }

    /// `http://{host}:{port}{path}` for the receiver's plain HTTP services.
    pub(crate) fn url(&self, port: u16, path: &str) -> String {
        format!("{}{path}", self.base_url(HTTP_SCHEME, port))
    }

    fn base_url(&self, scheme: &str, port: u16) -> String {
        format!("{scheme}://{}:{port}", url_host(&self.host))
    }

    pub(crate) async fn get(&self, url: &str) -> Result<String, Error> {
        self.get_within(url, HTTP_DEADLINE).await
    }

    /// `get` for a page the receiver is known to take longer for.
    pub(crate) async fn get_within(&self, url: &str, deadline: Duration) -> Result<String, Error> {
        let response = self.client.get(url).timeout(deadline).send().await;
        answer_text(url, response).await
    }

    /// One action of a UPnP service.
    pub(crate) async fn post_soap(
        &self,
        url: &str,
        action: &str,
        body: String,
    ) -> Result<String, Error> {
        let response = self
            .client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, SOAP_CONTENT_TYPE)
            .header(SOAP_ACTION_HEADER, action)
            .body(body)
            .send()
            .await;
        answer_text(url, response).await
    }

    pub(crate) async fn post_xml(&self, url: &str, body: String) -> Result<String, Error> {
        let response = self
            .client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, XML_CONTENT_TYPE)
            .body(body)
            .send()
            .await;
        answer_text(url, response).await
    }
}

/// The configured URL wins; otherwise the 2022 generation's HTTP port, then the older models'
/// HTTPS port. Returns the base URL without a trailing slash, its scheme and host in lower case
/// as the parsed URL writes them, so the scheme tells the generation however it was typed.
pub(crate) async fn detect_web_control(
    http: &DeviceHttp,
    configured: Option<&str>,
) -> Result<String, Error> {
    if let Some(url) = configured {
        let parsed = reqwest::Url::parse(url)
            .map_err(|error| Error::Configuration(format!("web_control_url: {error}")))?;
        return Ok(parsed.as_str().trim_end_matches('/').to_owned());
    }
    let ports = http.ports();
    let candidates = [
        http.base_url(HTTP_SCHEME, ports.web_control_http),
        http.base_url(HTTPS_SCHEME, ports.web_control_https),
    ];
    let mut failures = Vec::new();
    for base in candidates {
        match http.get(&format!("{base}{WEB_CONTROL_PROBE_PATH}")).await {
            Ok(_) => return Ok(base),
            Err(error) => failures.push(error.to_string()),
        }
    }
    Err(Error::Connection(format!(
        "no Web Control found: {}",
        failures.join("; ")
    )))
}

/// A missing page means the model does not offer it (the X3600H has no info page type 2), so
/// it is `Unsupported` rather than a device failure that a retry could cure.
async fn answer_text(
    url: &str,
    response: Result<reqwest::Response, reqwest::Error>,
) -> Result<String, Error> {
    let response = response.map_err(|error| request_failed(url, error))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::Unsupported(format!(
            "HTTP {status} for {}",
            without_host(url)
        )));
    }
    if !status.is_success() {
        return Err(Error::DeviceReported(format!(
            "HTTP {status} for {}",
            without_host(url)
        )));
    }
    response
        .text()
        .await
        .map_err(|error| request_failed(url, error))
}

/// Error texts end up in logs that users attach to issues; the tracing span already names the
/// device, so the receiver's address is left out.
fn without_host(url: &str) -> String {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return "an unparsable URL".to_owned();
    };
    let port = parsed
        .port_or_known_default()
        .map(|port| format!(" port {port}"))
        .unwrap_or_default();
    let query = parsed
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    format!("{}{port} {}{query}", parsed.scheme(), parsed.path())
}

/// reqwest's own message hides the cause ("error sending request"); the TLS or socket error
/// that tells a refused certificate from a closed port sits in the source chain.
fn request_failed(url: &str, error: reqwest::Error) -> Error {
    let error = error.without_url();
    let mut reason = format!("{}: {error}", without_host(url));
    let mut source = error.source();
    while let Some(cause) = source {
        reason.push_str(": ");
        reason.push_str(&cause.to_string());
        source = cause.source();
    }
    Error::Connection(reason)
}

/// An IPv6 literal needs brackets inside a URL.
fn url_host(host: &str) -> String {
    if host.contains(':') {
        return format!("[{host}]");
    }
    host.to_owned()
}

/// Receivers ship self-signed certificates for Web Control, so there is no chain to check.
/// Any certificate is accepted only for the host this device was configured with; the
/// handshake signature is still verified. Someone impersonating the receiver inside the LAN
/// is outside the threat model. Every other name fails like an untrusted issuer: the client
/// only ever talks to the receiver and carries no trust store.
#[derive(Debug)]
struct ConfiguredHostVerifier {
    host: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for ConfiguredHostVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if names_configured_host(server_name, &self.host) {
            return Ok(ServerCertVerified::assertion());
        }
        Err(rustls::Error::InvalidCertificate(
            CertificateError::UnknownIssuer,
        ))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn names_configured_host(server_name: &ServerName<'_>, host: &str) -> bool {
    same_host(&server_name.to_str(), host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_name(name: &str) -> ServerName<'static> {
        ServerName::try_from(name.to_owned()).expect("valid server name")
    }

    #[test]
    fn only_the_configured_host_is_trusted() {
        assert!(names_configured_host(
            &server_name("127.0.0.1"),
            "127.0.0.1"
        ));
        assert!(names_configured_host(&server_name("::1"), "0:0::1"));
        assert!(names_configured_host(
            &server_name("Receiver.Local"),
            "receiver.local"
        ));
        assert!(!names_configured_host(
            &server_name("localhost"),
            "127.0.0.1"
        ));
        assert!(!names_configured_host(
            &server_name("127.0.0.2"),
            "127.0.0.1"
        ));
        assert!(!names_configured_host(
            &server_name("other.local"),
            "receiver.local"
        ));
    }

    #[test]
    fn ipv6_hosts_get_brackets() {
        assert_eq!(url_host("::1"), "[::1]");
        assert_eq!(url_host("receiver.local"), "receiver.local");
    }

    #[tokio::test]
    async fn configured_web_control_url_wins_without_a_probe() {
        let http = DeviceHttp::new("receiver.invalid", DevicePorts::default()).expect("client");
        let detected = detect_web_control(&http, Some("https://receiver.invalid:10443/"))
            .await
            .expect("configured URL");
        assert_eq!(detected, "https://receiver.invalid:10443");
    }

    const LOOPBACK: &str = "127.0.0.1";
    const MISSING_PATH: &str = "/missing";

    fn assert_names_port_and_path(error: &Error, port: u16) {
        let text = error.to_string();
        assert!(!text.contains(LOOPBACK), "{text}");
        assert!(text.contains(&port.to_string()), "{text}");
        assert!(text.contains(MISSING_PATH), "{text}");
    }

    #[tokio::test]
    async fn error_texts_name_port_and_path_but_not_the_host() {
        let closed_port = {
            let listener = tokio::net::TcpListener::bind((LOOPBACK, 0)).await.unwrap();
            listener.local_addr().unwrap().port()
        };
        let http = DeviceHttp::new(LOOPBACK, DevicePorts::default()).expect("client");
        let refused = http.get(&http.url(closed_port, MISSING_PATH)).await;
        assert!(matches!(refused, Err(Error::Connection(_))), "{refused:?}");
        assert_names_port_and_path(&refused.unwrap_err(), closed_port);

        let receiver =
            crate::simulator::SimulatedReceiver::start(crate::simulator::SimulatorProfile::X3800h)
                .await;
        let port = receiver.http_address().port();
        let missing = http.get(&http.url(port, MISSING_PATH)).await;
        assert!(matches!(missing, Err(Error::Unsupported(_))), "{missing:?}");
        assert_names_port_and_path(&missing.unwrap_err(), port);
    }
}

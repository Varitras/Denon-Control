//! Reads over the receiver's HTTP port 8080 that complement the Telnet state.

use std::sync::Arc;
use std::time::Duration;

use denon_protocol::{Capabilities, VolumeDisplay, parse_device_info, parse_status_lite};

use crate::error::Error;

pub(crate) const DEVICE_INFO_PORT: u16 = 8080;
/// Port 8080 can hang for about a minute (measured after the tuner page); this deadline keeps
/// room for the Telnet queries of synchronisation inside `CONNECT_DEADLINE`.
pub(crate) const DEVICE_INFO_DEADLINE: Duration = Duration::from_secs(3);
const DEVICE_INFO_PATH: &str = "/goform/Deviceinfo.xml";
const STATUS_LITE_PATH: &str = "/goform/formMainZone_MainZoneXmlStatusLite.xml";

pub(crate) async fn read_capabilities(host: &str, port: u16) -> Result<Capabilities, Error> {
    let body = get(host, port, DEVICE_INFO_PATH).await?;
    Ok(parse_device_info(&body)?)
}

pub(crate) async fn read_volume_display(host: &str, port: u16) -> Result<VolumeDisplay, Error> {
    let body = get(host, port, STATUS_LITE_PATH).await?;
    parse_status_lite(&body)?
        .volume_display
        .ok_or_else(|| Error::Malformed("status lacks a known volume display".to_owned()))
}

async fn get(host: &str, port: u16, path: &str) -> Result<String, Error> {
    let url = format!("http://{}:{port}{path}", url_host(host));
    let response = client()?
        .get(&url)
        .send()
        .await
        .map_err(|error| Error::Connection(format!("GET {path}: {error}")))?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::DeviceReported(format!("HTTP {status} for {path}")));
    }
    response
        .text()
        .await
        .map_err(|error| Error::Connection(format!("GET {path}: {error}")))
}

/// Port 8080 is plain HTTP, so no certificate is ever trusted: the TLS setup only satisfies
/// reqwest, which needs a crypto provider before it builds any client.
fn client() -> Result<reqwest::Client, Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| Error::Connection(format!("TLS setup: {error}")))?
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        // The receiver sits in the local network; a proxy from the environment cannot reach it.
        .no_proxy()
        .timeout(DEVICE_INFO_DEADLINE)
        .build()
        .map_err(|error| Error::Connection(format!("HTTP client: {error}")))
}

/// An IPv6 literal needs brackets inside a URL.
fn url_host(host: &str) -> String {
    if host.contains(':') {
        return format!("[{host}]");
    }
    host.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulator::{SimulatedReceiver, SimulatorProfile};

    #[tokio::test]
    async fn reads_capabilities_and_volume_display() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3600h).await;
        let address = receiver.http_address();
        let host = address.ip().to_string();
        let capabilities = read_capabilities(&host, address.port())
            .await
            .expect("device info");
        assert_eq!(capabilities.model, "AVR-X3600H");
        let display = read_volume_display(&host, address.port())
            .await
            .expect("status lite");
        assert_eq!(display, VolumeDisplay::Relative);
    }

    #[tokio::test]
    async fn unavailable_port_is_device_reported() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_http_available(false);
        let address = receiver.http_address();
        let result = read_capabilities(&address.ip().to_string(), address.port()).await;
        assert!(
            matches!(result, Err(Error::DeviceReported(_))),
            "{result:?}"
        );
    }

    #[test]
    fn ipv6_hosts_get_brackets() {
        assert_eq!(url_host("::1"), "[::1]");
        assert_eq!(url_host("receiver.local"), "receiver.local");
    }
}

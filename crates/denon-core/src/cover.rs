//! Cover pictures the receiver names by URL: fetched from any host over http or https.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use reqwest::redirect::Policy;
use rustls_platform_verifier::BuilderVerifierExt;

use crate::error::Error;

const HTTP_SCHEME: &str = "http";
const HTTPS_SCHEME: &str = "https";
const MAX_COVER_REDIRECTS: usize = 5;

#[derive(Clone, Copy)]
struct CoverLimits {
    deadline: Duration,
    max_bytes: usize,
}

const COVER_LIMITS: CoverLimits = CoverLimits {
    deadline: Duration::from_secs(5),
    max_bytes: 2 * 1024 * 1024,
};

/// Downloads the cover at `url` (http or https, any host) within 5 seconds and 2 MB.
/// A refused scheme is `Error::Unsupported`; every other failure is `Error::Connection`.
pub async fn fetch_cover(url: &str) -> Result<Vec<u8>, Error> {
    fetch_within(url, COVER_LIMITS).await
}

async fn fetch_within(url: &str, limits: CoverLimits) -> Result<Vec<u8>, Error> {
    let parsed = Url::parse(url)
        .map_err(|error| Error::Unsupported(format!("cover URL {url:?}: {error}")))?;
    if !is_web_scheme(parsed.scheme()) {
        return Err(Error::Unsupported(format!(
            "cover URL scheme {:?}",
            parsed.scheme()
        )));
    }
    let client = cover_client(limits.deadline)?;
    let mut response = client.get(parsed).send().await.map_err(connection_error)?;
    if !response.status().is_success() {
        return Err(Error::Connection(format!(
            "cover answered {}",
            response.status()
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > limits.max_bytes as u64)
    {
        return Err(too_large(limits));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(connection_error)? {
        if body.len() + chunk.len() > limits.max_bytes {
            return Err(too_large(limits));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn is_web_scheme(scheme: &str) -> bool {
    scheme == HTTP_SCHEME || scheme == HTTPS_SCHEME
}

fn too_large(limits: CoverLimits) -> Error {
    Error::Connection(format!("cover larger than {} bytes", limits.max_bytes))
}

fn connection_error(error: reqwest::Error) -> Error {
    Error::Connection(format!("cover download: {error}"))
}

/// Unlike the receiver clients, this one verifies certificates against the system trust store:
/// covers come from the internet.
fn cover_client(deadline: Duration) -> Result<reqwest::Client, Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_platform_verifier())
        .map_err(|error| Error::Connection(format!("TLS setup: {error}")))?
        .with_no_client_auth();
    let redirects = Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_COVER_REDIRECTS {
            return attempt.error("too many redirects");
        }
        if is_web_scheme(attempt.url().scheme()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .redirect(redirects)
        .timeout(deadline)
        .build()
        .map_err(|error| Error::Connection(format!("HTTP client: {error}")))
}
#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::{CoverLimits, fetch_cover, fetch_within};
    use crate::error::Error;

    const LIMITS: CoverLimits = CoverLimits {
        deadline: Duration::from_secs(5),
        max_bytes: 10,
    };

    /// Answers one request with the raw bytes `response`, then optionally waits before closing.
    async fn serve_once(response: Vec<u8>, linger: Duration) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut request = Vec::new();
            let mut buffer = [0_u8; 1024];
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                let read = stream.read(&mut buffer).await.expect("read");
                if read == 0 {
                    return;
                }
                request.extend_from_slice(&buffer[..read]);
            }
            let _ = stream.write_all(&response).await;
            let _ = stream.flush().await;
            tokio::time::sleep(linger).await;
        });
        format!("http://{address}/cover.jpg")
    }

    fn ok_response(body: &[u8]) -> Vec<u8> {
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(body);
        response
    }

    #[tokio::test]
    async fn a_cover_is_fetched() {
        let url = serve_once(ok_response(b"cover-data"), Duration::ZERO).await;
        let bytes = fetch_within(&url, LIMITS).await.expect("fetch");
        assert_eq!(bytes, b"cover-data");
    }

    #[tokio::test]
    async fn a_cover_over_the_limit_is_refused() {
        let url = serve_once(ok_response(b"eleven-byte"), Duration::ZERO).await;
        let result = fetch_within(&url, LIMITS).await;
        assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
    }

    #[tokio::test]
    async fn a_cover_without_length_over_the_limit_is_refused() {
        let response =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\nb\r\neleven-byte\r\n0\r\n\r\n"
                .to_vec();
        let url = serve_once(response, Duration::ZERO).await;
        let result = fetch_within(&url, LIMITS).await;
        assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
    }

    #[tokio::test]
    async fn a_slow_cover_times_out() {
        let response = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n".to_vec();
        let url = serve_once(response, Duration::from_secs(2)).await;
        let limits = CoverLimits {
            deadline: Duration::from_millis(200),
            max_bytes: 10,
        };
        let started = Instant::now();
        let result = fetch_within(&url, limits).await;
        assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn a_failed_status_is_an_error() {
        let response =
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
        let url = serve_once(response, Duration::ZERO).await;
        let result = fetch_within(&url, LIMITS).await;
        assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
    }

    #[tokio::test]
    async fn other_schemes_are_refused() {
        for url in ["ftp://host/x", "file:///c:/x", "", "/media/x.jpg"] {
            let result = fetch_cover(url).await;
            assert!(
                matches!(result, Err(Error::Unsupported(_))),
                "{url}: {result:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_redirect_to_another_scheme_is_not_followed() {
        let response =
            b"HTTP/1.1 302 Found\r\nLocation: ftp://host/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_vec();
        let url = serve_once(response, Duration::ZERO).await;
        let result = fetch_within(&url, LIMITS).await;
        assert!(result.is_err(), "{result:?}");
    }
}

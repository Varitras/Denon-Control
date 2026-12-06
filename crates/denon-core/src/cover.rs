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

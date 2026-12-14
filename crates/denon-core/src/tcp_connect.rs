//! Connecting to a host name that resolves to several addresses.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::task::JoinSet;

/// RFC 8305 recommends 250 ms before starting the next address. Trying the addresses one after
/// another cost about 2 s per unanswered address on Windows, which retries a refused connect.
const NEXT_ATTEMPT_DELAY: Duration = Duration::from_millis(250);

/// The first connection that succeeds, with attempts started one by one: the next one after
/// `NEXT_ATTEMPT_DELAY` or as soon as every running attempt failed. The others are dropped.
pub(crate) async fn connect_first(host: &str, port: u16) -> io::Result<TcpStream> {
    let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
    let mut waiting = addresses.into_iter();
    let mut attempts = JoinSet::new();
    let mut last_error = None;
    loop {
        if attempts.is_empty() {
            let Some(address) = waiting.next() else {
                return Err(last_error.unwrap_or_else(no_address));
            };
            attempts.spawn(TcpStream::connect(address));
        }
        let more_waiting = !waiting.as_slice().is_empty();
        tokio::select! {
            Some(joined) = attempts.join_next() => match joined {
                Ok(Ok(stream)) => return Ok(stream),
                Ok(Err(error)) => last_error = Some(error),
                Err(error) => last_error = Some(io::Error::other(error)),
            },
            () = tokio::time::sleep(NEXT_ATTEMPT_DELAY), if more_waiting => {
                if let Some(address) = waiting.next() {
                    attempts.spawn(TcpStream::connect(address));
                }
            }
        }
    }
}

/// The host stays out: error texts end up in logs that users attach to issues.
fn no_address() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "the host name resolved to no address",
    )
}

#[cfg(test)]
mod tests {
    use super::no_address;

    /// Error texts end up in logs that users attach to issues.
    #[test]
    fn a_host_without_addresses_is_not_named() {
        assert_eq!(
            no_address().to_string(),
            "the host name resolved to no address"
        );
    }
}

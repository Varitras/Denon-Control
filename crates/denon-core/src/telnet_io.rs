//! Line framing for the receiver's Telnet control port.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

use crate::error::Error;

/// Measured on the receiver: commands sent closer together than this lose their answers.
pub(crate) const TELNET_COMMAND_INTERVAL: Duration = Duration::from_millis(100);

const LINE_TERMINATOR: u8 = b'\r';
/// The receiver ends lines with `\r` only; `\n` is accepted so other peers cannot desync framing.
const TOLERATED_TERMINATOR: u8 = b'\n';
pub(crate) const READ_CHUNK_LENGTH: usize = 1024;

pub(crate) struct TelnetLink;

pub(crate) struct TelnetReader {
    stream: OwnedReadHalf,
    buffer: Vec<u8>,
}

pub(crate) struct TelnetWriter {
    stream: OwnedWriteHalf,
}

impl TelnetLink {
    pub(crate) async fn connect(
        host: &str,
        port: u16,
        deadline: Duration,
    ) -> Result<(TelnetReader, TelnetWriter), Error> {
        let stream = tokio::time::timeout(deadline, TcpStream::connect((host, port)))
            .await
            .map_err(|_| {
                Error::Connection(format!(
                    "telnet connect to {host}:{port} timed out after {deadline:?}"
                ))
            })?
            .map_err(|error| {
                Error::Connection(format!("telnet connect to {host}:{port}: {error}"))
            })?;
        // Commands are a few bytes each and paced; Nagle would hold them back.
        stream.set_nodelay(true).map_err(connection_error)?;
        let (read_half, write_half) = stream.into_split();
        Ok((
            TelnetReader {
                stream: read_half,
                buffer: Vec::new(),
            },
            TelnetWriter { stream: write_half },
        ))
    }
}

impl TelnetReader {
    /// The next non-empty line without its terminator. Cancel-safe: bytes already read stay
    /// buffered, so the call can sit in a `select!`.
    pub(crate) async fn next_line(&mut self) -> Result<Vec<u8>, Error> {
        loop {
            if let Some(line) = take_line(&mut self.buffer) {
                return Ok(line);
            }
            let mut chunk = [0_u8; READ_CHUNK_LENGTH];
            let count = self
                .stream
                .read(&mut chunk)
                .await
                .map_err(connection_error)?;
            if count == 0 {
                return Err(Error::Connection(
                    "telnet connection closed by the receiver".into(),
                ));
            }
            self.buffer.extend_from_slice(&chunk[..count]);
        }
    }
}

impl TelnetWriter {
    pub(crate) async fn send(&mut self, line: &str) -> Result<(), Error> {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(LINE_TERMINATOR);
        self.stream
            .write_all(&bytes)
            .await
            .map_err(connection_error)
    }
}

/// Removes the first complete non-empty line from `buffer`; a partial line stays buffered.
pub(crate) fn take_line(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    loop {
        let end = buffer
            .iter()
            .position(|byte| matches!(*byte, LINE_TERMINATOR | TOLERATED_TERMINATOR))?;
        let mut line: Vec<u8> = buffer.drain(..=end).collect();
        line.pop();
        if !line.is_empty() {
            return Some(line);
        }
    }
}

fn connection_error(error: std::io::Error) -> Error {
    Error::Connection(format!("telnet: {error}"))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    use super::*;
    use crate::simulator::{SimulatedReceiver, SimulatorProfile};

    const TEST_DEADLINE: Duration = Duration::from_secs(2);

    async fn connect(address: std::net::SocketAddr) -> (TelnetReader, TelnetWriter) {
        TelnetLink::connect(&address.ip().to_string(), address.port(), TEST_DEADLINE)
            .await
            .expect("connect to local listener")
    }

    async fn line(reader: &mut TelnetReader) -> String {
        let bytes = tokio::time::timeout(TEST_DEADLINE, reader.next_line())
            .await
            .expect("line before deadline")
            .expect("line");
        String::from_utf8(bytes).expect("ascii line")
    }

    #[tokio::test]
    async fn split_and_merged_reads_are_reassembled() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, _writer) = connect(receiver.telnet_address()).await;
        receiver.wait_for_telnet_clients(1).await;
        receiver.set_split_reads(true);
        receiver.inject_line("MV55");
        receiver.inject_line("MUOFF");
        assert_eq!(line(&mut reader).await, "MV55");
        assert_eq!(line(&mut reader).await, "MUOFF");
    }

    #[tokio::test]
    async fn exact_fragments_and_newlines_are_reassembled() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            for fragment in ["MV5", "5\rMU", "OFF\r", "PWON\r\n", "SITV\n"] {
                stream.write_all(fragment.as_bytes()).await.expect("write");
                stream.flush().await.expect("flush");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            stream
        });
        let (mut reader, _writer) = connect(address).await;
        for expected in ["MV55", "MUOFF", "PWON", "SITV"] {
            assert_eq!(line(&mut reader).await, expected);
        }
        drop(server.await.expect("server task"));
    }

    #[tokio::test]
    async fn closed_connection_is_a_connection_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            stream.write_all(b"MV5").await.expect("write");
        });
        let (mut reader, _writer) = connect(address).await;
        server.await.expect("server task");
        let result = tokio::time::timeout(TEST_DEADLINE, reader.next_line())
            .await
            .expect("result before deadline");
        assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
    }

    #[tokio::test]
    async fn send_appends_carriage_return() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let (_reader, mut writer) = connect(address).await;
        let (stream, _) = listener.accept().await.expect("accept");
        writer.send("PW?").await.expect("send");
        drop(writer);
        let mut received = Vec::new();
        let mut stream = stream;
        tokio::io::AsyncReadExt::read_to_end(&mut stream, &mut received)
            .await
            .expect("read");
        assert_eq!(received, b"PW?\r");
    }

    #[tokio::test]
    async fn unreachable_host_is_a_connection_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        drop(listener);
        let result = TelnetLink::connect("127.0.0.1", address.port(), TEST_DEADLINE).await;
        assert!(matches!(result, Err(Error::Connection(_))));
    }
}

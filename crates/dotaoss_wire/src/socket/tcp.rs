//! The TCP carrier: frames are the byte stream itself.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use dotaoss_proto::{
    FrameReader, PreambleAccumulator, PreambleStep, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_preamble,
};

use super::frames::{FrameSink, FrameSource, FrameStream, io_context, undecodable};

const READ_BUFFER_LEN: usize = 64 * 1024;
const MAX_RESOLVED_ADDRESSES: usize = 16;

/// The reading side of a TCP connection, which also holds its stream and so
/// can stand for the whole connection.
pub(crate) struct TcpFrames<S = TcpStream> {
    stream: S,
    reader: FrameReader,
    buffer: Box<[u8]>,
    wait: Duration,
    preamble: PreambleAccumulator,
}

impl TcpFrames<TcpStream> {
    pub fn open(
        address: &str,
        build_id: [u8; 32],
        connect_timeout: Duration,
        io_timeout: Duration,
    ) -> std::io::Result<Self> {
        let mut stream = open_tcp(address, connect_timeout, io_timeout)?;
        stream
            .write_all(&encode_preamble(WIRE_PREAMBLE_MAGIC, build_id))
            .map_err(|error| io_context("failed to send build preamble", error))?;
        Ok(Self::new(stream, build_id))
    }
}

impl<S> TcpFrames<S> {
    fn new(stream: S, expected_build_id: [u8; 32]) -> Self {
        Self {
            stream,
            reader: FrameReader::new(),
            buffer: vec![0; READ_BUFFER_LEN].into_boxed_slice(),
            wait: Duration::ZERO,
            preamble: PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, expected_build_id),
        }
    }
}

impl<S: Read + Send> FrameSource for TcpFrames<S> {
    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        loop {
            if self.preamble.is_complete()
                && let Some(message) = self.reader.next_message().map_err(undecodable)?
            {
                return Ok(Some(message));
            }
            let limit = if self.preamble.is_complete() {
                READ_BUFFER_LEN.min(self.reader.remaining_room())
            } else {
                READ_BUFFER_LEN
            };
            let Some(buf) = self.buffer.get_mut(..limit) else {
                return Ok(None);
            };
            let started = Instant::now();
            let read = self.stream.read(buf);
            self.wait = self.wait.saturating_add(started.elapsed());
            let read = match read {
                Ok(0) => {
                    if self.preamble.has_partial() {
                        return Err(std::io::Error::new(
                            ErrorKind::UnexpectedEof,
                            "server closed before sending full build preamble",
                        ));
                    }
                    return Ok(None);
                }
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(io_context("failed to read server message", error)),
            };
            let Some(mut incoming) = self.buffer.get(..read) else {
                return Ok(None);
            };
            if !self.preamble.is_complete() {
                match self
                    .preamble
                    .feed(&mut incoming)
                    .map_err(crate::client::preamble_error_to_io)?
                {
                    PreambleStep::NeedMore => continue,
                    PreambleStep::Complete => {}
                }
            }
            if !incoming.is_empty() {
                self.reader.push(incoming).map_err(undecodable)?;
            }
        }
    }

    fn take_wait(&mut self) -> Duration {
        std::mem::take(&mut self.wait)
    }
}

/// Deterministic test/fuzz adapter exercising [`TcpFrames`] and [`crate::Unpacker`] over any
/// in-memory `Read + Write` stream without real OS sockets.
#[cfg(any(test, feature = "test-support"))]
pub struct TcpTestClient<S> {
    frames: TcpFrames<S>,
    unpacker: crate::Unpacker,
}

#[cfg(any(test, feature = "test-support"))]
impl<S> TcpTestClient<S> {
    #[must_use]
    pub fn new(stream: S, expected_build_id: [u8; 32]) -> Self {
        Self {
            frames: TcpFrames::new(stream, expected_build_id),
            unpacker: crate::Unpacker::new(),
        }
    }

    #[must_use]
    pub fn into_inner(self) -> S {
        self.frames.stream
    }
}

#[cfg(any(test, feature = "test-support"))]
impl<S: Read + Send> TcpTestClient<S> {
    /// Reads and unpacks the next [`ServerMsg`] through the production TCP framing and
    /// decompression pipeline.
    pub fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        crate::client::unpack(&mut self.unpacker, || self.frames.read_message())
    }
}

#[cfg(any(test, feature = "test-support"))]
impl<S: Write> TcpTestClient<S> {
    /// Writes the client's 40-byte wire build preamble to the underlying stream.
    pub fn send_preamble(&mut self, build_id: [u8; 32]) -> std::io::Result<()> {
        self.frames
            .stream
            .write_all(&encode_preamble(WIRE_PREAMBLE_MAGIC, build_id))
            .map_err(|error| io_context("failed to send build preamble", error))
    }

    /// Encodes and writes one [`dotaoss_proto::ClientMsg`] frame to the underlying stream.
    pub fn send_message(&mut self, message: &dotaoss_proto::ClientMsg) -> std::io::Result<()> {
        let frame = crate::client::encode(message)?;
        self.frames
            .stream
            .write_all(&frame)
            .map_err(|error| io_context("failed to send client message", error))
    }
}

impl FrameSink for TcpStream {
    fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
        match frames {
            [one] => self.write_all(one),
            many => self.write_all(&many.concat()),
        }
    }

    fn abort(&mut self) {
        if let Err(err) = self.shutdown(Shutdown::Both)
            && !matches!(
                err.kind(),
                std::io::ErrorKind::NotConnected
                    | std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::ConnectionReset
            )
        {
            tracing::warn!(error = %err, "TCP abort shutdown failed");
        }
    }
}

impl FrameSink for TcpFrames {
    fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
        self.stream.send_frames(frames)
    }

    fn abort(&mut self) {
        self.stream.abort();
    }
}

impl FrameStream for TcpFrames {
    fn split(self: Box<Self>) -> std::io::Result<(Box<dyn FrameSource>, Box<dyn FrameSink>)> {
        let reader = Self {
            stream: self.stream.try_clone()?,
            reader: self.reader,
            buffer: self.buffer,
            wait: self.wait,
            preamble: self.preamble,
        };
        Ok((Box::new(reader), Box::new(self.stream)))
    }
}

/// Connects within `connect_timeout` and sets the stream up for framed
/// traffic: no Nagle delay, reads and writes bounded by `io_timeout`.
pub fn open_tcp(
    address: &str,
    connect_timeout: Duration,
    io_timeout: Duration,
) -> std::io::Result<TcpStream> {
    let stream = connect(address, connect_timeout)?;
    stream
        .set_nodelay(true)
        .map_err(|error| io_context("failed to enable TCP_NODELAY", error))?;
    stream
        .set_read_timeout(Some(io_timeout))
        .map_err(|error| io_context("failed to set read timeout", error))?;
    stream
        .set_write_timeout(Some(io_timeout))
        .map_err(|error| io_context("failed to set write timeout", error))?;
    Ok(stream)
}

fn connect(address: &str, timeout: Duration) -> std::io::Result<TcpStream> {
    let addresses = address.to_socket_addrs().map_err(|error| {
        std::io::Error::new(
            error.kind(),
            format!("failed to resolve server address {address}: {error}"),
        )
    })?;
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| std::io::Error::other("server I/O timeout is too large"))?;
    let mut last_error = None;
    for resolved in addresses.take(MAX_RESOLVED_ADDRESSES) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&resolved, remaining) {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    let detail = last_error.map_or_else(
        || "the address resolved to no usable socket".to_string(),
        |error| error.to_string(),
    );
    Err(std::io::Error::other(format!(
        "failed to connect to server at {address} within {timeout:?}: {detail}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::encode_frame_to_vec;
    use std::io::Cursor;

    #[test]
    fn tcp_test_client_decodes_valid_frames_and_rejects_partial_preamble_eof() {
        let build_id = [0x61; 32];
        let mut wire = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id).to_vec();
        wire.extend_from_slice(&encode_frame_to_vec(&ServerMsg::Echo { id: 42 }).expect("echo"));

        let mut client = TcpTestClient::new(Cursor::new(wire), build_id);
        assert_eq!(
            client.read_message().expect("echo"),
            Some(ServerMsg::Echo { id: 42 })
        );
        assert_eq!(client.read_message().expect("eof"), None);

        let partial = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id)[..12].to_vec();
        let mut short = TcpTestClient::new(Cursor::new(partial), build_id);
        let err = short
            .read_message()
            .expect_err("truncated preamble must fail with UnexpectedEof");
        assert_eq!(err.kind(), ErrorKind::UnexpectedEof);
    }
}

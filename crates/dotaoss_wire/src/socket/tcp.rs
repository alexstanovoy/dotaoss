//! The TCP carrier: frames are the byte stream itself.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use dotaoss_proto::{FrameReader, PREAMBLE_LEN, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_preamble};

use super::frames::{FrameSink, FrameSource, FrameStream, io_context, undecodable};

const READ_BUFFER_LEN: usize = 64 * 1024;
const MAX_RESOLVED_ADDRESSES: usize = 16;

/// The reading side of a TCP connection, which also holds its stream and so
/// can stand for the whole connection.
pub(crate) struct TcpFrames {
    stream: TcpStream,
    reader: FrameReader,
    buffer: Box<[u8]>,
    wait: Duration,
    expected_build_id: [u8; 32],
    preamble_buf: [u8; PREAMBLE_LEN],
    preamble_len: usize,
    preamble_ok: bool,
}

impl TcpFrames {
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

    fn new(stream: TcpStream, expected_build_id: [u8; 32]) -> Self {
        Self {
            stream,
            reader: FrameReader::new(),
            buffer: vec![0; READ_BUFFER_LEN].into_boxed_slice(),
            wait: Duration::ZERO,
            expected_build_id,
            preamble_buf: [0; PREAMBLE_LEN],
            preamble_len: 0,
            preamble_ok: false,
        }
    }
}

impl FrameSource for TcpFrames {
    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        loop {
            if self.preamble_ok
                && let Some(message) = self.reader.next_message().map_err(undecodable)?
            {
                return Ok(Some(message));
            }
            let limit = if self.preamble_ok {
                READ_BUFFER_LEN.min(self.reader.remaining_room())
            } else {
                READ_BUFFER_LEN
            };
            let started = Instant::now();
            let read = self.stream.read(&mut self.buffer[..limit]);
            self.wait = self.wait.saturating_add(started.elapsed());
            let read = match read {
                Ok(0) => {
                    if !self.preamble_ok && self.preamble_len > 0 {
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
            if !self.preamble_ok {
                let need = PREAMBLE_LEN - self.preamble_len;
                let take = need.min(read);
                self.preamble_buf[self.preamble_len..self.preamble_len + take]
                    .copy_from_slice(&self.buffer[..take]);
                self.preamble_len += take;
                if self.preamble_len < PREAMBLE_LEN {
                    continue;
                }
                crate::client::verify_server_preamble(&self.preamble_buf, self.expected_build_id)?;
                self.preamble_ok = true;
                if take < read {
                    self.reader
                        .push(&self.buffer[take..read])
                        .map_err(undecodable)?;
                }
            } else {
                self.reader
                    .push(&self.buffer[..read])
                    .map_err(undecodable)?;
            }
        }
    }

    fn take_wait(&mut self) -> Duration {
        std::mem::take(&mut self.wait)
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
            eprintln!("dotaoss_wire: tcp abort shutdown failed: {err}");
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
            expected_build_id: self.expected_build_id,
            preamble_buf: self.preamble_buf,
            preamble_len: self.preamble_len,
            preamble_ok: self.preamble_ok,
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

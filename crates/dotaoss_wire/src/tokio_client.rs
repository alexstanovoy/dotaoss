//! Async `tokio` TCP client transport (`dotaoss_wire/tokio`).
//!
//! Keeps `dotaoss_wire/native` and `dotaoss_client/transport` strictly `tokio`-free while
//! providing async callers with a preamble-verified, compressed-stream-unpacking,
//! ping-answering `tokio::net::TcpStream` connection built on [`crate::client::Stream`].

use std::io::{self, ErrorKind};
use std::time::Duration;

use dotaoss_proto::{ClientMsg, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_preamble};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::client::Stream;
use crate::{ClientConfig, Greeting, HandshakeError, Welcome};

const READ_BUFFER_LEN: usize = 64 * 1024;

/// An async `tokio` TCP connection speaking the DotaOSS 40-byte preamble, length-prefixed
/// frames, and optional deflate-compressed server batches (`ClientMsg::Compress`).
///
/// # Cancel safety
///
/// Both [`Self::send`] and [`Self::recv`] keep in-flight outbound frame bytes and unread inbound
/// bytes inside `self`, so dropping a future mid-write (for example in `tokio::select!`) will
/// finish flushing the partial frame on the next call rather than corrupting the wire stream.
/// Any write error or write timeout poisons the link so later calls fail immediately with
/// [`ErrorKind::BrokenPipe`].
pub struct AsyncLink {
    stream: TcpStream,
    decoder: Stream,
    read_buf: Box<[u8]>,
    read_pos: usize,
    read_len: usize,
    write_buf: Vec<u8>,
    write_pos: usize,
    timeout: Duration,
    poisoned: bool,
}

impl AsyncLink {
    /// Connects to `address` within `timeout`, enables `TCP_NODELAY`, and sends the 40-byte
    /// wire build preamble.
    pub async fn connect(
        address: &str,
        timeout: Duration,
        config: ClientConfig,
    ) -> io::Result<Self> {
        if timeout.is_zero() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "server I/O timeout must be positive",
            ));
        }
        let mut stream = tokio::time::timeout(timeout, TcpStream::connect(address))
            .await
            .map_err(|_| {
                io::Error::new(
                    ErrorKind::TimedOut,
                    format!("failed to connect to server at {address} within {timeout:?}"),
                )
            })??;
        stream.set_nodelay(true)?;
        let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, config.build_id);
        tokio::time::timeout(timeout, stream.write_all(&preamble))
            .await
            .map_err(|_| {
                io::Error::new(ErrorKind::TimedOut, "timed out sending build preamble")
            })??;
        Ok(Self {
            stream,
            decoder: Stream::new(config.build_id),
            read_buf: vec![0; READ_BUFFER_LEN].into_boxed_slice(),
            read_pos: 0,
            read_len: 0,
            write_buf: Vec::new(),
            write_pos: 0,
            timeout,
            poisoned: false,
        })
    }

    fn ensure_healthy(&self) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::new(
                ErrorKind::BrokenPipe,
                "async link is poisoned after a prior I/O error or write timeout",
            ));
        }
        Ok(())
    }

    async fn flush_write(&mut self) -> io::Result<()> {
        if self.write_pos >= self.write_buf.len() {
            self.write_buf.clear();
            self.write_pos = 0;
            return Ok(());
        }
        let Some(deadline) = tokio::time::Instant::now().checked_add(self.timeout) else {
            self.poisoned = true;
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "write timeout overflow",
            ));
        };
        while let Some(remaining) = self.write_buf.get(self.write_pos..) {
            if remaining.is_empty() {
                break;
            }
            let step = tokio::time::timeout_at(deadline, self.stream.write(remaining)).await;
            match step {
                Ok(Ok(0)) => {
                    self.poisoned = true;
                    return Err(io::Error::new(
                        ErrorKind::WriteZero,
                        "server closed while writing client message",
                    ));
                }
                Ok(Ok(n)) => {
                    self.write_pos = self.write_pos.saturating_add(n);
                }
                Ok(Err(err)) => {
                    self.poisoned = true;
                    return Err(err);
                }
                Err(_) => {
                    self.poisoned = true;
                    return Err(io::Error::new(
                        ErrorKind::TimedOut,
                        "timed out writing client message",
                    ));
                }
            }
        }
        self.write_buf.clear();
        self.write_pos = 0;
        Ok(())
    }

    /// Encodes and writes one [`ClientMsg`] frame within the link's I/O timeout.
    pub async fn send(&mut self, message: &ClientMsg) -> io::Result<()> {
        self.ensure_healthy()?;
        self.flush_write().await?;
        self.write_buf = crate::client::encode(message)?;
        self.write_pos = 0;
        self.flush_write().await
    }

    /// Receives the next [`ServerMsg`], transparently verifying the server's 40-byte preamble,
    /// unpacking [`ServerMsg::Compressed`] batches, and answering [`ServerMsg::Ping`] with
    /// [`ClientMsg::Pong`]. Returns `Ok(None)` on clean EOF.
    pub async fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
        self.ensure_healthy()?;
        self.flush_write().await?;
        loop {
            let mut slice = self
                .read_buf
                .get(self.read_pos..self.read_len)
                .unwrap_or_default();
            let next = self.decoder.next(&mut slice);
            self.read_pos = self.read_len.saturating_sub(slice.len());
            if let Some(message) = next? {
                if matches!(message, ServerMsg::Ping) {
                    self.write_buf = crate::client::encode(&ClientMsg::Pong)?;
                    self.write_pos = 0;
                    self.flush_write().await?;
                    continue;
                }
                return Ok(Some(message));
            }
            if self.read_pos < self.read_len {
                self.poisoned = true;
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "server frame exceeded decoder buffer",
                ));
            }
            // `Stream::next` consumed all buffered bytes without completing a message; refill.
            self.read_pos = 0;
            self.read_len = 0;
            let read = tokio::time::timeout(self.timeout, self.stream.read(&mut self.read_buf))
                .await
                .map_err(|_| {
                    io::Error::new(ErrorKind::TimedOut, "timed out reading server message")
                })??;
            if read == 0 {
                if self.decoder.has_partial_preamble() {
                    return Err(io::Error::new(
                        ErrorKind::UnexpectedEof,
                        "server closed before sending full build preamble",
                    ));
                }
                return Ok(None);
            }
            self.read_len = read;
        }
    }

    /// Sends `Hello` and awaits `Welcome` (answering pings meanwhile), bounded by both the
    /// link's timeout and the maximum pre-welcome message count.
    pub async fn greet(&mut self, greeting: Greeting) -> Result<Welcome, HandshakeError> {
        let hello =
            ClientMsg::hello_with_agent(greeting.role, greeting.name, greeting.key, greeting.agent);
        let timeout = self.timeout;
        tokio::time::timeout(timeout, async {
            self.send(&hello).await.map_err(HandshakeError::from)?;
            for _ in 0..crate::handshake::MAX_MESSAGES_BEFORE_WELCOME {
                match self.recv().await {
                    Ok(Some(ServerMsg::Welcome {
                        player_id,
                        slot,
                        tick_rate,
                        mode,
                        rejoin,
                    })) => {
                        return Ok(Welcome {
                            player: player_id,
                            slot,
                            tick_rate,
                            mode,
                            rejoin,
                        });
                    }
                    Ok(Some(ServerMsg::Refused { reason })) => {
                        return Err(HandshakeError::Refused(reason));
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        return Err(io::Error::other(
                            "server closed the connection before Welcome",
                        )
                        .into());
                    }
                    Err(error) => return Err(HandshakeError::from(error)),
                }
            }
            Err(io::Error::other("server never sent Welcome").into())
        })
        .await
        .unwrap_or_else(|_| {
            self.poisoned = true;
            Err(io::Error::new(ErrorKind::TimedOut, "timed out waiting for Welcome").into())
        })
    }

    /// Flushes any pending outbound bytes and gracefully shuts down the write half of the stream.
    pub async fn shutdown(&mut self) -> io::Result<()> {
        self.ensure_healthy()?;
        self.flush_write().await?;
        self.stream.shutdown().await
    }
}

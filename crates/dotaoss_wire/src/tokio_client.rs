//! Async `tokio` TCP client transport (`dotaoss_wire/tokio`).
//!
//! Keeps `dotaoss_wire/native` and `dotaoss_client_sdk/transport` strictly `tokio`-free while
//! providing async callers with a preamble-verified, compressed-stream-unpacking,
//! ping-answering `tokio::net::TcpStream` connection built on [`crate::client::Stream`].

use std::io::{self, ErrorKind};
use std::time::Duration;

use dotaoss_proto::{ClientMsg, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_preamble};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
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
pub struct AsyncLink<S = TcpStream> {
    stream: S,
    decoder: Stream,
    read_buf: Box<[u8]>,
    read_pos: usize,
    read_len: usize,
    write_buf: Vec<u8>,
    write_pos: usize,
    timeout: Duration,
    poisoned: bool,
}

impl AsyncLink<TcpStream> {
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
        let stream = tokio::time::timeout(timeout, TcpStream::connect(address))
            .await
            .map_err(|_| {
                io::Error::new(
                    ErrorKind::TimedOut,
                    format!("failed to connect to server at {address} within {timeout:?}"),
                )
            })??;
        stream.set_nodelay(true)?;
        Self::init_stream(stream, timeout, config).await
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncLink<S> {
    /// Wraps an already-connected async byte stream (e.g. `tokio::io::DuplexStream`) and sends
    /// the 40-byte wire build preamble within `timeout`.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn from_stream(
        stream: S,
        timeout: Duration,
        config: ClientConfig,
    ) -> io::Result<Self> {
        if timeout.is_zero() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "server I/O timeout must be positive",
            ));
        }
        Self::init_stream(stream, timeout, config).await
    }

    async fn init_stream(
        mut stream: S,
        timeout: Duration,
        config: ClientConfig,
    ) -> io::Result<Self> {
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
        crate::client::encode_into(message, &mut self.write_buf)?;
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
                    crate::client::encode_into(&ClientMsg::Pong, &mut self.write_buf)?;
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
        let hello = greeting.into_message()?;
        let timeout = self.timeout;
        tokio::time::timeout(timeout, async {
            self.send(&hello).await.map_err(HandshakeError::from)?;
            self.send(&ClientMsg::Compress(dotaoss_proto::Codec::Deflate))
                .await
                .map_err(HandshakeError::from)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{PREAMBLE_LEN, Role, encode_frame_to_vec};

    #[test]
    fn from_stream_exchanges_preambles_answers_ping_and_times_out_deterministically() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        rt.block_on(async {
            let build_id = [0x33; 32];
            let (client_io, mut server_io) = tokio::io::duplex(4096);
            let server = tokio::spawn(async move {
                let mut client_preamble = [0u8; PREAMBLE_LEN];
                server_io
                    .read_exact(&mut client_preamble)
                    .await
                    .expect("client preamble");
                assert_eq!(
                    client_preamble,
                    encode_preamble(WIRE_PREAMBLE_MAGIC, build_id)
                );
                server_io
                    .write_all(&encode_preamble(WIRE_PREAMBLE_MAGIC, build_id))
                    .await
                    .expect("server preamble");
                server_io
                    .write_all(&encode_frame_to_vec(&ServerMsg::Ping).expect("ping"))
                    .await
                    .expect("send ping");
                server_io
                    .write_all(&encode_frame_to_vec(&ServerMsg::Echo { id: 9 }).expect("echo"))
                    .await
                    .expect("send echo");
                // Read client Pong reply triggered automatically by AsyncLink::recv.
                let pong = encode_frame_to_vec(&ClientMsg::Pong).expect("pong");
                let mut got = vec![0u8; pong.len()];
                server_io.read_exact(&mut got).await.expect("pong");
                assert_eq!(got, pong);
                // Stay silent past timeout so client times out deterministically.
                tokio::time::sleep(Duration::from_secs(10)).await;
            });

            let mut link = AsyncLink::from_stream(
                client_io,
                Duration::from_secs(2),
                ClientConfig { build_id },
            )
            .await
            .expect("from_stream");
            let msg = link.recv().await.expect("recv echo");
            assert_eq!(msg, Some(ServerMsg::Echo { id: 9 }));

            let err = link.recv().await.expect_err("silent server times out");
            assert_eq!(err.kind(), ErrorKind::TimedOut);

            link.send(&ClientMsg::hello(Role::Spectator, "t", None))
                .await
                .expect("send after read timeout still works");
            server.abort();
        });
    }
}

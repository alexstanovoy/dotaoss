//! Async `tokio` TCP client transport (`dotaoss_wire/tokio`).
//!
//! Keeps `dotaoss_wire/native` and `dotaoss_client/transport` strictly `tokio`-free while
//! providing async callers with a framed, preamble-verified, ping-answering `tokio::net::TcpStream`
//! connection.

use std::io::{self, ErrorKind};
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, FrameReader, PREAMBLE_LEN, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_preamble,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::{ClientConfig, Greeting, HandshakeError, Welcome};

const READ_BUFFER_LEN: usize = 64 * 1024;

/// An async `tokio` TCP connection speaking the DotaOSS 40-byte preamble and length-prefixed
/// frame wire protocol.
pub struct AsyncLink {
    stream: TcpStream,
    reader: FrameReader,
    buffer: Box<[u8]>,
    timeout: Duration,
    expected_build_id: [u8; 32],
    preamble_buf: [u8; PREAMBLE_LEN],
    preamble_len: usize,
    preamble_ok: bool,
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
            reader: FrameReader::new(),
            buffer: vec![0; READ_BUFFER_LEN].into_boxed_slice(),
            timeout,
            expected_build_id: config.build_id,
            preamble_buf: [0; PREAMBLE_LEN],
            preamble_len: 0,
            preamble_ok: false,
        })
    }

    /// Encodes and writes one [`ClientMsg`] frame within the link's I/O timeout.
    pub async fn send(&mut self, message: &ClientMsg) -> io::Result<()> {
        let frame = crate::client::encode(message)?;
        tokio::time::timeout(self.timeout, self.stream.write_all(&frame))
            .await
            .map_err(|_| {
                io::Error::new(ErrorKind::TimedOut, "timed out writing client message")
            })??;
        Ok(())
    }

    /// Receives the next [`ServerMsg`], transparently verifying the server's 40-byte preamble and
    /// answering [`ServerMsg::Ping`] with [`ClientMsg::Pong`]. Returns `Ok(None)` on clean EOF.
    pub async fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
        loop {
            if self.preamble_ok
                && let Some(message) = self.reader.next_message().map_err(undecodable)?
            {
                if matches!(message, ServerMsg::Ping) {
                    self.send(&ClientMsg::Pong).await?;
                    continue;
                }
                return Ok(Some(message));
            }
            let limit = if self.preamble_ok {
                READ_BUFFER_LEN.min(self.reader.remaining_room())
            } else {
                READ_BUFFER_LEN
            };
            let read =
                tokio::time::timeout(self.timeout, self.stream.read(&mut self.buffer[..limit]))
                    .await
                    .map_err(|_| {
                        io::Error::new(ErrorKind::TimedOut, "timed out reading server message")
                    })??;
            if read == 0 {
                if !self.preamble_ok && self.preamble_len > 0 {
                    return Err(io::Error::new(
                        ErrorKind::UnexpectedEof,
                        "server closed before sending full build preamble",
                    ));
                }
                return Ok(None);
            }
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

    /// Sends `Hello` and awaits `Welcome` (answering pings meanwhile).
    pub async fn greet(&mut self, greeting: Greeting) -> Result<Welcome, HandshakeError> {
        let hello =
            ClientMsg::hello_with_agent(greeting.role, greeting.name, greeting.key, greeting.agent);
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
                    return Err(
                        io::Error::other("server closed the connection before Welcome").into(),
                    );
                }
                Err(error) => return Err(HandshakeError::from(error)),
            }
        }
        Err(io::Error::other("server never sent Welcome").into())
    }

    /// Gracefully shuts down the write half of the TCP stream.
    pub async fn shutdown(&mut self) -> io::Result<()> {
        self.stream.shutdown().await
    }
}

fn undecodable(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        format!("undecodable server message: {error}"),
    )
}

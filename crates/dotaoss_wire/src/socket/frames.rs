//! What the socket transports are made of: framed connections that read
//! whole messages and write whole frames, whatever carries them, and the
//! [`Endpoint`] that says which carrier to dial.

use std::time::Duration;

use crate::Unpacker;
pub(crate) use crate::client::undecodable;
use dotaoss_proto::{ClientMsg, ServerMsg};

use super::tcp::TcpFrames;
#[cfg(feature = "websocket")]
use super::ws::{TlsConfig, WsFrames};

/// The reading half of a framed connection.
pub(crate) trait FrameSource: Send {
    /// The next server message, blocking up to the connection's I/O timeout;
    /// none after a clean close. A timeout, a reset or an undecodable
    /// message is an error (`InvalidData` for the last).
    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>>;

    /// Writes what the sending half queued, for a carrier whose one thread both reads and writes
    /// (a WebSocket): called by a reader that waits for its caller instead of reading, so that
    /// the connection is not taken for dead meanwhile. A no-op where any thread may write.
    fn write_queued(&mut self) -> std::io::Result<()> {
        Ok(())
    }

    /// Status supplied by the WebSocket close frame, if one arrived.
    fn websocket_close_status(&self) -> Option<u16> {
        None
    }

    /// Time spent waiting on the socket since the last call.
    fn take_wait(&mut self) -> Duration {
        Duration::ZERO
    }
}

/// The writing half of a framed connection.
pub(crate) trait FrameSink: Send {
    /// Sends whole frames (`u32 LE length | postcard`), one after another.
    fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()>;

    /// Breaks the connection so that a reader blocked on it wakes with an
    /// error or the end.
    fn abort(&mut self);
}

/// A framed connection to a server, whole. [`Link`](super::Link) uses it as
/// it is; [`Net`](super::Net) splits it into a reader thread's half and the
/// caller's half.
pub(crate) trait FrameStream: FrameSource + FrameSink {
    fn split(self: Box<Self>) -> std::io::Result<(Box<dyn FrameSource>, Box<dyn FrameSink>)>;
}

/// A carrier with the connection's compressed parts unpacked: what every
/// [`Endpoint`] opens, so a reader sees the server's messages one by one,
/// whether it asked for compression or not.
pub(crate) struct Unpacking<S: ?Sized> {
    unpacker: Unpacker,
    inner: Box<S>,
}

/// `carrier` with its compressed parts unpacked.
fn unpacking(carrier: Box<dyn FrameStream>) -> Box<dyn FrameStream> {
    Box::new(Unpacking {
        unpacker: Unpacker::new(),
        inner: carrier,
    })
}

impl FrameSource for Unpacking<dyn FrameSource> {
    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        crate::client::unpack(&mut self.unpacker, || self.inner.read_message())
    }

    fn write_queued(&mut self) -> std::io::Result<()> {
        self.inner.write_queued()
    }

    fn websocket_close_status(&self) -> Option<u16> {
        self.inner.websocket_close_status()
    }

    fn take_wait(&mut self) -> Duration {
        self.inner.take_wait()
    }
}

impl FrameSource for Unpacking<dyn FrameStream> {
    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        crate::client::unpack(&mut self.unpacker, || self.inner.read_message())
    }

    fn take_wait(&mut self) -> Duration {
        self.inner.take_wait()
    }
}

impl FrameSink for Unpacking<dyn FrameStream> {
    fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
        self.inner.send_frames(frames)
    }

    fn abort(&mut self) {
        self.inner.abort();
    }
}

impl FrameStream for Unpacking<dyn FrameStream> {
    fn split(self: Box<Self>) -> std::io::Result<(Box<dyn FrameSource>, Box<dyn FrameSink>)> {
        let (source, sink) = self.inner.split()?;
        let source = Unpacking {
            unpacker: self.unpacker,
            inner: source,
        };
        Ok((Box::new(source), sink))
    }
}

/// Encodes `message` in the memory of `frame` and sends it as one frame.
pub(crate) fn send_message(
    sink: &mut (impl FrameSink + ?Sized),
    message: &ClientMsg,
    frame: &mut Vec<u8>,
) -> std::io::Result<()> {
    crate::client::encode_into(message, frame)?;
    sink.send_frames(std::slice::from_ref(frame))
        .map_err(|error| io_context("failed to send client message", error))
}

pub(crate) fn io_context(context: &str, error: std::io::Error) -> std::io::Error {
    std::io::Error::new(error.kind(), format!("{context}: {error}"))
}

/// Where a client dials: a TCP address, or with the `websocket` feature a
/// `ws://` or `wss://` URL. Text parses as `host:port` or `tcp://host:port`
/// for TCP, which stays the default, and by its scheme otherwise.
#[derive(Clone)]
pub struct Endpoint {
    kind: Kind,
}

#[derive(Clone)]
enum Kind {
    Tcp(String),
    #[cfg(feature = "websocket")]
    Ws {
        url: String,
        tls: TlsConfig,
    },
}

impl Endpoint {
    pub fn parse(text: &str) -> std::io::Result<Endpoint> {
        if text.starts_with("ws://") || text.starts_with("wss://") {
            return Self::websocket(text);
        }
        Ok(Endpoint {
            kind: Kind::Tcp(text.strip_prefix("tcp://").unwrap_or(text).to_owned()),
        })
    }

    #[cfg(feature = "websocket")]
    fn websocket(url: &str) -> std::io::Result<Endpoint> {
        Ok(Endpoint {
            kind: Kind::Ws {
                url: url.to_owned(),
                tls: TlsConfig::webpki(),
            },
        })
    }

    #[cfg(not(feature = "websocket"))]
    fn websocket(url: &str) -> std::io::Result<Endpoint> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!("{url}: this build has no WebSocket transport (feature `websocket`)"),
        ))
    }

    /// The same endpoint trusting `tls` for a `wss://` server; TCP and
    /// `ws://` are not affected.
    #[cfg(feature = "websocket")]
    pub fn with_tls(mut self, tls: TlsConfig) -> Endpoint {
        if let Kind::Ws { tls: own, .. } = &mut self.kind {
            *own = tls;
        }
        self
    }

    /// Dials within `connect_timeout`; reads and writes are then bounded by
    /// `io_timeout`. Sends the client's 40-byte raw build preamble immediately
    /// and validates the server's 40-byte raw preamble on the first read.
    pub(crate) fn open(
        &self,
        build_id: [u8; 32],
        connect_timeout: Duration,
        io_timeout: Duration,
    ) -> std::io::Result<Box<dyn FrameStream>> {
        let carrier: Box<dyn FrameStream> = match &self.kind {
            Kind::Tcp(address) => Box::new(TcpFrames::open(
                address,
                build_id,
                connect_timeout,
                io_timeout,
            )?),
            #[cfg(feature = "websocket")]
            Kind::Ws { url, tls } => Box::new(WsFrames::open(
                url,
                tls,
                build_id,
                connect_timeout,
                io_timeout,
            )?),
        };
        Ok(unpacking(carrier))
    }
}

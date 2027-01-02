//! Shared QUIC peer abstraction, transport defaults, and SHA-256 certificate digest helpers.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use quinn::{Connection, ConnectionError, RecvStream, SendDatagramError, SendStream};

#[cfg(feature = "quic-server")]
use super::h3::WebSession;

/// Default QUIC keep-alive interval (2 seconds).
pub const DEFAULT_KEEP_ALIVE: Duration = Duration::from_secs(2);
/// Default QUIC idle timeout (10 seconds).
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(10);
/// Default concurrent bidirectional stream cap per peer.
pub const DEFAULT_MAX_BIDI_STREAMS: u32 = 4;
/// Default concurrent unidirectional stream cap per peer.
pub const DEFAULT_MAX_UNI_STREAMS: u32 = 16;
/// Default per-stream receive window for servers (64 KiB).
pub const DEFAULT_SERVER_STREAM_RECEIVE_WINDOW: u32 = 64 * 1024;
/// Default connection-wide receive window for servers (256 KiB).
pub const DEFAULT_SERVER_RECEIVE_WINDOW: u32 = 256 * 1024;
/// Default per-stream receive window for native clients (4 MiB, enough for full snapshots).
pub const DEFAULT_CLIENT_STREAM_RECEIVE_WINDOW: u32 = 4 * 1024 * 1024;
/// Default connection-wide receive window for native clients (8 MiB).
pub const DEFAULT_CLIENT_RECEIVE_WINDOW: u32 = 8 * 1024 * 1024;
/// Default QUIC datagram buffer in each direction (64 KiB).
pub const DEFAULT_DATAGRAM_BUFFER: usize = 64 * 1024;
/// Conservative datagram payload ceiling that fits both native QUIC and WebTransport from tick 0.
pub const MAX_DATAGRAM_PAYLOAD: usize = 1_100;

/// Errors raised while configuring, binding, or connecting a QUIC endpoint.
#[derive(Debug)]
pub enum QuicError {
    Io(io::Error),
    Tls(rustls::Error),
    Crypto(quinn::crypto::rustls::NoInitialCipherSuite),
    Connect(quinn::ConnectError),
    Connection(ConnectionError),
    IdleTimeout(quinn::VarIntBoundsExceeded),
    Certificate(String),
}

impl fmt::Display for QuicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Tls(error) => write!(f, "TLS configuration failed: {error}"),
            Self::Crypto(error) => write!(f, "QUIC TLS suite unavailable: {error}"),
            Self::Connect(error) => write!(f, "could not start QUIC connection: {error}"),
            Self::Connection(error) => write!(f, "QUIC connection failed: {error}"),
            Self::IdleTimeout(error) => write!(f, "invalid QUIC idle timeout: {error}"),
            Self::Certificate(error) => write!(f, "certificate error: {error}"),
        }
    }
}

impl std::error::Error for QuicError {}

impl From<io::Error> for QuicError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<rustls::Error> for QuicError {
    fn from(error: rustls::Error) -> Self {
        Self::Tls(error)
    }
}

impl From<quinn::crypto::rustls::NoInitialCipherSuite> for QuicError {
    fn from(error: quinn::crypto::rustls::NoInitialCipherSuite) -> Self {
        Self::Crypto(error)
    }
}

impl From<quinn::ConnectError> for QuicError {
    fn from(error: quinn::ConnectError) -> Self {
        Self::Connect(error)
    }
}

impl From<ConnectionError> for QuicError {
    fn from(error: ConnectionError) -> Self {
        Self::Connection(error)
    }
}

impl From<quinn::VarIntBoundsExceeded> for QuicError {
    fn from(error: quinn::VarIntBoundsExceeded) -> Self {
        Self::IdleTimeout(error)
    }
}

/// QUIC transport parameters shared by client and server endpoints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportLimits {
    pub keep_alive: Option<Duration>,
    pub idle_timeout: Option<Duration>,
    pub max_bidi_streams: u32,
    pub max_uni_streams: u32,
    pub stream_receive_window: u32,
    pub receive_window: u32,
    pub datagram_receive_buffer: usize,
    pub datagram_send_buffer: usize,
}

impl Default for TransportLimits {
    fn default() -> Self {
        Self::server_default()
    }
}

impl TransportLimits {
    /// Tight flow-control defaults for servers so unread peer streams cannot pin megabytes.
    pub const fn server_default() -> Self {
        Self {
            keep_alive: Some(DEFAULT_KEEP_ALIVE),
            idle_timeout: Some(DEFAULT_IDLE_TIMEOUT),
            max_bidi_streams: DEFAULT_MAX_BIDI_STREAMS,
            max_uni_streams: DEFAULT_MAX_UNI_STREAMS,
            stream_receive_window: DEFAULT_SERVER_STREAM_RECEIVE_WINDOW,
            receive_window: DEFAULT_SERVER_RECEIVE_WINDOW,
            datagram_receive_buffer: DEFAULT_DATAGRAM_BUFFER,
            datagram_send_buffer: DEFAULT_DATAGRAM_BUFFER,
        }
    }

    /// Receive-window defaults for native clients large enough for multi-megabyte snapshots.
    pub const fn client_default() -> Self {
        Self {
            keep_alive: Some(DEFAULT_KEEP_ALIVE),
            idle_timeout: Some(DEFAULT_IDLE_TIMEOUT),
            max_bidi_streams: DEFAULT_MAX_BIDI_STREAMS,
            max_uni_streams: DEFAULT_MAX_UNI_STREAMS,
            stream_receive_window: DEFAULT_CLIENT_STREAM_RECEIVE_WINDOW,
            receive_window: DEFAULT_CLIENT_RECEIVE_WINDOW,
            datagram_receive_buffer: DEFAULT_DATAGRAM_BUFFER,
            datagram_send_buffer: DEFAULT_DATAGRAM_BUFFER,
        }
    }

    pub fn build(&self) -> Result<Arc<quinn::TransportConfig>, QuicError> {
        let mut transport = quinn::TransportConfig::default();
        transport.max_concurrent_bidi_streams(self.max_bidi_streams.into());
        transport.max_concurrent_uni_streams(self.max_uni_streams.into());
        transport.stream_receive_window(self.stream_receive_window.into());
        transport.receive_window(self.receive_window.into());
        transport.keep_alive_interval(self.keep_alive);
        let idle = match self.idle_timeout {
            Some(duration) => Some(quinn::IdleTimeout::try_from(duration)?),
            None => None,
        };
        transport.max_idle_timeout(idle);
        transport.datagram_receive_buffer_size(Some(self.datagram_receive_buffer));
        transport.datagram_send_buffer_size(self.datagram_send_buffer);
        Ok(Arc::new(transport))
    }
}

/// Why a [`Peer`] connection or WebTransport session ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerClose {
    /// Application-level close with code and reason (QUIC `CONNECTION_CLOSE` or WebTransport
    /// `CLOSE_WEBTRANSPORT_SESSION` capsule).
    Application { code: u32, reason: Vec<u8> },
    /// Transport-level QUIC connection error (e.g., idle timeout or reset).
    ConnectionLost(ConnectionError),
    /// The WebTransport CONNECT stream finished without a close capsule.
    StreamClosed,
    /// The browser sent more than [`super::h3::MAX_CLOSE_BYTES`] on the CONNECT stream.
    OversizedClose,
}

impl fmt::Display for PeerClose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Application { code, reason } => {
                write!(
                    f,
                    "closed with code {code}: {}",
                    String::from_utf8_lossy(reason)
                )
            }
            Self::ConnectionLost(error) => write!(f, "connection lost: {error}"),
            Self::StreamClosed => f.write_str("session stream ended"),
            Self::OversizedClose => f.write_str("session control stream exceeded limit"),
        }
    }
}

enum PeerInner {
    Native(Connection),
    #[cfg(feature = "quic-server")]
    Web(Box<WebSession>),
}

/// A connected QUIC peer, either a native client or a browser WebTransport session.
///
/// For a WebTransport page, the session ID is transparently prepended to every opened/accepted
/// stream and every datagram; callers use the same channel operations for both kinds.
pub struct Peer {
    inner: PeerInner,
}

impl Peer {
    pub fn native(conn: Connection) -> Self {
        Self {
            inner: PeerInner::Native(conn),
        }
    }

    #[cfg(feature = "quic-server")]
    pub fn web(session: WebSession) -> Self {
        Self {
            inner: PeerInner::Web(Box::new(session)),
        }
    }

    pub const fn is_web(&self) -> bool {
        match &self.inner {
            PeerInner::Native(_) => false,
            #[cfg(feature = "quic-server")]
            PeerInner::Web(_) => true,
        }
    }

    pub const fn session_id(&self) -> Option<u64> {
        match &self.inner {
            PeerInner::Native(_) => None,
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => Some(session.session_id()),
        }
    }

    pub fn connection(&self) -> &Connection {
        match &self.inner {
            PeerInner::Native(conn) => conn,
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.connection(),
        }
    }

    pub fn remote_address(&self) -> SocketAddr {
        self.connection().remote_address()
    }

    /// Maximum application payload bytes that fit in one datagram for this peer.
    pub fn max_datagram_size(&self) -> usize {
        match &self.inner {
            PeerInner::Native(conn) => conn.max_datagram_size().unwrap_or(0),
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.max_datagram_size(),
        }
    }

    /// Sends one unreliable datagram payload to the peer.
    pub fn send_datagram(&self, payload: &[u8]) -> Result<(), SendDatagramError> {
        match &self.inner {
            PeerInner::Native(conn) => conn.send_datagram(Bytes::copy_from_slice(payload)),
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.send_datagram(payload),
        }
    }

    /// Reads the next unreliable datagram payload from the peer.
    pub async fn read_datagram(&self) -> Result<Bytes, ConnectionError> {
        match &self.inner {
            PeerInner::Native(conn) => conn.read_datagram().await,
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.read_datagram().await,
        }
    }

    /// Opens a server- or client-initiated unidirectional stream for this session.
    pub async fn open_uni(&self) -> Result<SendStream, ConnectionError> {
        match &self.inner {
            PeerInner::Native(conn) => conn.open_uni().await,
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.open_uni().await,
        }
    }

    /// Accepts the next unidirectional stream belonging to this session.
    pub async fn accept_uni(&self) -> Option<RecvStream> {
        match &self.inner {
            PeerInner::Native(conn) => conn.accept_uni().await.ok(),
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.accept_uni().await,
        }
    }

    /// Opens a bidirectional stream belonging to this session.
    pub async fn open_bi(&self) -> Result<(SendStream, RecvStream), ConnectionError> {
        match &self.inner {
            PeerInner::Native(conn) => conn.open_bi().await,
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.open_bi().await,
        }
    }

    /// Accepts the next bidirectional stream belonging to this session.
    pub async fn accept_bi(&self) -> Option<(SendStream, RecvStream)> {
        match &self.inner {
            PeerInner::Native(conn) => conn.accept_bi().await.ok(),
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.accept_bi().await,
        }
    }

    /// Waits for the peer or connection to close and returns the reason.
    pub async fn closed(&mut self) -> PeerClose {
        match &mut self.inner {
            PeerInner::Native(conn) => match conn.closed().await {
                ConnectionError::ApplicationClosed(close) => PeerClose::Application {
                    code: u32::try_from(close.error_code.into_inner()).unwrap_or(u32::MAX),
                    reason: close.reason.to_vec(),
                },
                other => PeerClose::ConnectionLost(other),
            },
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.closed().await,
        }
    }

    /// Closes the peer cleanly with an application code and reason.
    pub async fn close(self, code: u32, reason: &[u8]) {
        match self.inner {
            PeerInner::Native(conn) => conn.close(code.into(), reason),
            #[cfg(feature = "quic-server")]
            PeerInner::Web(session) => session.close(code, reason).await,
        }
    }
}

/// Computes the SHA-256 digest of a DER-encoded certificate.
pub fn sha256_der(der: &[u8]) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, der);
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

/// Formats a 32-byte SHA-256 digest as 64 lowercase hexadecimal ASCII characters.
pub fn format_sha256_hex(bytes: &[u8; 32]) -> String {
    const HEX: [char; 16] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ];
    let mut out = String::with_capacity(64);
    for &byte in bytes {
        if let Some(&hi) = HEX.get(usize::from(byte >> 4)) {
            out.push(hi);
        }
        if let Some(&lo) = HEX.get(usize::from(byte & 0x0f)) {
            out.push(lo);
        }
    }
    out
}

/// Parses a 64-character hexadecimal SHA-256 digest.
pub fn parse_sha256_hex(hex: &str) -> Option<[u8; 32]> {
    let bytes = hex.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let mut out = [0u8; 32];
    for (slot, &[hi, lo]) in out.iter_mut().zip(pairs.iter()) {
        let high = hex_nibble(hi)?;
        let low = hex_nibble(lo)?;
        *slot = (high << 4) | low;
    }
    Some(out)
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte.wrapping_sub(b'0')),
        b'a'..=b'f' => Some(byte.wrapping_sub(b'a').wrapping_add(10)),
        b'A'..=b'F' => Some(byte.wrapping_sub(b'A').wrapping_add(10)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex_roundtrips_and_rejects_bad_input() {
        let raw = [0x0f; 32];
        let hex = format_sha256_hex(&raw);
        assert_eq!(hex.len(), 64);
        assert_eq!(parse_sha256_hex(&hex), Some(raw));
        assert_eq!(parse_sha256_hex(&hex.to_uppercase()), Some(raw));
        assert_eq!(parse_sha256_hex("short"), None);
        assert_eq!(parse_sha256_hex(&"z".repeat(64)), None);
    }
}

//! QUIC and WebTransport transport layer over `quinn`.
//!
//! - [`h3`]: pure HTTP/3 WebTransport request/settings/capsule parsing (always available, I/O-free)
//!   plus the server-side WebTransport session handshake (`quic-server`).
//! - `quic-client`: native QUIC client with TLS 1.3 WebPKI or pinned SHA-256 certificate trust.
//! - `quic-server`: single-port dual-ALPN QUIC + WebTransport server with self-signed 13-day ECDSA
//!   P-256 certificates or PEM files.

#[cfg(feature = "quic-server")]
pub mod cert;
#[cfg(feature = "quic-client")]
mod client;
pub mod h3;
#[cfg(any(feature = "quic-client", feature = "quic-server"))]
mod peer;
#[cfg(feature = "quic-server")]
mod server;

#[cfg(feature = "quic-server")]
pub use cert::{SELF_SIGNED_DAYS, ServerCertificate};
#[cfg(feature = "quic-client")]
pub use client::{ClientConfig, QuicClient, ServerTrust};
#[cfg(any(feature = "quic-client", feature = "quic-server"))]
pub use peer::{
    DEFAULT_CLIENT_RECEIVE_WINDOW, DEFAULT_CLIENT_STREAM_RECEIVE_WINDOW, DEFAULT_DATAGRAM_BUFFER,
    DEFAULT_IDLE_TIMEOUT, DEFAULT_KEEP_ALIVE, DEFAULT_MAX_BIDI_STREAMS, DEFAULT_MAX_UNI_STREAMS,
    DEFAULT_SERVER_RECEIVE_WINDOW, DEFAULT_SERVER_STREAM_RECEIVE_WINDOW, MAX_DATAGRAM_PAYLOAD,
    Peer, PeerClose, QuicError, TransportLimits, format_sha256_hex, parse_sha256_hex, sha256_der,
};
#[cfg(feature = "quic-server")]
pub use server::{
    AcceptError, AcceptedPeer, DEFAULT_HANDSHAKE_TIMEOUT, QuicServer, ServerConfig,
    WEBTRANSPORT_ALPN,
};

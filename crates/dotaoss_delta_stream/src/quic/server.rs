//! Single-port dual-ALPN QUIC server accepting both native clients and Chromium/Firefox
//! WebTransport pages on the same UDP socket and TLS 1.3 certificate.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use super::cert::ServerCertificate;
use super::h3::{
    self, BrowserKind, PageRequest, classify_browser, format_settings, origin_allowed, path_matches,
};
use super::peer::{Peer, QuicError, TransportLimits};

/// Default timeout for completing a browser's HTTP/3 WebTransport handshake.
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// HTTP/3 ALPN identifier announced for WebTransport browser pages.
pub const WEBTRANSPORT_ALPN: &[u8] = b"h3";
/// Application close code used when a connection negotiates an unknown ALPN.
const UNKNOWN_ALPN_CLOSE: u32 = 0x4005;

/// Configuration for [`QuicServer`].
#[derive(Clone)]
pub struct ServerConfig {
    /// Native protocol ALPN token (e.g. `b"dotaoss/1"`).
    pub native_alpn: Vec<u8>,
    /// Required HTTP/3 `:path` for WebTransport pages (e.g. `"/dotaoss"`).
    pub web_path: String,
    /// Allowed browser `Origin` header values. When empty, only loopback origins pass.
    pub allowed_origins: Vec<String>,
    pub certificate: ServerCertificate,
    pub transport: TransportLimits,
    pub allow_migration: bool,
    pub handshake_timeout: Duration,
    /// Optional deterministic RNG seed for `quinn` endpoint state in tests.
    pub rng_seed: Option<[u8; 32]>,
}

impl ServerConfig {
    pub fn new(
        native_alpn: impl Into<Vec<u8>>,
        web_path: impl Into<String>,
        certificate: ServerCertificate,
    ) -> Self {
        Self {
            native_alpn: native_alpn.into(),
            web_path: web_path.into(),
            allowed_origins: Vec::new(),
            certificate,
            transport: TransportLimits::server_default(),
            allow_migration: true,
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
            rng_seed: None,
        }
    }
}

/// A newly accepted peer on [`QuicServer`].
pub enum AcceptedPeer {
    /// Native QUIC client negotiating `config.native_alpn`.
    Native(Peer),
    /// Browser WebTransport page negotiating `b"h3"` with validated path and origin.
    Web {
        peer: Peer,
        request: PageRequest,
        settings: Vec<(u64, u64)>,
    },
}

impl AcceptedPeer {
    pub fn into_peer(self) -> Peer {
        match self {
            Self::Native(peer) | Self::Web { peer, .. } => peer,
        }
    }
}

/// Why an incoming QUIC connection was not accepted as a [`Peer`].
#[derive(Debug)]
pub enum AcceptError {
    Handshake(quinn::ConnectionError),
    UnknownProtocol,
    WebHandshakeFailed,
    RejectedPath,
    RejectedOrigin,
    WelcomeFailed,
}

impl fmt::Display for AcceptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Handshake(error) => write!(f, "QUIC handshake failed: {error}"),
            Self::UnknownProtocol => f.write_str("unsupported ALPN protocol"),
            Self::WebHandshakeFailed => f.write_str("WebTransport HTTP/3 handshake failed"),
            Self::RejectedPath => f.write_str("WebTransport path rejected with 403"),
            Self::RejectedOrigin => f.write_str("WebTransport origin rejected with 403"),
            Self::WelcomeFailed => f.write_str("failed to send HTTP/3 200 response"),
        }
    }
}

impl std::error::Error for AcceptError {}

struct ServerState {
    config: ServerConfig,
    logged_browsers: AtomicU8,
}

/// Single-port QUIC + WebTransport server.
#[derive(Clone)]
pub struct QuicServer {
    endpoint: quinn::Endpoint,
    state: Arc<ServerState>,
}

impl QuicServer {
    /// Binds a UDP socket on `bind_addr` serving both `config.native_alpn` and `b"h3"`.
    pub fn bind(bind_addr: SocketAddr, config: ServerConfig) -> Result<Self, QuicError> {
        let socket = std::net::UdpSocket::bind(bind_addr)?;
        Self::from_udp_socket(socket, config)
    }

    /// Wraps an already-bound `std::net::UdpSocket`.
    pub fn from_udp_socket(
        socket: std::net::UdpSocket,
        config: ServerConfig,
    ) -> Result<Self, QuicError> {
        let server_config = build_quinn_server_config(&config)?;
        let mut endpoint_config = quinn::EndpointConfig::default();
        if let Some(seed) = config.rng_seed {
            endpoint_config.rng_seed(Some(seed));
        }
        let runtime = quinn::default_runtime().ok_or_else(|| {
            QuicError::Io(io::Error::other("no async runtime available for quinn"))
        })?;
        let endpoint = quinn::Endpoint::new(endpoint_config, Some(server_config), socket, runtime)?;
        Ok(Self {
            endpoint,
            state: Arc::new(ServerState {
                config,
                logged_browsers: AtomicU8::new(0),
            }),
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.endpoint.local_addr()
    }

    pub fn certificate(&self) -> &ServerCertificate {
        &self.state.config.certificate
    }

    pub fn config(&self) -> &ServerConfig {
        &self.state.config
    }

    pub fn endpoint(&self) -> &quinn::Endpoint {
        &self.endpoint
    }

    /// Accepts the next raw incoming QUIC connection before completing the handshake.
    ///
    /// Callers can inspect `incoming.remote_address()` and call `incoming.retry()` when pending
    /// handshakes exceed a threshold before passing `incoming` to [`Self::complete_handshake`].
    pub async fn accept_incoming(&self) -> Option<quinn::Incoming> {
        self.endpoint.accept().await
    }

    /// Completes the QUIC handshake (and HTTP/3 WebTransport upgrade for `b"h3"` peers), validating
    /// path and origin and returning HTTP/3 `403` on rejection. All stages share a single
    /// `handshake_timeout` deadline.
    pub async fn complete_handshake(
        &self,
        incoming: quinn::Incoming,
    ) -> Result<AcceptedPeer, AcceptError> {
        let deadline = h3::deadline_after(self.state.config.handshake_timeout);
        let Ok(conn_res) = tokio::time::timeout_at(deadline, incoming).await else {
            return Err(AcceptError::Handshake(quinn::ConnectionError::TimedOut));
        };
        let conn = conn_res.map_err(AcceptError::Handshake)?;
        let alpn = negotiated_alpn(&conn);
        if alpn.as_deref() == Some(self.state.config.native_alpn.as_slice()) {
            return Ok(AcceptedPeer::Native(Peer::native(conn)));
        }
        if alpn.as_deref() != Some(WEBTRANSPORT_ALPN) {
            conn.close(UNKNOWN_ALPN_CLOSE.into(), b"unknown protocol");
            return Err(AcceptError::UnknownProtocol);
        }

        let Some(asked) = h3::accept_until(conn, deadline).await else {
            return Err(AcceptError::WebHandshakeFailed);
        };

        if !path_matches(&asked.request.path, self.state.config.web_path.as_bytes()) {
            asked.refuse().await;
            return Err(AcceptError::RejectedPath);
        }
        if !origin_allowed(&asked.request.origin, &self.state.config.allowed_origins) {
            asked.refuse().await;
            return Err(AcceptError::RejectedOrigin);
        }

        let request = asked.request.clone();
        let settings = asked.settings.clone();
        let Some(session) = asked.welcome().await else {
            return Err(AcceptError::WelcomeFailed);
        };
        self.log_first_browser_settings(&request, &settings);
        Ok(AcceptedPeer::Web {
            peer: Peer::web(session),
            request,
            settings,
        })
    }

    /// Accepts the next incoming connection and completes its handshake.
    pub async fn accept(&self) -> Option<Result<AcceptedPeer, AcceptError>> {
        let incoming = self.accept_incoming().await?;
        Some(self.complete_handshake(incoming).await)
    }

    fn log_first_browser_settings(&self, request: &PageRequest, settings: &[(u64, u64)]) {
        let kind: BrowserKind = classify_browser(&request.user_agent, settings);
        let bit = kind.bit();
        let previous = self.state.logged_browsers.fetch_or(bit, Ordering::Relaxed);
        if previous & bit == 0 {
            let formatted = format_settings(settings);
            tracing::info!(
                browser = kind.as_str(),
                settings = %formatted,
                "first WebTransport draft settings negotiated for browser kind"
            );
        }
    }
}

fn negotiated_alpn(conn: &quinn::Connection) -> Option<Vec<u8>> {
    conn.handshake_data()
        .and_then(|data| data.downcast::<quinn::crypto::rustls::HandshakeData>().ok())
        .and_then(|data| data.protocol)
}

fn build_quinn_server_config(config: &ServerConfig) -> Result<quinn::ServerConfig, QuicError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(
            config.certificate.chain().to_vec(),
            config.certificate.clone_key(),
        )?;
    tls.alpn_protocols = vec![WEBTRANSPORT_ALPN.to_vec(), config.native_alpn.clone()];
    // Disable 0-RTT early data so state-mutating handshakes cannot be replayed.
    tls.max_early_data_size = 0;

    let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls)?;
    let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    server.transport_config(config.transport.build()?);
    server.migration(config.allow_migration);
    Ok(server)
}

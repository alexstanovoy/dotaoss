//! The WebSocket carrier: one binary message is one DotaOSS frame, exactly the
//! bytes a TCP stream would carry for it.

use std::io::{BufReader, ErrorKind};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

use dotaoss_proto::{LEN_PREFIX, MAX_PAYLOAD_LEN, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_preamble};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use tungstenite::client::IntoClientRequest;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use super::frames::{FrameSink, FrameSource, FrameStream, io_context};
use super::tcp::open_tcp;

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

/// How often a threaded reader looks at its outgoing queue.
const POLL: Duration = Duration::from_millis(1);
/// The same on a connection that has been quiet for [`QUIET`]: a first send
/// after a pause waits this long at most, and an idle connection wakes
/// twenty times less.
const QUIET_POLL: Duration = Duration::from_millis(20);
const QUIET: Duration = Duration::from_millis(200);
/// Frames waiting to go out on a threaded connection at most.
const MAX_OUTGOING: usize = 4096;

/// Which certificates a `wss://` client trusts: the public web roots, or the
/// certificate of a development server.
#[derive(Clone)]
pub struct TlsConfig {
    config: Result<Arc<rustls::ClientConfig>, rustls::Error>,
}

impl TlsConfig {
    /// Trusts the certificates the public web does.
    pub fn webpki() -> TlsConfig {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        TlsConfig {
            config: Self::build_config(roots),
        }
    }

    /// Trusts exactly the certificates in `pem`: a development server's own.
    pub fn trust_pem(pem: &str) -> std::io::Result<TlsConfig> {
        let mut roots = rustls::RootCertStore::empty();
        for cert in CertificateDer::pem_reader_iter(&mut BufReader::new(pem.as_bytes())) {
            let cert = cert.map_err(std::io::Error::other)?;
            roots.add(cert).map_err(std::io::Error::other)?;
        }
        if roots.is_empty() {
            return Err(std::io::Error::other("no certificate in the pem"));
        }
        let config = Self::build_config(roots).map_err(std::io::Error::other)?;
        Ok(TlsConfig { config: Ok(config) })
    }

    fn build_config(
        roots: rustls::RootCertStore,
    ) -> Result<Arc<rustls::ClientConfig>, rustls::Error> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Arc::new(config))
    }
}

/// A WebSocket connection to a server, whole.
pub(crate) struct WsFrames {
    ws: Ws,
    wait: Duration,
    expected_build_id: [u8; 32],
    preamble_ok: bool,
}

impl WsFrames {
    pub fn open(
        url: &str,
        tls: &TlsConfig,
        build_id: [u8; 32],
        connect_timeout: Duration,
        io_timeout: Duration,
    ) -> std::io::Result<Self> {
        let bad_url = || std::io::Error::new(ErrorKind::InvalidInput, format!("bad URL {url}"));
        let request = url.into_client_request().map_err(|_| bad_url())?;
        let uri = request.uri();
        let port = match (uri.port_u16(), uri.scheme_str()) {
            (Some(port), _) => port,
            (None, Some("wss")) => 443,
            (None, Some("ws")) => 80,
            _ => return Err(bad_url()),
        };
        let host = uri.host().ok_or_else(bad_url)?;
        let stream = open_tcp(&format!("{host}:{port}"), connect_timeout, io_timeout)?;
        let stream = match uri.scheme_str() {
            Some("wss") => tls_over(host, tls, stream)?,
            _ => MaybeTlsStream::Plain(stream),
        };
        let max = MAX_PAYLOAD_LEN + LEN_PREFIX;
        let config = WebSocketConfig::default()
            .max_message_size(Some(max))
            .max_frame_size(Some(max));
        let (mut ws, _) = tungstenite::client::client_with_config(request, stream, Some(config))
            .map_err(|error| {
                io_context(
                    &format!("failed to open the WebSocket {url}"),
                    match error {
                        tungstenite::HandshakeError::Failure(error) => ws_error(error),
                        tungstenite::HandshakeError::Interrupted(_) => std::io::Error::new(
                            ErrorKind::TimedOut,
                            "the handshake was interrupted",
                        ),
                    },
                )
            })?;
        ws.write(Message::Binary(
            encode_preamble(WIRE_PREAMBLE_MAGIC, build_id)
                .to_vec()
                .into(),
        ))
        .map_err(|error| io_context("failed to send build preamble", ws_error(error)))?;
        ws.flush()
            .map_err(|error| io_context("failed to flush build preamble", ws_error(error)))?;
        Ok(Self {
            ws,
            wait: Duration::ZERO,
            expected_build_id: build_id,
            preamble_ok: false,
        })
    }
}

/// A TLS client over `stream` to `host` as a URL writes it. Done here and not by tungstenite, which
/// names the server by the URL's host as it stands: an IPv6 address comes in brackets there, which
/// no server name takes, so `wss://[::1]:port` never connected.
fn tls_over(
    host: &str,
    tls: &TlsConfig,
    stream: TcpStream,
) -> std::io::Result<MaybeTlsStream<TcpStream>> {
    let bare = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    let name = ServerName::try_from(bare.to_owned()).map_err(|_| {
        std::io::Error::new(
            ErrorKind::InvalidInput,
            format!("{host} is neither a DNS name nor an IP address"),
        )
    })?;
    let config = tls
        .config
        .as_ref()
        .map(Arc::clone)
        .map_err(|err| std::io::Error::other(err.clone()))?;
    let connection = rustls::ClientConnection::new(config, name).map_err(std::io::Error::other)?;
    Ok(MaybeTlsStream::Rustls(rustls::StreamOwned::new(
        connection, stream,
    )))
}

/// The socket under a connection, to set its timeouts.
fn socket(ws: &Ws) -> Option<&TcpStream> {
    match ws.get_ref() {
        MaybeTlsStream::Plain(stream) => Some(stream),
        MaybeTlsStream::Rustls(stream) => Some(stream.get_ref()),
        _ => None,
    }
}

fn ws_error(error: tungstenite::Error) -> std::io::Error {
    use tungstenite::Error;
    use tungstenite::error::ProtocolError;
    match error {
        Error::Io(error) => error,
        Error::ConnectionClosed | Error::AlreadyClosed => {
            std::io::Error::new(ErrorKind::BrokenPipe, "the connection is closed")
        }
        Error::Protocol(ProtocolError::ResetWithoutClosingHandshake) => std::io::Error::new(
            ErrorKind::ConnectionReset,
            "the connection ended without a closing handshake",
        ),
        Error::Capacity(_) | Error::Utf8(_) | Error::Protocol(_) => {
            std::io::Error::new(ErrorKind::InvalidData, error.to_string())
        }
        other => std::io::Error::other(other.to_string()),
    }
}

/// What one WebSocket read ended with.
enum Read {
    Message(Box<ServerMsg>),
    /// Nothing to hand on yet (a WebSocket-level ping, pong).
    Nothing,
    Closed(Option<u16>),
}

fn read_one(
    ws: &mut Ws,
    expected_build_id: [u8; 32],
    preamble_ok: &mut bool,
) -> std::io::Result<Read> {
    use tungstenite::Error;
    match ws.read() {
        Ok(Message::Binary(bytes)) => {
            if !*preamble_ok {
                crate::client::verify_server_preamble(&bytes, expected_build_id)?;
                *preamble_ok = true;
                return Ok(Read::Nothing);
            }
            crate::client::decode(&bytes).map(|message| Read::Message(Box::new(message)))
        }
        Ok(Message::Close(frame)) => Ok(Read::Closed(frame.map(|frame| frame.code.into()))),
        Err(Error::ConnectionClosed | Error::AlreadyClosed) => Ok(Read::Closed(None)),
        Ok(Message::Text(_)) => Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "the server sent a text message; DotaOSS speaks binary frames only",
        )),
        Ok(_) => Ok(Read::Nothing),
        Err(error) => Err(io_context("failed to read server message", ws_error(error))),
    }
}

fn write_frames(ws: &mut Ws, frames: impl Iterator<Item = Vec<u8>>) -> std::io::Result<()> {
    for frame in frames {
        ws.write(Message::Binary(frame.into())).map_err(ws_error)?;
    }
    ws.flush().map_err(ws_error)
}

impl FrameSource for WsFrames {
    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        loop {
            let started = Instant::now();
            let read = read_one(&mut self.ws, self.expected_build_id, &mut self.preamble_ok);
            self.wait = self.wait.saturating_add(started.elapsed());
            match read? {
                Read::Message(message) => return Ok(Some(*message)),
                Read::Closed(_) => return Ok(None),
                Read::Nothing => {}
            }
        }
    }

    fn take_wait(&mut self) -> Duration {
        std::mem::take(&mut self.wait)
    }
}

impl FrameSink for WsFrames {
    fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
        write_frames(&mut self.ws, frames.iter().cloned())
    }

    fn abort(&mut self) {
        if let Some(stream) = socket(&self.ws)
            && let Err(err) = stream.shutdown(std::net::Shutdown::Both)
            && !matches!(
                err.kind(),
                std::io::ErrorKind::NotConnected
                    | std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::ConnectionReset
            )
        {
            tracing::warn!(error = %err, "WebSocket abort shutdown failed");
        }
    }
}

impl FrameStream for WsFrames {
    /// A WebSocket cannot be read and written from two threads, so the
    /// reading half owns it and writes whatever the sending half queued,
    /// between reads that wait [`POLL`] at most.
    fn split(self: Box<Self>) -> std::io::Result<(Box<dyn FrameSource>, Box<dyn FrameSink>)> {
        let io_timeout = socket(&self.ws)
            .and_then(|stream| stream.read_timeout().ok().flatten())
            .unwrap_or(crate::transport::DEFAULT_IO_TIMEOUT);
        if let Some(stream) = socket(&self.ws) {
            stream.set_read_timeout(Some(POLL))?;
        }
        let (queue, outgoing) = sync_channel(MAX_OUTGOING);
        let (aborted, ended) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let source = WsSource {
            ws: self.ws,
            outgoing,
            aborted: Arc::clone(&aborted),
            ended: Arc::clone(&ended),
            io_timeout,
            active: Instant::now(),
            polling: POLL,
            close_status: None,
            expected_build_id: self.expected_build_id,
            preamble_ok: self.preamble_ok,
        };
        let sink = WsSink {
            queue,
            aborted,
            ended,
        };
        Ok((Box::new(source), Box::new(sink)))
    }
}

struct WsSource {
    ws: Ws,
    outgoing: Receiver<Vec<u8>>,
    aborted: Arc<AtomicBool>,
    /// The server closed the connection cleanly.
    ended: Arc<AtomicBool>,
    /// Silence from the server this long is a dead link.
    io_timeout: Duration,
    /// When a frame last went out or came in.
    active: Instant,
    /// The socket's current read timeout.
    polling: Duration,
    close_status: Option<u16>,
    expected_build_id: [u8; 32],
    preamble_ok: bool,
}

impl WsSource {
    /// Waits long for the socket only while nothing has been going on.
    fn pace(&mut self) -> std::io::Result<()> {
        let wanted = if self.active.elapsed() < QUIET {
            POLL
        } else {
            QUIET_POLL
        };
        if wanted != self.polling
            && let Some(stream) = socket(&self.ws)
        {
            stream.set_read_timeout(Some(wanted))?;
            self.polling = wanted;
        }
        Ok(())
    }
}

impl FrameSource for WsSource {
    fn write_queued(&mut self) -> std::io::Result<()> {
        let queued: Vec<_> = std::iter::from_fn(|| self.outgoing.try_recv().ok()).collect();
        if !queued.is_empty() {
            self.active = Instant::now();
            write_frames(&mut self.ws, queued.into_iter())
                .map_err(|error| io_context("failed to send client message", error))?;
        }
        Ok(())
    }

    fn websocket_close_status(&self) -> Option<u16> {
        self.close_status
    }

    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        let mut heard = Instant::now();
        loop {
            if self.aborted.load(Ordering::Relaxed) {
                return Ok(None);
            }
            self.write_queued()?;
            self.pace()?;
            match read_one(&mut self.ws, self.expected_build_id, &mut self.preamble_ok) {
                Ok(Read::Message(message)) => {
                    self.active = Instant::now();
                    return Ok(Some(*message));
                }
                Ok(Read::Closed(status)) => {
                    self.close_status = status;
                    self.ended.store(true, Ordering::Relaxed);
                    return Ok(None);
                }
                Ok(Read::Nothing) => heard = Instant::now(),
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    if heard.elapsed() >= self.io_timeout {
                        return Err(error);
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }
}

struct WsSink {
    queue: SyncSender<Vec<u8>>,
    aborted: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
}

impl FrameSink for WsSink {
    fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
        for frame in frames {
            match self.queue.try_send(frame.clone()) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) => {
                    return Err(std::io::Error::new(
                        ErrorKind::TimedOut,
                        "the connection is not taking frames",
                    ));
                }
                // As on TCP, what is sent after the server's clean close goes nowhere, unheard.
                Err(TrySendError::Disconnected(_)) if self.ended.load(Ordering::Relaxed) => {}
                Err(TrySendError::Disconnected(_)) => {
                    return Err(std::io::Error::new(
                        ErrorKind::BrokenPipe,
                        "the connection has ended",
                    ));
                }
            }
        }
        Ok(())
    }

    fn abort(&mut self) {
        self.aborted.store(true, Ordering::Relaxed);
    }
}

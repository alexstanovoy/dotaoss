//! The WebSocket listener: TLS (when configured), upgrade, and per-connection read/write tasks
//! all run directly on the server's single `tokio` runtime — zero per-connection OS threads,
//! zero `std::sync::Mutex`, zero `Condvar`.
//!
//! One binary message is one frame, length prefix included. The request's path and `Origin` are
//! not looked at: a seat key authenticates, and no cookie is ever read. Nor is `X-Forwarded-For`,
//! which any peer could forge: behind a reverse proxy every peer counts as the proxy's address in
//! the bounds per source.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::{IpAddr, TcpStream as StdTcpStream};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use dotaoss_proto::{
    LEN_PREFIX, MAX_CLIENT_PAYLOAD_LEN, MAX_PAYLOAD_LEN, PREAMBLE_LEN, PlayerId, PreambleError,
    WIRE_PREAMBLE_MAGIC, check_preamble, encode_preamble,
};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::AbortHandle;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::error::CapacityError;
use tokio_tungstenite::tungstenite::protocol::{
    CloseFrame, WebSocketConfig, frame::coding::CloseCode,
};
use tokio_tungstenite::tungstenite::{Bytes, Error as WsError, Message};

use super::conn::{Receiver, wait_true};
use super::outbox::{Write, Writer};
use crate::server::{
    ACCEPT_RETRY, Allowance, Breach, FrameStream, Group, NetEvent, Outbox, OutboxReader, Parting,
    ReadEnd, SEND_BUFFER_BYTES, SpawnContext,
};
use crate::time::WallClock;

/// How long a peer has to send its first byte (TLS ClientHello or HTTP upgrade request).
const HANDSHAKE_FIRST_BYTE: Duration = Duration::from_secs(2);
/// How long a peer has for its TLS handshake and WebSocket upgrade together.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(10);
/// Give the writer time to send the reason before disconnect handling can
/// discard its connection, even if a game frame is already queued.
const CLOSE_GRACE: Duration = Duration::from_secs(1);
/// Handshakes do not consume the adoption slots used by the TCP listener.
const MAX_HANDSHAKES: usize = 64;
/// Concurrent pre-auth handshakes one IPv4 address or IPv6 /64 may hold.
const MAX_HANDSHAKES_PER_SOURCE: usize = 4;
/// Concurrent pre-auth handshakes one IPv6 /48 may hold.
const MAX_HANDSHAKES_PER_IPV6_48: usize = 16;
/// Control frames (`Ping`, `Pong`, raw `Frame`) a WebSocket peer may send per second
/// before tripping [`Breach::Flood`]; comfortably above the 10 ms heartbeat floor.
const MAX_CONTROL_FRAMES_PER_SEC: NonZeroU32 = NonZeroU32::new(128).expect("nonzero");

/// Bound source tracking even when each upgrade comes from a different IP.
const MAX_LOG_SOURCES: usize = 64;
const PEER_LOG_LINES: u8 = 4;
const LOG_WINDOW: Duration = Duration::from_secs(1);

/// The largest message a client may send: one frame of the largest payload.
const MAX_CLIENT_MESSAGE: usize = LEN_PREFIX + MAX_CLIENT_PAYLOAD_LEN;
/// Bytes read from the socket at once.
const READ_BUFFER: usize = 8 * 1024;
/// Bytes gathered before a write to the socket; every message is flushed
/// anyway.
const WRITE_BUFFER: usize = 64 * 1024;
/// The most held unwritten: what is gathered, plus the largest frame with its
/// message header.
const MAX_WRITE_BUFFER: usize = WRITE_BUFFER + LEN_PREFIX + MAX_PAYLOAD_LEN + 16;

/// TLS of a WebSocket listener: version 1.3 only, no client certificates.
#[derive(Clone)]
pub struct Tls(Arc<rustls::ServerConfig>);

impl Tls {
    /// The certificate chain (leaf first) and the private key in two PEM
    /// files.
    pub fn from_pem_files(cert: &Path, key: &Path) -> io::Result<Tls> {
        let invalid = |path: &Path, error: String| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {error}", path.display()),
            )
        };
        let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert)
            .and_then(Iterator::collect)
            .map_err(|error| invalid(cert, error.to_string()))?;
        if chain.is_empty() {
            return Err(invalid(cert, "no certificate".to_owned()));
        }
        let key_der =
            PrivateKeyDer::from_pem_file(key).map_err(|error| invalid(key, error.to_string()))?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .and_then(|builder| {
                builder
                    .with_no_client_auth()
                    .with_single_cert(chain, key_der)
            })
            .map_err(|error| invalid(cert, error.to_string()))?;
        Ok(Tls(Arc::new(config)))
    }
}

/// A bound WebSocket listener, plain (`ws://`) or over TLS (`wss://`).
pub struct WsListener {
    listener: std::net::TcpListener,
    tls: Option<Tls>,
    #[cfg(test)]
    held_handshakes: Option<std_mpsc::Sender<()>>,
}

impl WsListener {
    /// Speaks TLS on `listener` when given it.
    pub fn new(listener: std::net::TcpListener, tls: Option<Tls>) -> WsListener {
        WsListener {
            listener,
            tls,
            #[cfg(test)]
            held_handshakes: None,
        }
    }

    /// Lets the test observe handshakes waiting for their first byte. The overall deadline
    /// still owns when a stalled handshake is closed.
    #[cfg(test)]
    pub(super) fn hold_handshakes(mut self, started: std_mpsc::Sender<()>) -> Self {
        self.held_handshakes = Some(started);
        self
    }

    /// Converts the bound std listener into a tokio listener on `handle` and prepares the
    /// async WebSocket accept loop to run on that same runtime.
    pub(super) fn into_accept_future(
        self,
        handle: &Handle,
        events: std_mpsc::Sender<NetEvent>,
        pending: super::pending::PendingAdmissions,
    ) -> io::Result<impl Future<Output = ()> + Send + 'static> {
        self.listener.set_nonblocking(true)?;
        let listener = {
            let _entered = handle.enter();
            TcpListener::from_std(self.listener)?
        };
        let tls = self.tls.map(|tls| TlsAcceptor::from(tls.0));
        Ok(accept_all(
            listener,
            tls,
            events,
            pending,
            #[cfg(test)]
            self.held_handshakes,
        ))
    }

    /// Spawns the WebSocket accept loop on `handle`.
    pub(super) fn spawn_on(
        self,
        handle: &Handle,
        events: std_mpsc::Sender<NetEvent>,
        pending: super::pending::PendingAdmissions,
    ) -> io::Result<()> {
        let future = self.into_accept_future(handle, events, pending)?;
        handle.spawn(future);
        Ok(())
    }
}

fn handshake_groups(ip: IpAddr) -> Vec<(Group, usize)> {
    let mut groups = super::groups(ip);
    for (index, (_, bound)) in groups.iter_mut().enumerate() {
        *bound = if index == 0 {
            MAX_HANDSHAKES_PER_SOURCE
        } else {
            MAX_HANDSHAKES_PER_IPV6_48
        };
    }
    groups
}

struct ActiveHandshake {
    id: u64,
    source: Group,
    groups: Vec<Group>,
    abort: Option<AbortHandle>,
}

/// Handshake admission table owned directly by [`accept_all`] (zero locks).
#[derive(Default)]
struct HandshakeTable {
    next_id: u64,
    active: Vec<ActiveHandshake>,
    by_group: HashMap<Group, usize>,
}

impl HandshakeTable {
    fn reserve(&mut self, ip: IpAddr) -> Option<u64> {
        let groups = handshake_groups(ip);
        let source = groups[0].0;
        if groups
            .iter()
            .any(|(group, bound)| self.by_group.get(group).is_some_and(|count| count >= bound))
        {
            return None;
        }
        if self.active.len() >= MAX_HANDSHAKES && !self.evict_for(source) {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let group_keys: Vec<_> = groups.into_iter().map(|(group, _)| group).collect();
        for group in &group_keys {
            *self.by_group.entry(*group).or_insert(0) += 1;
        }
        self.active.push(ActiveHandshake {
            id,
            source,
            groups: group_keys,
            abort: None,
        });
        Some(id)
    }

    fn attach_abort(&mut self, id: u64, abort: AbortHandle) {
        if let Some(entry) = self.active.iter_mut().find(|entry| entry.id == id) {
            entry.abort = Some(abort);
        }
    }

    fn evict_for(&mut self, newcomer: Group) -> bool {
        let victim = self
            .active
            .iter()
            .enumerate()
            .max_by_key(|(_, entry)| {
                let count = self.by_group.get(&entry.source).copied().unwrap_or(0);
                let other = entry.source != newcomer;
                (count, other, std::cmp::Reverse(entry.id))
            })
            .map(|(index, entry)| (index, entry.source));
        let Some((index, source)) = victim else {
            return false;
        };
        if source == newcomer {
            return false;
        }
        let evicted = self.active.swap_remove(index);
        self.decrement(&evicted.groups);
        if let Some(abort) = evicted.abort {
            abort.abort();
        }
        true
    }

    fn decrement(&mut self, groups: &[Group]) {
        for group in groups {
            if let Some(count) = self.by_group.get_mut(group) {
                *count -= 1;
                if *count == 0 {
                    self.by_group.remove(group);
                }
            }
        }
    }

    fn release(&mut self, id: u64) {
        if let Some(index) = self.active.iter().position(|entry| entry.id == id) {
            let entry = self.active.swap_remove(index);
            self.decrement(&entry.groups);
        }
    }
}

struct HandshakeRelease {
    tx: mpsc::UnboundedSender<u64>,
    id: u64,
}

impl Drop for HandshakeRelease {
    fn drop(&mut self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "accept loop may already have exited"
        )]
        let _ = self.tx.send(self.id);
    }
}

/// Accepts every peer as it comes, so that the kernel's backlog never fills, and hands each whose
/// handshake completes in time to the server thread. A peer past its source's share is let go at
/// once; when the global handshake pool is full, the oldest handshake from the busiest source is
/// evicted to make room. A completed handshake takes a separate adoption reservation; stalled
/// upgrades therefore cannot reserve the TCP listener's room.
async fn accept_all(
    listener: TcpListener,
    tls: Option<TlsAcceptor>,
    events: std_mpsc::Sender<NetEvent>,
    pending: super::pending::PendingAdmissions,
    #[cfg(test)] held_handshakes: Option<std_mpsc::Sender<()>>,
) {
    let mut handshakes = HandshakeTable::default();
    let (release_tx, mut release_rx) = mpsc::unbounded_channel::<u64>();
    let (log_tx, mut log_rx) = mpsc::unbounded_channel::<LogEvent>();
    let mut log_window = LogWindow::default();
    let server_gone = Arc::new(AtomicBool::new(false));
    let mut log_tick =
        tokio::time::interval_at(tokio::time::Instant::now() + LOG_WINDOW, LOG_WINDOW);
    log_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    while !server_gone.load(Ordering::Relaxed) {
        tokio::select! {
            biased;
            Some(id) = release_rx.recv() => {
                handshakes.release(id);
            }
            Some(event) = log_rx.recv() => {
                log_window.record_event(&event);
            }
            _ = log_tick.tick() => {
                log_window.report_suppressed(|line| tracing::warn!("{line}"));
            }
            accepted = listener.accept() => {
                while let Ok(id) = release_rx.try_recv() {
                    handshakes.release(id);
                }
                let (tcp, peer) = match accepted {
                    Ok(accepted) => accepted,
                    Err(_) => {
                        tokio::time::sleep(ACCEPT_RETRY).await;
                        continue;
                    }
                };
                let Some(handshake_id) = handshakes.reserve(peer.ip()) else {
                    continue;
                };
                let guard = HandshakeRelease {
                    tx: release_tx.clone(),
                    id: handshake_id,
                };
                let (tls, events, server_gone) =
                    (tls.clone(), events.clone(), Arc::clone(&server_gone));
                let pending = pending.clone();
                let logs = log_tx.clone();
                #[cfg(test)]
                let held_handshakes = held_handshakes.clone();
                let task = tokio::spawn(async move {
                    let opened = open_timed(
                        tcp,
                        tls,
                        logs,
                        #[cfg(test)]
                        held_handshakes,
                    )
                    .await;
                    drop(guard);
                    if let Ok(stream) = opened
                        && let Some(admitted) = pending.admit(Some(peer.ip()), stream).await
                        && events.send(NetEvent::Connected(admitted)).is_err()
                    {
                        server_gone.store(true, Ordering::Relaxed);
                    }
                });
                handshakes.attach_abort(handshake_id, task.abort_handle());
            }
        }
    }
}

async fn wait_first_byte(tcp: &TcpStream) -> io::Result<()> {
    let mut byte = [0u8; 1];
    if tcp.peek(&mut byte).await? == 0 {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(())
}

async fn open_timed(
    tcp: TcpStream,
    tls: Option<TlsAcceptor>,
    logs: mpsc::UnboundedSender<LogEvent>,
    #[cfg(test)] held: Option<std_mpsc::Sender<()>>,
) -> io::Result<Box<dyn FrameStream>> {
    tokio::time::timeout(HANDSHAKE_DEADLINE, async {
        #[cfg(test)]
        if let Some(started) = held {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "test hook observer may have timed out and dropped its receiver"
            )]
            let _ = started.send(());
            return open(tcp, tls, logs).await;
        }
        tokio::time::timeout(HANDSHAKE_FIRST_BYTE, wait_first_byte(&tcp))
            .await
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::TimedOut,
                    "WebSocket handshake first-byte deadline",
                )
            })??;
        open(tcp, tls, logs).await
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "WebSocket handshake deadline"))?
}

/// The TLS handshake when there is TLS, then the WebSocket upgrade.
async fn open(
    tcp: TcpStream,
    tls: Option<TlsAcceptor>,
    logs: mpsc::UnboundedSender<LogEvent>,
) -> io::Result<Box<dyn FrameStream>> {
    // Either failure only costs latency, as on the TCP port.
    if let Err(err) = tcp.set_nodelay(true) {
        tracing::warn!(error = %err, "WebSocket set_nodelay(true) failed");
    }
    let socket = {
        let socket = socket2::SockRef::from(&tcp);
        if let Err(err) = socket.set_send_buffer_size(SEND_BUFFER_BYTES) {
            tracing::warn!(
                error = %err,
                bytes = SEND_BUFFER_BYTES,
                "WebSocket set_send_buffer_size failed"
            );
        }
        StdTcpStream::from(socket.try_clone()?)
    };
    match tls {
        None => upgrade(tcp, socket, logs).await,
        Some(tls) => upgrade(tls.accept(tcp).await?, socket, logs).await,
    }
}

async fn upgrade<S>(
    stream: S,
    socket: StdTcpStream,
    logs: mpsc::UnboundedSender<LogEvent>,
) -> io::Result<Box<dyn FrameStream>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let config = WebSocketConfig::default()
        .read_buffer_size(READ_BUFFER)
        .write_buffer_size(WRITE_BUFFER)
        .max_write_buffer_size(MAX_WRITE_BUFFER)
        .max_message_size(Some(MAX_CLIENT_MESSAGE))
        .max_frame_size(Some(MAX_CLIENT_MESSAGE));
    let ws = tokio_tungstenite::accept_async_with_config(stream, Some(config))
        .await
        .map_err(io::Error::other)?;
    Ok(Box::new(WsStream { ws, socket, logs }))
}

/// An upgraded connection, not yet read from.
struct WsStream<S> {
    ws: WebSocketStream<S>,
    /// Underlying TCP socket handle kept solely for setting `SO_LINGER = 0` on hard abort.
    socket: StdTcpStream,
    logs: mpsc::UnboundedSender<LogEvent>,
}

impl<S> FrameStream for WsStream<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn peer(&self) -> Option<IpAddr> {
        self.socket.peer_addr().ok().map(|addr| addr.ip())
    }

    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let Self { ws, socket, logs } = *self;
        let SpawnContext {
            runtime,
            events,
            receiver,
            outbox,
            hello,
            abort_rx,
            idle_timeout,
            build_id,
        } = ctx;
        let log = Arc::new(SocketLog::new(
            receiver.id,
            socket.peer_addr().ok().map(|peer| peer.ip()),
            logs,
        ));
        let (sink, stream) = ws.split();
        let (shut_read_tx, shut_read_rx) = watch::channel(false);

        let writer_hello = Arc::clone(&hello);
        let writer_abort = abort_rx.clone();
        let writer_log = Arc::clone(&log);
        runtime.spawn(async move {
            let _held = writer_hello;
            ws_write_task(
                sink,
                outbox,
                build_id,
                idle_timeout,
                socket,
                writer_abort,
                shut_read_tx,
                writer_log,
            )
            .await;
        });

        runtime.spawn(async move {
            let _held = hello;
            ws_read_task(
                stream,
                events,
                receiver,
                build_id,
                idle_timeout,
                abort_rx,
                shut_read_rx,
                log,
            )
            .await;
        });
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum LogEnd {
    Peer,
    Failure,
}

struct LogEvent {
    id: PlayerId,
    source: Option<IpAddr>,
    end: LogEnd,
    first_failure: bool,
    reason: String,
}

#[derive(Default)]
struct LogWindow {
    from_peer: HashMap<Option<IpAddr>, u8>,
    suppressed: u64,
}

impl LogWindow {
    fn admit_peer_end(&mut self, source: Option<IpAddr>) -> bool {
        if self.from_peer.len() >= MAX_LOG_SOURCES && !self.from_peer.contains_key(&source) {
            return false;
        }
        let used = self.from_peer.entry(source).or_default();
        if *used >= PEER_LOG_LINES {
            return false;
        }
        *used += 1;
        true
    }

    fn emit_end(
        &mut self,
        id: PlayerId,
        source: Option<IpAddr>,
        end: LogEnd,
        first_failure: bool,
        reason: std::fmt::Arguments<'_>,
        emit: impl FnOnce(std::fmt::Arguments<'_>),
    ) {
        let allowed = first_failure
            || if matches!(end, LogEnd::Peer) && self.admit_peer_end(source) {
                true
            } else {
                self.suppressed = self.suppressed.saturating_add(1);
                false
            };
        if allowed {
            emit(format_args!(
                "dotaoss_server: game WebSocket connection {} {reason}",
                id.0
            ));
        }
    }

    fn record_event(&mut self, event: &LogEvent) {
        self.emit_end(
            event.id,
            event.source,
            event.end,
            event.first_failure,
            format_args!("{}", event.reason),
            |line| match event.end {
                LogEnd::Failure => tracing::warn!("{line}"),
                LogEnd::Peer => tracing::debug!("{line}"),
            },
        );
    }

    fn report_suppressed(&mut self, emit: impl FnOnce(std::fmt::Arguments<'_>)) {
        self.from_peer.clear();
        let suppressed = std::mem::take(&mut self.suppressed);
        if suppressed != 0 {
            emit(format_args!(
                "dotaoss_server: suppressed {suppressed} game WebSocket transport log lines"
            ));
        }
    }
}

struct SocketLog {
    id: PlayerId,
    source: Option<IpAddr>,
    tx: mpsc::UnboundedSender<LogEvent>,
    failure_reported: AtomicBool,
}

impl SocketLog {
    fn new(id: PlayerId, source: Option<IpAddr>, tx: mpsc::UnboundedSender<LogEvent>) -> Self {
        Self {
            id,
            source,
            tx,
            failure_reported: AtomicBool::new(false),
        }
    }

    fn ended(&self, end: LogEnd, reason: std::fmt::Arguments<'_>) {
        // Read and write can both fail as a connection dies. Its first
        // server-side diagnosis has its own slot, even on a noisy shared IP.
        let first_failure = match end {
            LogEnd::Failure => !self.failure_reported.swap(true, Ordering::Relaxed),
            LogEnd::Peer => false,
        };
        #[expect(
            clippy::let_underscore_must_use,
            reason = "log coordinator exits during listener shutdown"
        )]
        let _ = self.tx.send(LogEvent {
            id: self.id,
            source: self.source,
            end,
            first_failure,
            reason: reason.to_string(),
        });
    }
}

fn ws_message_drain_bytes(msg: &Message) -> usize {
    let raw = match msg {
        Message::Binary(b) => b.len(),
        Message::Text(t) => t.len(),
        Message::Ping(b) | Message::Pong(b) => b.len(),
        Message::Close(_) | Message::Frame(_) => 0,
    };
    // Charge at least 64 bytes per message so zero-length frames cannot loop indefinitely.
    raw.max(64)
}

async fn drain_ws_after_let_go<S>(
    stream: &mut SplitStream<WebSocketStream<S>>,
    mut drained: usize,
    idle_timeout: Option<Duration>,
    shut_read: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    while drained <= super::conn::MAX_LET_GO_DRAIN_BYTES {
        if *abort_rx.borrow() || *shut_read.borrow() {
            return;
        }
        let has_timeout = idle_timeout.is_some();
        let timeout = tokio::time::sleep(idle_timeout.unwrap_or(Duration::ZERO));
        tokio::pin!(timeout);
        let next = tokio::select! {
            biased;
            _ = wait_true(shut_read) => return,
            _ = wait_true(abort_rx) => return,
            next = stream.next() => next,
            _ = &mut timeout, if has_timeout => return,
        };
        match next {
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
            Some(Ok(msg)) => {
                drained = drained.saturating_add(ws_message_drain_bytes(&msg));
            }
        }
    }
}

/// Reads messages directly into [`Receiver`] until the peer is gone, breaks the protocol, or
/// stays silent past `idle_timeout`.
#[expect(
    clippy::too_many_arguments,
    reason = "async task owns all per-connection halves directly without a wrapper mutex"
)]
async fn ws_read_task<S>(
    mut stream: SplitStream<WebSocketStream<S>>,
    events: std_mpsc::Sender<NetEvent>,
    mut receiver: Receiver,
    expected_build_id: [u8; 32],
    idle_timeout: Option<Duration>,
    mut abort_rx: watch::Receiver<bool>,
    mut shut_read: watch::Receiver<bool>,
    log: Arc<SocketLog>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut control_allowance = Allowance::new(
        MAX_CONTROL_FRAMES_PER_SEC,
        Arc::new(AtomicU32::new(0)),
        WallClock::now(),
    );
    let mut preamble_seen = false;
    let mut listening = true;

    let end = loop {
        if *abort_rx.borrow() || *shut_read.borrow() {
            break ReadEnd::Gone;
        }
        if !listening || receiver.budget.is_closed() {
            drain_ws_after_let_go(&mut stream, 0, idle_timeout, &mut shut_read, &mut abort_rx)
                .await;
            break ReadEnd::Gone;
        }
        let has_timeout = idle_timeout.is_some();
        let timeout = tokio::time::sleep(idle_timeout.unwrap_or(Duration::ZERO));
        tokio::pin!(timeout);
        let next = tokio::select! {
            biased;
            _ = wait_true(&mut shut_read) => break ReadEnd::Gone,
            _ = wait_true(&mut abort_rx) => break ReadEnd::Gone,
            next = stream.next() => next,
            _ = &mut timeout, if has_timeout => {
                log.ended(
                    LogEnd::Failure,
                    format_args!("closed after {idle_timeout:?} without inbound traffic"),
                );
                announce_idle(&receiver.outbox).await;
                break ReadEnd::Gone;
            }
        };
        if !listening || receiver.budget.is_closed() {
            let first = match next {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break ReadEnd::Gone,
                Some(Ok(ref msg)) => ws_message_drain_bytes(msg),
            };
            drain_ws_after_let_go(
                &mut stream,
                first,
                idle_timeout,
                &mut shut_read,
                &mut abort_rx,
            )
            .await;
            break ReadEnd::Gone;
        }
        let frame = match frame_of(next, &log, !preamble_seen) {
            Ok(None) => {
                if control_allowance.take(WallClock::now()) {
                    continue;
                }
                break ReadEnd::Breach(Breach::Flood);
            }
            Ok(Some(frame)) => frame,
            Err(end) => break end,
        };
        if !preamble_seen {
            let Ok(raw) = <[u8; PREAMBLE_LEN]>::try_from(frame.as_slice()) else {
                break ReadEnd::Breach(Breach::Unframed);
            };
            match check_preamble(&raw, WIRE_PREAMBLE_MAGIC, expected_build_id) {
                Ok(()) => {
                    preamble_seen = true;
                    continue;
                }
                Err(PreambleError::BuildMismatch { theirs, .. }) => {
                    break ReadEnd::Breach(Breach::BuildMismatch { theirs });
                }
                Err(PreambleError::BadMagic(_)) => {
                    break ReadEnd::Breach(Breach::Unframed);
                }
            }
        }
        match receiver
            .on_frame_async(&frame, WallClock::now, |event| events.send(event).is_ok())
            .await
        {
            Ok(active) => listening = active,
            Err(end) => break end,
        }
    };
    #[expect(
        clippy::let_underscore_must_use,
        reason = "server event loop may already have exited and dropped its receiver"
    )]
    let _ = events.send(receiver.end(end));
}

/// Tells the writer that the peer went idle and waits briefly until the close reason is flushed,
/// so the disconnect that follows cannot discard it.
async fn announce_idle(outbox: &Outbox) {
    let (sent, received) = oneshot::channel();
    if outbox.notify_ws_idle(sent) {
        let _ = within(Some(CLOSE_GRACE), received).await;
    }
}

/// What one WebSocket read brings: a frame, nothing (a control message answered by tungstenite),
/// or the end.
fn frame_of(
    next: Option<Result<Message, WsError>>,
    log: &SocketLog,
    expect_preamble: bool,
) -> Result<Option<Vec<u8>>, ReadEnd> {
    let message = match next {
        Some(Ok(message)) => message,
        Some(Err(WsError::Capacity(CapacityError::MessageTooLong { size, .. }))) => {
            return Err(ReadEnd::Breach(Breach::Oversized { len: size }));
        }
        Some(Err(error)) => {
            log.ended(LogEnd::Peer, format_args!("read failed: {error}"));
            return Err(ReadEnd::Gone);
        }
        None => {
            log.ended(LogEnd::Peer, format_args!("ended without a close frame"));
            return Err(ReadEnd::Gone);
        }
    };
    match message {
        Message::Binary(bytes) if expect_preamble => {
            if bytes.len() == PREAMBLE_LEN {
                Ok(Some(Vec::from(bytes)))
            } else {
                Err(ReadEnd::Breach(Breach::Unframed))
            }
        }
        Message::Binary(bytes) => whole_frame(bytes)
            .map(Some)
            .ok_or(ReadEnd::Breach(Breach::Unframed)),
        Message::Text(_) => Err(ReadEnd::Breach(Breach::Unframed)),
        Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => Ok(None),
        Message::Close(frame) => {
            let code = frame.as_ref().map(|frame| u16::from(frame.code));
            log.ended(
                LogEnd::Peer,
                format_args!("closed by its peer, status {code:?}"),
            );
            Err(ReadEnd::Gone)
        }
    }
}

/// A binary message as a frame, when its length prefix announces exactly the rest of it.
fn whole_frame(bytes: Bytes) -> Option<Vec<u8>> {
    crate::frame::payload::<MAX_CLIENT_PAYLOAD_LEN>(&bytes).ok()?;
    Some(Vec::from(bytes))
}

/// Drives outbound framing, deflate, pings, WebSocket control heartbeats, idle close (`4001`),
/// graceful close flushing, and linger directly from [`OutboxReader`].
#[expect(
    clippy::too_many_arguments,
    reason = "async task owns all per-connection halves directly without a wrapper mutex"
)]
async fn ws_write_task<S>(
    mut sink: SplitSink<WebSocketStream<S>, Message>,
    mut outbox: OutboxReader,
    build_id: [u8; 32],
    idle_timeout: Option<Duration>,
    socket: StdTcpStream,
    mut abort_rx: watch::Receiver<bool>,
    shut_read_tx: watch::Sender<bool>,
    log: Arc<SocketLog>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut rx_open = true;
    let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id);
    if !send_ws_guarded(
        &mut sink,
        Message::Binary(Bytes::copy_from_slice(&preamble)),
        idle_timeout,
        &mut outbox,
        &mut abort_rx,
        &mut rx_open,
        &log,
    )
    .await
    {
        finish_ws_write_abort(&socket, &outbox, &abort_rx, &shut_read_tx);
        return;
    }

    let heartbeat_period = idle_timeout.map(|timeout| (timeout / 3).max(Duration::from_millis(10)));
    let mut heartbeat_due = heartbeat_period.map(|period| WallClock::now() + period);
    let mut writer = Writer::new(WallClock::now());

    loop {
        outbox.drain();
        if let Some(sent) = outbox.take_ws_idle() {
            let close = Message::Close(Some(CloseFrame {
                code: CloseCode::from(dotaoss_proto::WEBSOCKET_IDLE_CLOSE),
                reason: "game transport idle".into(),
            }));
            let _ = within(Some(CLOSE_GRACE), sink.send(close)).await;
            #[expect(
                clippy::let_underscore_must_use,
                reason = "idle close caller may have stopped waiting for confirmation"
            )]
            let _ = sent.send(());
            break;
        }
        if *abort_rx.borrow() {
            outbox.set_aborted();
            break;
        }
        if let (Some(period), Some(due)) = (heartbeat_period, heartbeat_due)
            && WallClock::now() >= due
        {
            if !send_ws_guarded(
                &mut sink,
                Message::Ping(Bytes::new()),
                idle_timeout,
                &mut outbox,
                &mut abort_rx,
                &mut rx_open,
                &log,
            )
            .await
            {
                break;
            }
            heartbeat_due = Some(WallClock::now() + period);
        }
        match writer.poll(&mut outbox, WallClock::now()) {
            Write::Bytes(bytes) => {
                let mut rest = Bytes::from(bytes);
                let mut ok = true;
                while !rest.is_empty() {
                    let Ok(len) = frame_len(&rest) else {
                        outbox.set_aborted();
                        ok = false;
                        break;
                    };
                    let frame = rest.split_to(len);
                    if !send_ws_guarded(
                        &mut sink,
                        Message::Binary(frame),
                        idle_timeout,
                        &mut outbox,
                        &mut abort_rx,
                        &mut rx_open,
                        &log,
                    )
                    .await
                    {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    break;
                }
            }
            Write::Wait => {
                let now = WallClock::now();
                let wake_at = match heartbeat_due {
                    Some(due) => writer.ping_due.min(due),
                    None => writer.ping_due,
                };
                let left = wake_at.saturating_duration_since(now);
                tokio::select! {
                    biased;
                    _ = wait_true(&mut abort_rx) => {
                        outbox.set_aborted();
                        break;
                    }
                    cmd = outbox.recv_cmd(), if rx_open => {
                        match cmd {
                            Some(cmd) => outbox.apply(cmd),
                            None => rx_open = false,
                        }
                    }
                    _ = tokio::time::sleep(left) => {}
                }
            }
            Write::HangUp(parting) => {
                let _ = within(idle_timeout.or(Some(CLOSE_GRACE)), sink.close()).await;
                outbox.mark_sent();
                if parting == Parting::MatchOver {
                    return;
                }
                outbox.linger_async(&mut abort_rx).await;
                break;
            }
            Write::Abort => break,
        }
    }
    finish_ws_write_abort(&socket, &outbox, &abort_rx, &shut_read_tx);
}

fn finish_ws_write_abort(
    socket: &StdTcpStream,
    outbox: &OutboxReader,
    abort_rx: &watch::Receiver<bool>,
    shut_read_tx: &watch::Sender<bool>,
) {
    if (outbox.is_aborted() || *abort_rx.borrow())
        && let Err(err) = socket2::SockRef::from(socket).set_linger(Some(Duration::ZERO))
        && !matches!(
            err.kind(),
            io::ErrorKind::NotConnected | io::ErrorKind::InvalidInput
        )
    {
        tracing::warn!(error = %err, "WebSocket set_linger(0) failed during abort");
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "reader task may already have exited"
    )]
    let _ = shut_read_tx.send(true);
}

async fn send_ws_guarded<S>(
    sink: &mut SplitSink<WebSocketStream<S>, Message>,
    message: Message,
    deadline: Option<Duration>,
    outbox: &mut OutboxReader,
    abort_rx: &mut watch::Receiver<bool>,
    rx_open: &mut bool,
    log: &SocketLog,
) -> bool
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if *abort_rx.borrow() || outbox.is_aborted() {
        outbox.set_aborted();
        return false;
    }
    let has_deadline = deadline.is_some();
    let timeout = tokio::time::sleep(deadline.unwrap_or(Duration::ZERO));
    tokio::pin!(timeout);
    let send_fut = sink.send(message);
    tokio::pin!(send_fut);
    loop {
        tokio::select! {
            biased;
            _ = wait_true(abort_rx) => {
                outbox.set_aborted();
                return false;
            }
            cmd = outbox.recv_cmd(), if *rx_open => {
                match cmd {
                    Some(cmd) => {
                        outbox.apply(cmd);
                        if outbox.is_aborted() {
                            return false;
                        }
                    }
                    None => *rx_open = false,
                }
            }
            res = &mut send_fut => {
                match res {
                    Ok(()) => return true,
                    Err(error) => {
                        log.ended(LogEnd::Failure, format_args!("write failed: {error}"));
                        outbox.set_aborted();
                        return false;
                    }
                }
            }
            _ = &mut timeout, if has_deadline => {
                log.ended(
                    LogEnd::Failure,
                    format_args!("write timed out after {deadline:?}"),
                );
                outbox.set_aborted();
                return false;
            }
        }
    }
}

/// `future`, given at most `limit`; nothing when it ran out.
async fn within<F: Future>(limit: Option<Duration>, future: F) -> Option<F::Output> {
    match limit {
        None => Some(future.await),
        Some(limit) => tokio::time::timeout(limit, future).await.ok(),
    }
}

/// The length of the frame at the front of `frames`, which the server encoded whole.
fn frame_len(frames: &[u8]) -> io::Result<usize> {
    let Some(prefix) = frames.first_chunk::<LEN_PREFIX>() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "outbound frame is shorter than length prefix",
        ));
    };
    let len = LEN_PREFIX + u32::from_le_bytes(*prefix) as usize;
    if len > frames.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "outbound frame length exceeds buffer",
        ));
    }
    Ok(len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        AdmissionDeadlines, Connection, DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE, InboundBudget,
        Linger, LiveConnections, Terms,
    };

    #[test]
    fn noisy_websocket_closes_do_not_hide_another_connections_idle_reason() {
        let mut window = LogWindow::default();
        let source = Some(IpAddr::from([127, 0, 0, 1]));
        let mut noise = 0;
        for id in 1..=16 {
            window.emit_end(
                PlayerId(id),
                source,
                LogEnd::Peer,
                false,
                format_args!("closed by its peer"),
                |_| noise += 1,
            );
        }
        assert_eq!(noise, usize::from(PEER_LOG_LINES));

        // The player shares an IP with the peer churning through connections.
        let mut lines = Vec::new();
        window.emit_end(
            PlayerId(17),
            source,
            LogEnd::Failure,
            true,
            format_args!("closed after going idle"),
            |line| lines.push(line.to_string()),
        );
        window.emit_end(
            PlayerId(17),
            source,
            LogEnd::Failure,
            false,
            format_args!("write also failed"),
            |line| lines.push(line.to_string()),
        );
        assert_eq!(
            lines,
            ["dotaoss_server: game WebSocket connection 17 closed after going idle"]
        );

        window.emit_end(
            PlayerId(18),
            Some(IpAddr::from([127, 0, 0, 2])),
            LogEnd::Peer,
            false,
            format_args!("closed by its peer"),
            |line| lines.push(line.to_string()),
        );
        assert_eq!(
            lines.last().unwrap(),
            "dotaoss_server: game WebSocket connection 18 closed by its peer"
        );

        let mut summary = None;
        window.report_suppressed(|line| summary = Some(line.to_string()));
        let suppressed = 16 - PEER_LOG_LINES + 1;
        assert_eq!(
            summary.unwrap(),
            format!("dotaoss_server: suppressed {suppressed} game WebSocket transport log lines")
        );
    }

    #[test]
    fn websocket_log_window_reports_suppression_and_bounds_source_tracking() {
        let mut window = LogWindow::default();
        for index in 0..MAX_LOG_SOURCES {
            assert!(window.admit_peer_end(Some(IpAddr::from([
                127,
                0,
                0,
                u8::try_from(index).unwrap()
            ]))));
        }
        window.emit_end(
            PlayerId(100),
            Some(IpAddr::from([127, 0, 0, 255])),
            LogEnd::Peer,
            false,
            format_args!("closed by its peer"),
            |_| panic!("source table is full"),
        );
        assert_eq!(window.from_peer.len(), MAX_LOG_SOURCES);

        let mut summaries = Vec::new();
        window.report_suppressed(|line| summaries.push(line.to_string()));
        window.report_suppressed(|line| summaries.push(line.to_string()));
        assert_eq!(
            summaries,
            ["dotaoss_server: suppressed 1 game WebSocket transport log lines"]
        );

        let mut allowed = false;
        window.emit_end(
            PlayerId(100),
            Some(IpAddr::from([127, 0, 0, 255])),
            LogEnd::Peer,
            false,
            format_args!("closed by its peer"),
            |_| allowed = true,
        );
        assert!(allowed, "the new window admits the source");
    }

    #[test]
    fn a_websocket_writer_ends_after_the_socket_is_aborted_without_an_idle_timer() {
        use tokio_tungstenite::tungstenite::client;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let peer = std::thread::spawn(move || {
            let socket = StdTcpStream::connect(address).expect("socket");
            client(format!("ws://{address}"), socket)
                .expect("upgrade")
                .0
        });
        let (socket, _) = listener.accept().expect("connected");
        socket.set_nonblocking(true).expect("asynchronous socket");
        let deadlines = AdmissionDeadlines::start().expect("runtime");
        let (handle, _) = deadlines.runtime_handle().expect("handle");
        let (log_tx, _log_rx) = mpsc::unbounded_channel();
        let (stream_tx, stream_rx) = std_mpsc::channel();
        handle.spawn(async move {
            let tcp =
                TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
            let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
            stream_tx
                .send(Box::new(WsStream {
                    ws,
                    socket,
                    logs: log_tx,
                }) as Box<dyn FrameStream>)
                .expect("send ws stream");
        });
        let ws_stream = stream_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("upgraded ws stream");
        let peer = peer.join().expect("upgraded peer");
        let (tx, rx) = std_mpsc::channel();
        let live = LiveConnections::default();
        let inbound = InboundBudget::default();
        let tick = Arc::new(AtomicU32::new(0));
        let terms = Terms {
            events: &tx,
            inbound: &inbound,
            idle_timeout: None,
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &tick,
            live: &live,
            linger: &Linger::SERVED,
            build_id: crate::test_config().build_id,
        };
        let conn = Connection::spawn(PlayerId(1), ws_stream, &terms, &deadlines, HELLO_DEADLINE)
            .expect("spawn");
        conn.abort();
        let event = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("disconnect event");
        assert!(matches!(event, NetEvent::Disconnected(PlayerId(1))));
        while live.count() > 0 {
            std::thread::yield_now();
        }
        drop(peer);
    }

    #[test]
    fn excessive_websocket_ping_flood_trips_flood_breach() {
        use tokio_tungstenite::tungstenite::client;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let (done_tx, done_rx) = std_mpsc::channel();
        let peer = std::thread::spawn(move || {
            let socket = StdTcpStream::connect(address).expect("socket");
            let (mut ws, _) = client(format!("ws://{address}"), socket).expect("upgrade");
            for _ in 0..512 {
                if ws.send(Message::Ping(Bytes::new())).is_err() {
                    break;
                }
            }
            // Keep the socket open until the server reports the Flood breach so automatic Pong
            // writes do not fail with BrokenPipe before the ping burst is read.
            done_rx.recv().expect("test signals peer teardown");
            drop(ws);
        });
        let (socket, _) = listener.accept().expect("connected");
        socket.set_nonblocking(true).expect("asynchronous socket");
        let deadlines = AdmissionDeadlines::start().expect("runtime");
        let (handle, _) = deadlines.runtime_handle().expect("handle");
        let (log_tx, _log_rx) = mpsc::unbounded_channel();
        let (stream_tx, stream_rx) = std_mpsc::channel();
        handle.spawn(async move {
            let tcp =
                TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
            let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
            stream_tx
                .send(Box::new(WsStream {
                    ws,
                    socket,
                    logs: log_tx,
                }) as Box<dyn FrameStream>)
                .expect("send ws stream");
        });
        let ws_stream = stream_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("upgraded ws stream");
        let (tx, rx) = std_mpsc::channel();
        let live = LiveConnections::default();
        let inbound = InboundBudget::default();
        let tick = Arc::new(AtomicU32::new(0));
        let terms = Terms {
            events: &tx,
            inbound: &inbound,
            idle_timeout: None,
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &tick,
            live: &live,
            linger: &Linger::SERVED,
            build_id: crate::test_config().build_id,
        };
        let conn = Connection::spawn(PlayerId(1), ws_stream, &terms, &deadlines, HELLO_DEADLINE)
            .expect("spawn");
        let event = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("breach event");
        done_tx.send(()).expect("peer thread still waiting");
        peer.join().expect("peer finished");
        conn.abort();
        assert!(matches!(
            event,
            NetEvent::Breached(PlayerId(1), Breach::Flood)
        ));
    }
}

/// Keep exact test path `server::ws::ws_hang_up_flushes_match_over_before_returning`
/// referenced by `tools/test_groups.toml` (`server_transport` release-profile check).
#[cfg(test)]
#[test]
fn ws_hang_up_flushes_match_over_before_returning() {
    use crate::server::{
        AdmissionDeadlines, Connection, DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE, InboundBudget,
        Linger, LiveConnections, Terms,
    };
    use dotaoss_proto::{MatchStats, ServerMsg, Team, decode_payload};
    use tokio_tungstenite::tungstenite::client;

    let build_id = [0x42u8; 32];
    let expected_preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id);
    let match_over = ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats: MatchStats {
            duration: dotaoss_proto::Ticks::new(900),
            slots: Vec::new(),
            leaves: Vec::new(),
        },
    };

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let address = listener.local_addr().expect("address");
    let peer = std::thread::spawn(move || {
        let socket = StdTcpStream::connect(address).expect("socket");
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        let (mut ws, _) = client(format!("ws://{address}"), socket).expect("upgrade");
        let first = ws.read().expect("read preamble binary message");
        let second = ws.read().expect("read MatchOver binary message");
        let third = ws.read();
        (first, second, third)
    });

    let (socket, _) = listener.accept().expect("connected");
    socket.set_nonblocking(true).expect("asynchronous socket");
    let deadlines = AdmissionDeadlines::start().expect("runtime");
    let (handle, _) = deadlines.runtime_handle().expect("handle");
    let (log_tx, _log_rx) = mpsc::unbounded_channel();
    let (stream_tx, stream_rx) = std_mpsc::channel();
    handle.spawn(async move {
        let tcp = TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
        let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
        stream_tx
            .send(Box::new(WsStream {
                ws,
                socket,
                logs: log_tx,
            }) as Box<dyn FrameStream>)
            .expect("send ws stream");
    });
    let ws_stream = stream_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("upgraded ws stream");

    let (tx, _rx) = std_mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: None,
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id,
    };
    let conn = Connection::spawn(PlayerId(1), ws_stream, &terms, &deadlines, HELLO_DEADLINE)
        .expect("spawn");
    conn.send(&match_over);
    // Must block until the async WS writer flushes MatchOver and Close even when
    // compiled with `--release` (`debug_assertions = false`).
    conn.close_and_wait();
    // Drop the runtime immediately after `close_and_wait` returns: if `close_and_wait` did not
    // wait for the writer task to finish flushing, dropping the runtime would race and lose
    // MatchOver/Close.
    drop(conn);
    drop(deadlines);

    let (first, second, third) = peer.join().expect("peer receives frames");
    assert_eq!(
        first,
        Message::Binary(Bytes::copy_from_slice(&expected_preamble))
    );
    let Message::Binary(payload) = second else {
        panic!("expected binary MatchOver frame, got {second:?}");
    };
    let decoded: ServerMsg =
        decode_payload(&payload[LEN_PREFIX..]).expect("decode MatchOver payload");
    assert_eq!(decoded, match_over);
    assert!(
        matches!(
            third,
            Ok(Message::Close(_)) | Err(tokio_tungstenite::tungstenite::Error::ConnectionClosed)
        ),
        "expected clean WebSocket Close after MatchOver, got {third:?}"
    );
}

#[cfg(test)]
#[test]
fn permanently_backlogged_ws_peer_still_receives_control_pings() {
    use crate::server::{
        AdmissionDeadlines, Connection, DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE, InboundBudget,
        Linger, LiveConnections, Terms,
    };
    use dotaoss_proto::ServerMsg;
    use tokio_tungstenite::tungstenite::client;

    let build_id = [0x43u8; 32];
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let address = listener.local_addr().expect("address");
    let (stop_tx, stop_rx) = std_mpsc::channel::<()>();
    let (ready_tx, ready_rx) = std_mpsc::channel::<()>();

    let peer = std::thread::spawn(move || {
        let socket = StdTcpStream::connect(address).expect("socket");
        drop(socket2::SockRef::from(&socket).set_recv_buffer_size(64 * 1024));
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        let (mut ws, _) = client(format!("ws://{address}"), socket).expect("upgrade");
        let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id);
        ws.send(Message::Binary(Bytes::copy_from_slice(&preamble)))
            .expect("send preamble");
        ready_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("ready");
        let _ = ws.read().expect("preamble");
        let mut saw_ping = false;
        let mut frames = 0usize;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            match ws.read() {
                Ok(Message::Ping(_)) => {
                    saw_ping = true;
                    break;
                }
                Ok(Message::Binary(_)) => {
                    frames += 1;
                    // Pace slowly enough to keep the outbox permanently non-empty across multiple
                    // heartbeat periods while draining well inside `idle_timeout`.
                    std::thread::sleep(Duration::from_millis(3));
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        assert!(frames > 0, "expected binary backlog frames before Ping");
        let _stopped = stop_tx.send(());
        saw_ping
    });

    let (socket, _) = listener.accept().expect("connected");
    drop(socket2::SockRef::from(&socket).set_send_buffer_size(SEND_BUFFER_BYTES));
    socket.set_nonblocking(true).expect("nonblocking");
    let deadlines = AdmissionDeadlines::start().expect("runtime");
    let (handle, _) = deadlines.runtime_handle().expect("handle");
    let (log_tx, _log_rx) = mpsc::unbounded_channel();
    let (stream_tx, stream_rx) = std_mpsc::channel();
    handle.spawn(async move {
        let tcp = TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
        let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
        stream_tx
            .send(Box::new(WsStream {
                ws,
                socket,
                logs: log_tx,
            }) as Box<dyn FrameStream>)
            .expect("send ws stream");
    });
    let ws_stream = stream_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("ws stream");

    let (tx, _rx) = std_mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_millis(240)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id,
    };
    let conn = Connection::spawn(PlayerId(1), ws_stream, &terms, &deadlines, HELLO_DEADLINE)
        .expect("spawn");
    conn.seat();

    // Pre-load 200 x 8 KiB frames (~1.6 MiB) so the outbox stays permanently non-empty across
    // multiple heartbeat periods and `ws_write_task` never reaches `Write::Wait`.
    let chunk = ServerMsg::Compressed(vec![0x11u8; 8 * 1024]);
    for _ in 0..200 {
        conn.send(&chunk);
    }
    ready_tx.send(()).expect("signal ready");
    stop_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("peer done");
    let saw_ping = peer.join().expect("peer joined");
    assert!(
        saw_ping,
        "permanently backlogged WebSocket peer must still receive control Ping heartbeats"
    );
    conn.abort();
    drop(conn);
    drop(deadlines);
}

#[cfg(test)]
#[test]
fn let_go_ws_peer_flooding_empty_frames_is_cut_off_after_drain_cap() {
    use crate::server::{
        AdmissionDeadlines, Connection, DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE, InboundBudget,
        Linger, LingerSwitch, LiveConnections, Terms,
    };
    use dotaoss_proto::{ClientMsg, Role, ServerMsg, encode_frame_to_vec};
    use tokio_tungstenite::tungstenite::client;

    let build_id = [0x44u8; 32];
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let address = listener.local_addr().expect("address");
    let (flood_tx, flood_rx) = std_mpsc::channel::<()>();
    let (done_tx, done_rx) = std_mpsc::channel::<()>();

    let peer = std::thread::spawn(move || {
        let socket = StdTcpStream::connect(address).expect("socket");
        socket
            .set_write_timeout(Some(Duration::from_secs(2)))
            .expect("write timeout");
        let (mut ws, _) = client(format!("ws://{address}"), socket).expect("upgrade");
        let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id);
        ws.send(Message::Binary(Bytes::copy_from_slice(&preamble)))
            .expect("send preamble");
        let hello = encode_frame_to_vec(&ClientMsg::hello(Role::Bot, "ws-flood", None)).unwrap();
        ws.send(Message::Binary(Bytes::from(hello)))
            .expect("send hello");
        flood_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("flood start");
        for _ in 0..2048 {
            if ws
                .send(Message::Binary(Bytes::from_static(&[0, 0, 0, 0])))
                .is_err()
            {
                break;
            }
        }
        // Hold the socket open so the server must cut off the flooder itself rather than seeing EOF.
        let _done = done_rx.recv_timeout(Duration::from_secs(5));
    });

    let (socket, _) = listener.accept().expect("connected");
    drop(socket2::SockRef::from(&socket).set_send_buffer_size(SEND_BUFFER_BYTES));
    socket.set_nonblocking(true).expect("nonblocking");
    let deadlines = AdmissionDeadlines::start().expect("runtime");
    let (handle, _) = deadlines.runtime_handle().expect("handle");
    let (log_tx, _log_rx) = mpsc::unbounded_channel();
    let (stream_tx, stream_rx) = std_mpsc::channel();
    handle.spawn(async move {
        let tcp = TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
        let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
        stream_tx
            .send(Box::new(WsStream {
                ws,
                socket,
                logs: log_tx,
            }) as Box<dyn FrameStream>)
            .expect("send ws stream");
    });
    let ws_stream = stream_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("ws stream");

    let (tx, rx) = std_mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let switch = LingerSwitch::default();
    let linger = Linger::Held(switch.clone());
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(5)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &linger,
        build_id,
    };
    let conn = Connection::spawn(PlayerId(1), ws_stream, &terms, &deadlines, HELLO_DEADLINE)
        .expect("spawn");
    let NetEvent::Msg(PlayerId(1), _) = rx.recv_timeout(Duration::from_secs(5)).expect("hello")
    else {
        panic!("expected Hello");
    };
    conn.send(&ServerMsg::Refused {
        reason: dotaoss_proto::RejectReason::NotAdmitted,
    });
    conn.close();
    flood_tx.send(()).expect("start flood");

    let event = rx.recv_timeout(Duration::from_secs(2));
    let _done = done_tx.send(());
    switch.fire();
    peer.join().expect("peer joined");
    let event = event.expect("flooding let-go WS peer must terminate after exceeding drain cap");
    assert!(
        matches!(event, NetEvent::Disconnected(PlayerId(1))),
        "expected Disconnected"
    );
    drop(conn);
    drop(deadlines);
}

//! The WebSocket listener: TLS (when configured), upgrade, and per-connection read/write tasks
//! all run directly on the server's single `tokio` runtime — zero per-connection OS threads,
//! zero `std::sync::Mutex`, zero `Condvar`.
//!
//! One binary message is one frame, length prefix included. The request's path and `Origin` are
//! not looked at: a seat key authenticates, and no cookie is ever read. Nor is `X-Forwarded-For`,
//! which any peer could forge: behind a reverse proxy every peer counts as the proxy's address in
//! the bounds per source.

use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use dotaoss_proto::{
    LEN_PREFIX, MAX_CLIENT_PAYLOAD_LEN, MAX_PAYLOAD_LEN, PREAMBLE_LEN, PlayerId,
    PreambleAccumulator, PreambleError, PreambleStep, WIRE_PREAMBLE_MAGIC, encode_preamble,
};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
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

use super::admission_deadlines::{TaskClock, TaskObserver, spawn_tracked};
use super::conn::{Receiver, wait_true};
use super::listeners::{AcceptExit, is_transient_accept_error, supervise_accept_loop};
use super::outbox::{Write, Writer};
use super::socket_control::{Accepted, Acceptor, JoinedStream, SocketControl, read_first_byte};
use crate::server::{
    ACCEPT_RETRY, Allowance, Breach, FrameStream, Group, Groups, NetEvent, Outbox, OutboxReader,
    Parting, ReadEnd, ReservedGroups, SEND_BUFFER_BYTES, SpawnContext,
};

/// How long a peer has to send its first byte (TLS ClientHello or HTTP upgrade request).
pub const HANDSHAKE_FIRST_BYTE: Duration = Duration::from_secs(2);
/// How long a peer has for its TLS handshake and WebSocket upgrade together.
pub const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(10);
/// Give the writer time to send the reason before disconnect handling can
/// discard its connection, even if a game frame is already queued.
const CLOSE_GRACE: Duration = Duration::from_secs(1);
/// Handshakes do not consume the adoption slots used by the TCP listener.
pub const MAX_HANDSHAKES: usize = 64;
/// Concurrent pre-auth handshakes one IPv4 address or IPv6 /64 may hold.
pub const MAX_HANDSHAKES_PER_SOURCE: usize = 4;
/// Concurrent pre-auth handshakes one IPv6 /48 may hold.
pub const MAX_HANDSHAKES_PER_IPV6_48: usize = 16;
/// Distinct address groups [`HandshakeTable`] tracks at most (two per active handshake).
const MAX_HANDSHAKE_GROUPS: usize = 2 * MAX_HANDSHAKES;
const _: () = assert!(MAX_HANDSHAKE_GROUPS >= 2 * MAX_HANDSHAKES);
const _: () = assert!(MAX_HANDSHAKE_GROUPS <= u16::MAX as usize);

/// Control frames (`Ping`, `Pong`, raw `Frame`) a WebSocket peer may send per second
/// before tripping [`Breach::Flood`]; comfortably above the 10 ms heartbeat floor.
const MAX_CONTROL_FRAMES_PER_SEC: NonZeroU32 = NonZeroU32::new(128).expect("nonzero");

/// The largest message a client may send: one frame of the largest payload.
pub const MAX_CLIENT_MESSAGE: usize = LEN_PREFIX + MAX_CLIENT_PAYLOAD_LEN;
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

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn into_acceptor(self) -> TlsAcceptor {
        TlsAcceptor::from(self.0)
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

    /// Converts the bound std listener into a tokio listener and spawns the supervised WebSocket
    /// accept loop on `handle`.
    pub(super) fn spawn_on(
        self,
        handle: &Handle,
        events: std_mpsc::Sender<NetEvent>,
        pending: super::pending::PendingAdmissions,
        observer: Option<TaskObserver>,
    ) -> io::Result<()> {
        self.listener.set_nonblocking(true)?;
        let listener = {
            let _entered = handle.enter();
            TcpListener::from_std(self.listener)?
        };
        let tls = self.tls.map(|tls| TlsAcceptor::from(tls.0));
        supervise_accept_loop(
            handle,
            observer.as_ref(),
            "ws",
            events.clone(),
            accept_all(
                listener,
                tls,
                events,
                pending,
                observer.clone(),
                #[cfg(test)]
                self.held_handshakes,
            ),
        );
        Ok(())
    }
}

/// The groups `ip` counts in while its WebSocket handshake is under way, each with its bound.
pub fn handshake_groups(ip: IpAddr) -> Groups {
    let base = super::groups(ip);
    Groups {
        narrow: (base.narrow.0, MAX_HANDSHAKES_PER_SOURCE),
        wide: base
            .wide
            .map(|(group, _)| (group, MAX_HANDSHAKES_PER_IPV6_48)),
    }
}

struct ActiveHandshake {
    id: u64,
    source: Group,
    groups: ReservedGroups,
    abort: Option<AbortHandle>,
}

/// Peers accepted but not admitted yet, owned directly by [`accept_all`] and `accept_tcp`, one
/// each (zero locks, bounded fixed arrays). The bounds per source come with the groups reserved.
pub struct HandshakePool<const CAP: usize, const GROUP_CAP: usize> {
    next_id: u64,
    active: [Option<ActiveHandshake>; CAP],
    by_group: [Option<(Group, u16)>; GROUP_CAP],
}

pub type HandshakeTable = HandshakePool<MAX_HANDSHAKES, MAX_HANDSHAKE_GROUPS>;

impl<const CAP: usize, const GROUP_CAP: usize> Default for HandshakePool<CAP, GROUP_CAP> {
    fn default() -> Self {
        Self {
            next_id: 0,
            active: std::array::from_fn(|_| None),
            by_group: [None; GROUP_CAP],
        }
    }
}

impl<const CAP: usize, const GROUP_CAP: usize> HandshakePool<CAP, GROUP_CAP> {
    /// How many peers the table holds of `group`.
    pub fn group_count(&self, group: &Group) -> u16 {
        for slot in &self.by_group {
            if let Some((held, count)) = slot
                && held == group
            {
                return *count;
            }
        }
        0
    }

    fn increment_group(&mut self, group: Group) {
        for slot in &mut self.by_group {
            if let Some((held, count)) = slot
                && *held == group
            {
                *count = count.saturating_add(1);
                return;
            }
        }
        for slot in &mut self.by_group {
            if slot.is_none() {
                *slot = Some((group, 1));
                return;
            }
        }
    }

    fn decrement_group(&mut self, group: Group) {
        for slot in &mut self.by_group {
            if let Some((held, count)) = slot
                && *held == group
            {
                match count.checked_sub(1) {
                    Some(0) | None => *slot = None,
                    Some(next) => *count = next,
                }
                return;
            }
        }
    }

    fn reserve(&mut self, ip: IpAddr) -> Option<u64> {
        self.reserve_groups(handshake_groups(ip))
    }

    /// Reserves a place in every group of `groups`; `None` when one holds its bound already. A full
    /// table lets the oldest peer of the busiest other source go to make room.
    pub fn reserve_groups(&mut self, groups: Groups) -> Option<u64> {
        let source = groups.narrow.0;
        if groups
            .iter()
            .any(|(group, bound)| usize::from(self.group_count(&group)) >= bound)
        {
            return None;
        }
        if self.active.iter().all(Option::is_some) && !self.evict_for(source) {
            return None;
        }
        let mut needed_group_slots: usize = 0;
        for (group, _) in groups.iter() {
            let count = self.group_count(&group);
            if count == 0 {
                needed_group_slots = needed_group_slots.saturating_add(1);
            } else if count.checked_add(1).is_none() {
                return None;
            }
        }
        let free_group_slots = self.by_group.iter().filter(|slot| slot.is_none()).count();
        if free_group_slots < needed_group_slots {
            return None;
        }
        let mut inserted = false;
        let id = self.next_id;
        let group_keys = groups.keys();
        for slot in &mut self.active {
            if slot.is_none() {
                *slot = Some(ActiveHandshake {
                    id,
                    source,
                    groups: group_keys,
                    abort: None,
                });
                inserted = true;
                break;
            }
        }
        if !inserted {
            return None;
        }
        self.next_id = self.next_id.wrapping_add(1);
        self.increment_group(groups.narrow.0);
        if let Some((wide, _)) = groups.wide {
            self.increment_group(wide);
        }
        Some(id)
    }

    pub(crate) fn attach_abort(&mut self, id: u64, abort: AbortHandle) {
        if let Some(entry) = self
            .active
            .iter_mut()
            .flatten()
            .find(|entry| entry.id == id)
        {
            entry.abort = Some(abort);
        }
    }

    fn evict_for(&mut self, newcomer: Group) -> bool {
        let mut best: Option<(usize, u16, bool, u64)> = None;
        for (index, slot) in self.active.iter().enumerate() {
            let Some(entry) = slot.as_ref() else {
                continue;
            };
            let count = self.group_count(&entry.source);
            let other = entry.source != newcomer;
            let better = match best {
                None => true,
                Some((_, best_count, best_other, best_id)) => {
                    count > best_count
                        || (count == best_count
                            && ((other && !best_other)
                                || (other == best_other && entry.id < best_id)))
                }
            };
            if better {
                best = Some((index, count, other, entry.id));
            }
        }
        let Some((index, _, true, _)) = best else {
            return false;
        };
        let Some(evicted) = self.active.get_mut(index).and_then(Option::take) else {
            return false;
        };
        self.decrement(evicted.groups);
        if let Some(abort) = evicted.abort {
            abort.abort();
        }
        true
    }

    fn decrement(&mut self, groups: ReservedGroups) {
        self.decrement_group(groups.narrow());
        if let Some(wide) = groups.wide() {
            self.decrement_group(wide);
        }
    }

    /// Releases the reservation `id`; one released or let go already is no reservation any more.
    pub fn release(&mut self, id: u64) {
        let mut released = None;
        for slot in &mut self.active {
            if matches!(slot, Some(entry) if entry.id == id) {
                released = slot.take();
                break;
            }
        }
        if let Some(entry) = released {
            self.decrement(entry.groups);
        }
    }

    /// How many peers the table holds.
    #[cfg(any(test, feature = "test-support"))]
    pub fn active_count(&self) -> usize {
        self.active.iter().flatten().count()
    }

    /// Whether the table still holds the reservation `id`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn contains(&self, id: u64) -> bool {
        self.active.iter().flatten().any(|entry| entry.id == id)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_reserve(&mut self, ip: IpAddr) -> Option<u64> {
        self.reserve(ip)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_reserve_groups(&mut self, groups: Groups) -> Option<u64> {
        self.reserve_groups(groups)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_release(&mut self, id: u64) {
        self.release(id)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_evict_for(&mut self, newcomer: Group) -> bool {
        self.evict_for(newcomer)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_active_count(&self) -> usize {
        self.active.iter().filter(|slot| slot.is_some()).count()
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_group_count(&self, group: &Group) -> u16 {
        self.group_count(group)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_active_group_count(&self, group: &Group) -> usize {
        let mut count = 0usize;
        for slot in &self.active {
            if let Some(entry) = slot
                && (entry.groups.narrow() == *group
                    || entry.groups.wide().is_some_and(|w| w == *group))
            {
                count = count.saturating_add(1);
            }
        }
        count
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_by_group_entry_count(&self) -> usize {
        self.by_group.iter().filter(|slot| slot.is_some()).count()
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_contains_id(&self, id: u64) -> bool {
        self.active.iter().flatten().any(|entry| entry.id == id)
    }
}

pub(crate) struct HandshakeRelease {
    pub(crate) tx: mpsc::UnboundedSender<u64>,
    pub(crate) id: u64,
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
pub(super) async fn accept_all<A: Acceptor>(
    mut acceptor: A,
    tls: Option<TlsAcceptor>,
    events: std_mpsc::Sender<NetEvent>,
    pending: super::pending::PendingAdmissions,
    observer: Option<TaskObserver>,
    #[cfg(test)] held_handshakes: Option<std_mpsc::Sender<()>>,
) -> io::Result<AcceptExit> {
    let mut handshakes = HandshakeTable::default();
    let (release_tx, mut release_rx) = mpsc::unbounded_channel::<u64>();
    let server_gone = Arc::new(AtomicBool::new(false));
    let handle = Handle::current();

    while !server_gone.load(Ordering::Relaxed) {
        tokio::select! {
            biased;
            Some(id) = release_rx.recv() => {
                handshakes.release(id);
            }
            accepted = acceptor.accept() => {
                while let Ok(id) = release_rx.try_recv() {
                    handshakes.release(id);
                }
                let (read, write, control, peer_ip) = match accepted {
                    Ok(Accepted::Stream(read, write, control, ip)) => (read, write, control, ip),
                    Ok(Accepted::Closed) => return Ok(AcceptExit::Shutdown),
                    Err(err) if is_transient_accept_error(&err) => {
                        tokio::time::sleep(ACCEPT_RETRY).await;
                        continue;
                    }
                    Err(err) => return Err(err),
                };
                let Some(handshake_id) = handshakes.reserve(peer_ip) else {
                    continue;
                };
                let guard = HandshakeRelease {
                    tx: release_tx.clone(),
                    id: handshake_id,
                };
                let (tls, events, server_gone) =
                    (tls.clone(), events.clone(), Arc::clone(&server_gone));
                let pending = pending.clone();
                #[cfg(test)]
                let held_handshakes = held_handshakes.clone();
                let abort = spawn_tracked(&handle, observer.as_ref(), async move {
                    let opened = open_timed(
                        read,
                        write,
                        control,
                        tls,
                        #[cfg(test)]
                        held_handshakes,
                    )
                    .await;
                    drop(guard);
                    if let Ok(stream) = opened
                        && let Some(admitted) = pending.admit(Some(peer_ip), stream).await
                        && events.send(NetEvent::Connected(admitted)).is_err()
                    {
                        server_gone.store(true, Ordering::Relaxed);
                    }
                });
                handshakes.attach_abort(handshake_id, abort);
            }
        }
    }
    Ok(AcceptExit::Shutdown)
}

async fn open_timed<R, W, C>(
    read: R,
    write: W,
    control: C,
    tls: Option<TlsAcceptor>,
    #[cfg(test)] held: Option<std_mpsc::Sender<()>>,
) -> io::Result<Box<dyn FrameStream>>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
    C: SocketControl,
{
    tokio::time::timeout(HANDSHAKE_DEADLINE, async {
        #[cfg(test)]
        if let Some(started) = held {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "test hook observer may have timed out and dropped its receiver"
            )]
            let _ = started.send(());
            return open_joined(JoinedStream::new(read, write), control, tls).await;
        }
        let prefixed = tokio::time::timeout(HANDSHAKE_FIRST_BYTE, read_first_byte(read))
            .await
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::TimedOut,
                    "WebSocket handshake first-byte deadline",
                )
            })??;
        open_joined(JoinedStream::new(prefixed, write), control, tls).await
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "WebSocket handshake deadline"))?
}

/// Configures socket options via [`SocketControl`], runs TLS when enabled, then upgrades to WS.
async fn open_joined<S, C>(
    stream: S,
    control: C,
    tls: Option<TlsAcceptor>,
) -> io::Result<Box<dyn FrameStream>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    C: SocketControl,
{
    // Either failure only costs latency, as on the TCP port.
    if let Err(err) = control.set_nodelay() {
        tracing::warn!(error = %err, "WebSocket set_nodelay(true) failed");
    }
    if let Err(err) = control.set_send_buffer(SEND_BUFFER_BYTES) {
        tracing::warn!(
            error = %err,
            bytes = SEND_BUFFER_BYTES,
            "WebSocket set_send_buffer_size failed"
        );
    }
    match tls {
        None => upgrade(stream, control).await,
        Some(tls) => upgrade(tls.accept(stream).await?, control).await,
    }
}

async fn upgrade<S, C>(stream: S, control: C) -> io::Result<Box<dyn FrameStream>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    C: SocketControl,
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
    Ok(Box::new(WsStream { ws, control }))
}

/// An upgraded connection, not yet read from.
struct WsStream<S, C> {
    ws: WebSocketStream<S>,
    /// Socket controller for peer identity and `SO_LINGER = 0` on hard abort.
    control: C,
}

impl<S, C> FrameStream for WsStream<S, C>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    C: SocketControl,
{
    fn peer(&self) -> Option<IpAddr> {
        self.control.peer()
    }

    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let Self { ws, control } = *self;
        let log = Arc::new(SocketLog::new(ctx.receiver.id));
        let (sink, stream) = ws.split();
        let (shut_read_tx, shut_read_rx) = watch::channel(false);

        let writer_hello = Arc::clone(&ctx.hello);
        let writer_abort = ctx.abort_rx.clone();
        let writer_log = Arc::clone(&log);
        let clock = ctx.clock;
        let idle_timeout = ctx.idle_timeout;
        let build_id = ctx.build_id;
        let SpawnContext {
            runtime,
            task_observer,
            events,
            receiver,
            outbox,
            hello,
            abort_rx,
            ..
        } = ctx;

        let _write_abort = spawn_tracked(&runtime, task_observer.as_ref(), async move {
            let _held = writer_hello;
            ws_write_task(
                sink,
                outbox,
                build_id,
                idle_timeout,
                control,
                clock,
                writer_abort,
                shut_read_tx,
                writer_log,
            )
            .await;
        });

        let _read_abort = spawn_tracked(&runtime, task_observer.as_ref(), async move {
            let _held = hello;
            ws_read_task(
                stream,
                events,
                receiver,
                build_id,
                idle_timeout,
                clock,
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

struct SocketLog {
    id: PlayerId,
    failure_reported: AtomicBool,
}

impl SocketLog {
    fn new(id: PlayerId) -> Self {
        Self {
            id,
            failure_reported: AtomicBool::new(false),
        }
    }

    fn ended(&self, end: LogEnd, reason: std::fmt::Arguments<'_>) {
        match end {
            LogEnd::Failure => {
                // Read and write can both fail as a connection dies; warn at most once.
                if !self.failure_reported.swap(true, Ordering::Relaxed) {
                    tracing::warn!(player = self.id.0, "game WebSocket connection {reason}");
                }
            }
            LogEnd::Peer => {
                tracing::debug!(player = self.id.0, "game WebSocket connection {reason}");
            }
        }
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
    clock: TaskClock,
    mut abort_rx: watch::Receiver<bool>,
    mut shut_read: watch::Receiver<bool>,
    log: Arc<SocketLog>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut control_allowance = Allowance::new(
        MAX_CONTROL_FRAMES_PER_SEC,
        Arc::new(AtomicU32::new(0)),
        clock.now(),
    );
    let mut preamble = PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, expected_build_id);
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
        let frame = match frame_of(next, &log, !preamble.is_complete()) {
            Ok(None) => {
                if control_allowance.take(clock.now()) {
                    continue;
                }
                break ReadEnd::Breach(Breach::Flood);
            }
            Ok(Some(frame)) => frame,
            Err(end) => break end,
        };
        if !preamble.is_complete() {
            let mut slice = frame.as_slice();
            match preamble.feed(&mut slice) {
                Ok(PreambleStep::Complete) if slice.is_empty() => continue,
                Ok(PreambleStep::Complete | PreambleStep::NeedMore)
                | Err(PreambleError::BadMagic(_)) => {
                    break ReadEnd::Breach(Breach::Unframed);
                }
                Err(PreambleError::BuildMismatch { theirs, .. }) => {
                    break ReadEnd::Breach(Breach::BuildMismatch { theirs });
                }
            }
        }
        match receiver
            .on_frame_async(&frame, || clock.now(), |event| events.send(event).is_ok())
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
async fn ws_write_task<S, C>(
    mut sink: SplitSink<WebSocketStream<S>, Message>,
    mut outbox: OutboxReader,
    build_id: [u8; 32],
    idle_timeout: Option<Duration>,
    control: C,
    clock: TaskClock,
    mut abort_rx: watch::Receiver<bool>,
    shut_read_tx: watch::Sender<bool>,
    log: Arc<SocketLog>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
    C: SocketControl,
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
        finish_ws_write_abort(&control, &outbox, &abort_rx, &shut_read_tx);
        return;
    }

    let heartbeat_period = idle_timeout.map(|timeout| {
        timeout
            .checked_div(3)
            .unwrap_or(Duration::ZERO)
            .max(Duration::from_millis(10))
    });
    let mut heartbeat_due = heartbeat_period.map(|period| clock.now().saturating_add(period));
    let mut writer = Writer::new(clock.now());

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
            && clock.now() >= due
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
            heartbeat_due = Some(clock.now().saturating_add(period));
        }
        match writer.poll(&mut outbox, clock.now()) {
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
                let now = clock.now();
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
    finish_ws_write_abort(&control, &outbox, &abort_rx, &shut_read_tx);
}

fn finish_ws_write_abort<C: SocketControl>(
    control: &C,
    outbox: &OutboxReader,
    abort_rx: &watch::Receiver<bool>,
    shut_read_tx: &watch::Sender<bool>,
) {
    if (outbox.is_aborted() || *abort_rx.borrow())
        && let Err(err) = control.reset_on_close()
        && !matches!(
            err.kind(),
            io::ErrorKind::NotConnected | io::ErrorKind::InvalidInput
        )
    {
        tracing::warn!(error = %err, "WebSocket reset_on_close failed during abort");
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
        Linger, LiveConnections, TcpSocketControl, Terms,
    };
    use std::net::TcpStream as StdTcpStream;
    use tokio::net::TcpStream;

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
        let (stream_tx, stream_rx) = std_mpsc::channel();
        handle.spawn(async move {
            let tcp =
                TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
            let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
            stream_tx
                .send(Box::new(WsStream {
                    ws,
                    control: TcpSocketControl::from_std(socket),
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
        let (stream_tx, stream_rx) = std_mpsc::channel();
        handle.spawn(async move {
            let tcp =
                TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
            let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
            stream_tx
                .send(Box::new(WsStream {
                    ws,
                    control: TcpSocketControl::from_std(socket),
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
        Linger, LiveConnections, TcpSocketControl, Terms,
    };
    use dotaoss_proto::{MatchStats, ServerMsg, Team, decode_payload};
    use std::net::TcpStream as StdTcpStream;
    use tokio::net::TcpStream;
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
    let (stream_tx, stream_rx) = std_mpsc::channel();
    handle.spawn(async move {
        let tcp = TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
        let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
        stream_tx
            .send(Box::new(WsStream {
                ws,
                control: TcpSocketControl::from_std(socket),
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
        Linger, LiveConnections, TcpSocketControl, Terms,
    };
    use dotaoss_proto::ServerMsg;
    use std::net::TcpStream as StdTcpStream;
    use tokio::net::TcpStream;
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
    let (stream_tx, stream_rx) = std_mpsc::channel();
    handle.spawn(async move {
        let tcp = TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
        let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
        stream_tx
            .send(Box::new(WsStream {
                ws,
                control: TcpSocketControl::from_std(socket),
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
        Linger, LingerSwitch, LiveConnections, TcpSocketControl, Terms,
    };
    use dotaoss_proto::{ClientMsg, Role, ServerMsg, encode_frame_to_vec};
    use std::net::TcpStream as StdTcpStream;
    use tokio::net::TcpStream;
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
    let (stream_tx, stream_rx) = std_mpsc::channel();
    handle.spawn(async move {
        let tcp = TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
        let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
        stream_tx
            .send(Box::new(WsStream {
                ws,
                control: TcpSocketControl::from_std(socket),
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

#[cfg(test)]
#[test]
fn first_ws_binary_message_pins_oversized_unframed_and_exact_build_mismatch() {
    use crate::server::{
        AdmissionDeadlines, Connection, DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE, InboundBudget,
        Linger, LiveConnections, TcpSocketControl, Terms,
    };
    use std::net::TcpStream as StdTcpStream;
    use tokio::net::TcpStream;
    use tokio_tungstenite::tungstenite::client;

    let ours = [0x11u8; 32];
    let theirs = [0x22u8; 32];
    let mut oversized = encode_preamble(WIRE_PREAMBLE_MAGIC, theirs).to_vec();
    oversized.extend_from_slice(&[0xAA; 8]);
    assert!(oversized.len() > dotaoss_proto::PREAMBLE_LEN);
    let exact_wrong = encode_preamble(WIRE_PREAMBLE_MAGIC, theirs).to_vec();

    for (payload, expect_mismatch) in [(oversized, false), (exact_wrong, true)] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let peer = std::thread::spawn(move || {
            let socket = StdTcpStream::connect(address).expect("socket");
            socket
                .set_write_timeout(Some(Duration::from_secs(2)))
                .expect("write timeout");
            let (mut ws, _) = client(format!("ws://{address}"), socket).expect("upgrade");
            let _sent = ws.send(Message::Binary(Bytes::from(payload)));
            let _closed = ws.close(None);
        });

        let (socket, _) = listener.accept().expect("connected");
        socket.set_nonblocking(true).expect("nonblocking");
        let deadlines = AdmissionDeadlines::start().expect("runtime");
        let (handle, _) = deadlines.runtime_handle().expect("handle");
        let (stream_tx, stream_rx) = std_mpsc::channel();
        handle.spawn(async move {
            let tcp =
                TcpStream::from_std(socket.try_clone().expect("socket")).expect("async socket");
            let ws = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
            stream_tx
                .send(Box::new(WsStream {
                    ws,
                    control: TcpSocketControl::from_std(socket),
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
        let terms = Terms {
            events: &tx,
            inbound: &inbound,
            idle_timeout: Some(Duration::from_secs(5)),
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &tick,
            live: &live,
            linger: &Linger::SERVED,
            build_id: ours,
        };
        let conn = Connection::spawn(PlayerId(1), ws_stream, &terms, &deadlines, HELLO_DEADLINE)
            .expect("spawn");
        let event = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("breach event");
        peer.join().expect("peer joined");
        if expect_mismatch {
            assert!(
                matches!(
                    event,
                    NetEvent::Breached(PlayerId(1), Breach::BuildMismatch { theirs: got })
                        if got == theirs
                ),
                "40-byte WS preamble with wrong BUILD_ID must report BuildMismatch"
            );
        } else {
            assert!(
                matches!(event, NetEvent::Breached(PlayerId(1), Breach::Unframed)),
                "oversized (>40 B) first WS binary message must report Unframed before preamble decode"
            );
        }
        drop(conn);
        drop(deadlines);
    }
}

#[cfg(test)]
mod handshake_table_tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("valid test IP")
    }

    #[test]
    fn handshake_table_enforces_source_and_ipv6_48_bounds_and_releases_cleanly() {
        let mut table = HandshakeTable::default();
        let src = ip("198.51.100.1");
        let ids: Vec<u64> = (0..MAX_HANDSHAKES_PER_SOURCE)
            .map(|_| table.reserve(src).expect("within per-source cap"))
            .collect();
        assert!(table.reserve(src).is_none(), "past per-source cap");
        table.release(ids[0]);
        // Double release must be a harmless no-op.
        table.release(ids[0]);
        let replacement = table.reserve(src).expect("slot freed on release");
        for id in ids.into_iter().skip(1).chain([replacement]) {
            table.release(id);
        }
        assert!(table.active.iter().all(Option::is_none));
        assert!(table.by_group.iter().all(Option::is_none));

        // Fill one IPv6 /48 across distinct /64s up to MAX_HANDSHAKES_PER_IPV6_48.
        let v6_ids: Vec<u64> = (0..MAX_HANDSHAKES_PER_IPV6_48)
            .map(|n| {
                table
                    .reserve(ip(&format!("2001:db8:7:{n:x}::1")))
                    .expect("within /48 cap")
            })
            .collect();
        assert!(
            table.reserve(ip("2001:db8:7:ffff::1")).is_none(),
            "/48 cap enforced"
        );
        for id in v6_ids {
            table.release(id);
        }
        assert!(table.active.iter().all(Option::is_none));
        assert!(table.by_group.iter().all(Option::is_none));
    }

    #[test]
    fn handshake_table_evicts_oldest_of_busiest_other_source_at_global_cap() {
        let mut table = HandshakeTable::default();
        // Saturate MAX_HANDSHAKES with 16 distinct IPv4 sources holding 4 each (= 64),
        // except make source 0 hold 4, source 1..=15 hold 4 each (total 64).
        let busy_ip = ip("203.0.113.0");
        let first_busy_id = table.reserve(busy_ip).expect("busy 0");
        for _ in 1..MAX_HANDSHAKES_PER_SOURCE {
            table.reserve(busy_ip).expect("busy");
        }
        for host in 1..=(MAX_HANDSHAKES / MAX_HANDSHAKES_PER_SOURCE - 1) {
            let addr = ip(&format!("203.0.113.{host}"));
            for _ in 0..MAX_HANDSHAKES_PER_SOURCE {
                table.reserve(addr).expect("fill table");
            }
        }
        assert_eq!(table.active.iter().flatten().count(), MAX_HANDSHAKES);
        // A brand-new IP arrives: should evict the oldest entry of a busiest source (first_busy_id).
        let newcomer_ip = ip("192.0.2.99");
        let newcomer_id = table.reserve(newcomer_ip).expect("evicts busiest oldest");
        assert_eq!(table.active.iter().flatten().count(), MAX_HANDSHAKES);
        assert!(
            !table
                .active
                .iter()
                .flatten()
                .any(|entry| entry.id == first_busy_id),
            "oldest handshake of busiest source must be evicted"
        );
        assert!(
            table
                .active
                .iter()
                .flatten()
                .any(|entry| entry.id == newcomer_id)
        );
        assert_eq!(
            table.group_count(&super::super::source(busy_ip)),
            (MAX_HANDSHAKES_PER_SOURCE - 1) as u16
        );
        assert_eq!(table.group_count(&super::super::source(newcomer_ip)), 1);

        // Also test full 64-slot distinct IPv6 /48 saturation (128 distinct groups).
        let mut v6_table = HandshakeTable::default();
        for i in 0..MAX_HANDSHAKES {
            v6_table
                .reserve(ip(&format!("2001:db8:{i:x}:1::1")))
                .expect("64 distinct /48s fit 128 group slots");
        }
        assert_eq!(
            v6_table.by_group.iter().flatten().count(),
            MAX_HANDSHAKE_GROUPS
        );
        let evicted_for = v6_table
            .reserve(ip("2001:db8:ffff:1::1"))
            .expect("eviction frees 2 group slots for newcomer /64+/48");
        assert!(
            v6_table
                .active
                .iter()
                .flatten()
                .any(|entry| entry.id == evicted_for)
        );
        assert_eq!(
            v6_table.by_group.iter().flatten().count(),
            MAX_HANDSHAKE_GROUPS
        );
    }
}

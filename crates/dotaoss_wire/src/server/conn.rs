//! One connected peer: async `tokio` reader and writer tasks over a sans-I/O state machine.
//!
//! Zero `std::sync::Mutex`, zero `Condvar`, zero per-connection OS threads.

use std::io;
use std::net::{IpAddr, TcpStream as StdTcpStream};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Weak};
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, LEN_PREFIX, MAX_CLIENT_PAYLOAD_LEN, PREAMBLE_LEN, PlayerId, PreambleAccumulator,
    PreambleError, PreambleStep, ServerMsg, WIRE_PREAMBLE_MAGIC, check_preamble, decode_payload,
    encode_frame_to_vec, encode_preamble,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};

use super::admission_deadlines::{DriverRuntime, TaskClock, TaskObserver, spawn_tracked};
use super::inbound::{PeerBudget, Refused};
use super::listeners::{AcceptExit, ListenerFailure, is_transient_accept_error};
use super::outbox::{SentSignal, Write, Writer};
use super::socket_control::{Accepted, Acceptor, SocketControl, TcpSocketControl, read_first_byte};
use super::ws::{HandshakeRelease, HandshakeTable};
use crate::MonoTime;
use crate::frame::{Decoder, FrameError, payload};
use crate::server::{
    AdmissionDeadline, AdmissionDeadlines, Allowance, Breach, FrameStream, Linger, Outbox,
    OutboxReader, Parting, ReadEnd, SEND_BUFFER_BYTES, SpawnContext, groups,
};

/// How long a newly accepted TCP peer has to send its first byte before its pre-admission slot
/// closes (matching WebSocket's [`super::HANDSHAKE_FIRST_BYTE`]).
pub const TCP_FIRST_BYTE_DEADLINE: Duration = Duration::from_secs(2);

/// Everything that reaches the server thread from the network.
pub enum NetEvent {
    /// A peer connected: its TCP handshake, and on a WebSocket listener its
    /// TLS and upgrade, are done.
    Connected(Box<dyn FrameStream>),
    /// A peer sent a message.
    Msg(PlayerId, super::QueuedClientMessage),
    /// A peer's connection ended, cleanly or not.
    Disconnected(PlayerId),
    /// A peer broke the protocol, and will be heard from no more.
    Breached(PlayerId, Breach),
    /// A supervised accept loop panicked or exited fatally; the server must exit so the launcher
    /// can restart it instead of running silently without accepting connections.
    ListenerFailed(ListenerFailure),
}

/// The server-side handle of one peer.
pub struct Connection {
    /// Wire identity of the peer.
    pub id: PlayerId,
    /// When it was adopted, for the deadline of its Hello.
    pub opened: MonoTime,
    /// The address it comes from, which the bounds per source count ([`super::groups`]); none when
    /// the transport cannot tell.
    pub peer: Option<IpAddr>,
    /// Abort signal for live async tasks; `None` for in-memory connections.
    abort_tx: Option<Arc<watch::Sender<bool>>>,
    /// Race-free completion signal for match-end `close_and_wait`; `None` for in-memory connections.
    sent: Option<SentSignal>,
    /// Keeps an owned [`DriverRuntime`] alive while this connection runs.
    _runtime: Option<Arc<DriverRuntime>>,
    outbox: Outbox,
    /// Consumer half held inline ONLY for `Connection::without_writer` unit tests.
    #[cfg(any(test, feature = "test-support"))]
    test_outbox: Option<std::cell::RefCell<OutboxReader>>,
    /// The peer's share of the inbound queue.
    budget: Arc<PeerBudget>,
    /// Ticks queued for the peer; each adds to its allowance.
    ticks_sent: Arc<AtomicU32>,
    hello: Weak<HelloWindow>,
    hello_deadline: MonoTime,
}

/// The global limit on connections that have not yet been welcomed.
const MAX_UNGREETED: usize = 64;

#[derive(Clone, Default)]
pub struct LiveConnections {
    total: Arc<AtomicUsize>,
    ungreeted: Arc<AtomicUsize>,
}

impl LiveConnections {
    /// How many connections hold live transport tasks now.
    pub fn count(&self) -> usize {
        self.total.load(Ordering::Acquire)
    }

    fn hold(&self) -> std::io::Result<Hold> {
        self.ungreeted
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < MAX_UNGREETED).then_some(count.saturating_add(1))
            })
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::WouldBlock))?;
        self.total.fetch_add(1, Ordering::AcqRel);
        Ok(Hold {
            live: self.clone(),
            ungreeted: AtomicBool::new(true),
        })
    }
}

struct Hold {
    live: LiveConnections,
    ungreeted: AtomicBool,
}

impl Hold {
    fn greeted(&self) {
        if self.ungreeted.swap(false, Ordering::AcqRel) {
            self.live.ungreeted.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.greeted();
        self.live.total.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Until it is welcomed, the connection's tasks keep a reservation and a hard cutoff.
pub(crate) struct HelloWindow {
    deadline: Option<AdmissionDeadline>,
    hold: Hold,
}

impl HelloWindow {
    fn greeted(&self) {
        if let Some(deadline) = &self.deadline {
            deadline.cancel();
        }
        self.hold.greeted();
    }
}

/// What every connection of a server is held to, and where it reports.
pub struct Terms<'a> {
    pub events: &'a Sender<NetEvent>,
    pub inbound: &'a super::InboundBudget,
    /// A peer that sends or takes no traffic for this long is reported gone.
    /// WebSocket control frames count so a busy browser can keep its seat.
    pub idle_timeout: Option<Duration>,
    /// A peer that sends more than this many messages a second (see
    /// [`Allowance`]) is reported as a [`Breach::Flood`].
    pub messages_per_sec: NonZeroU32,
    /// The tick the world is at, which the receipts of orders tell.
    pub world_tick: &'a Arc<AtomicU32>,
    /// The connections that hold live transport tasks.
    pub live: &'a LiveConnections,
    /// How long a peer let go is read on.
    pub linger: &'a Linger,
    /// Exact 256-bit build identity exchanged in the raw 40-byte wire preamble.
    pub build_id: [u8; 32],
}

impl Connection {
    /// Adopts a connected peer on the server's `terms`: spawns lightweight async reader and
    /// writer tasks on the server's single `tokio` runtime (zero per-connection OS threads),
    /// which count among [`LiveConnections`] until both end. Fails before spawning any task so a
    /// failed connection never reports an event.
    pub fn spawn(
        id: PlayerId,
        stream: Box<dyn FrameStream>,
        terms: &Terms<'_>,
        deadlines: &AdmissionDeadlines,
        hello_window: Duration,
    ) -> std::io::Result<Connection> {
        let hold = terms.live.hold()?;
        let peer = stream.peer();
        let (runtime, runtime_guard) = deadlines.runtime_handle()?;
        let clock = deadlines.task_clock();
        let task_observer = deadlines.task_observer();
        let opened = clock.now();
        let hello_deadline = opened.checked_add(hello_window).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "hello deadline overflows")
        })?;
        let hard_after = hello_window
            .checked_add(super::STRANGER_CLOSE_GRACE)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "close deadline overflows")
            })?;
        let (outbox, outbox_reader, sent) = Outbox::pair(terms.linger);
        let budget = terms.inbound.peer(terms.idle_timeout);
        let (abort_tx, abort_rx) = watch::channel(false);
        let abort_tx = Arc::new(abort_tx);

        // Normally the server sends a graceful close at the Hello deadline. A peer that will
        // not read it, or a paused server, cannot extend the socket's lifetime indefinitely.
        let hard_abort = Arc::clone(&abort_tx);
        let blocked_writer = outbox.clone();
        let blocked_reader = Arc::clone(&budget);
        let deadline = deadlines.arm(hard_after, move || {
            blocked_reader.close();
            blocked_writer.abort();
            #[expect(
                clippy::let_underscore_must_use,
                reason = "transport tasks may already have exited"
            )]
            let _ = hard_abort.send(true);
        })?;

        let hello = Arc::new(HelloWindow {
            deadline: Some(deadline),
            hold,
        });
        let ticks_sent = Arc::new(AtomicU32::new(0));
        let receiver = Receiver::new(id, terms, opened, &ticks_sent, &budget, outbox.clone());
        let ctx = SpawnContext {
            runtime,
            clock,
            task_observer,
            events: terms.events.clone(),
            receiver,
            outbox: outbox_reader,
            hello: Arc::clone(&hello),
            abort_rx,
            idle_timeout: terms.idle_timeout,
            build_id: terms.build_id,
        };
        stream.spawn_tasks(ctx)?;

        Ok(Connection {
            id,
            opened,
            peer,
            abort_tx: Some(abort_tx),
            sent: Some(sent),
            _runtime: runtime_guard,
            outbox,
            #[cfg(any(test, feature = "test-support"))]
            test_outbox: None,
            budget,
            ticks_sent,
            hello: Arc::downgrade(&hello),
            hello_deadline,
        })
    }

    /// Adopt an ordered byte link driven by the caller. No socket, worker
    /// or timer is created. Deliver each returned event before reading on.
    pub fn in_memory(id: PlayerId, terms: &Terms<'_>, now: MonoTime) -> io::Result<(Self, Conn)> {
        Self::in_memory_with(id, None, terms, now, super::HELLO_DEADLINE)
    }

    /// Like [`Self::in_memory`], attaching a synthetic peer source address and custom Hello window.
    pub fn in_memory_with(
        id: PlayerId,
        peer: Option<IpAddr>,
        terms: &Terms<'_>,
        now: MonoTime,
        hello_window: Duration,
    ) -> io::Result<(Self, Conn)> {
        let hello_deadline = now.checked_add(hello_window).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "hello deadline overflows")
        })?;
        let hello = Arc::new(HelloWindow {
            deadline: None,
            hold: terms.live.hold()?,
        });
        let ticks_sent = Arc::new(AtomicU32::new(0));
        let budget = terms.inbound.peer_with_wait(Duration::ZERO);
        let (outbox, outbox_reader, _sent) = Outbox::pair(terms.linger);
        let receiver = Receiver::new(id, terms, now, &ticks_sent, &budget, outbox.clone());
        let connection = Self {
            id,
            opened: now,
            peer,
            abort_tx: None,
            sent: None,
            _runtime: None,
            outbox,
            #[cfg(any(test, feature = "test-support"))]
            test_outbox: None,
            budget,
            ticks_sent,
            hello: Arc::downgrade(&hello),
            hello_deadline,
        };
        let link = Conn {
            receiver,
            outbox_reader,
            writer: Writer::new(now),
            decoder: Decoder::default(),
            preamble: PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, terms.build_id),
            idle_timeout: terms.idle_timeout,
            last_read: now,
            now,
            hello: Some(hello),
            hello_deadline,
            bytes: encode_preamble(WIRE_PREAMBLE_MAGIC, terms.build_id).to_vec(),
            written: 0,
            closed: false,
        };
        Ok((connection, link))
    }

    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::expect_used, reason = "test-support helper")]
    pub fn without_writer(id: PlayerId, terms: &Terms<'_>) -> Self {
        let (mut connection, link) =
            Self::in_memory(id, terms, MonoTime::ZERO).expect("test connection");
        connection.test_outbox = Some(std::cell::RefCell::new(link.outbox_reader));
        connection
    }

    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::expect_used, reason = "test-support helper")]
    pub fn test_input(&self, msg: ClientMsg) -> NetEvent {
        NetEvent::Msg(
            self.id,
            self.budget.queue(msg).expect("input queue has room"),
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_output(&self) -> Option<Vec<u8>> {
        self.test_outbox
            .as_ref()
            .and_then(|outbox| outbox.borrow_mut().take_for_test())
    }

    /// The first successful grant cancels the greeting deadline.
    pub fn hello_due(&self) -> Option<MonoTime> {
        self.budget.awaiting_hello().then_some(self.hello_deadline)
    }

    /// Promotes a greeted non-seat peer (spectator or referee) from its one-frame handshake slot
    /// onto the shared unseated queue.
    pub fn greet(&self) {
        self.greeted();
        self.budget.greet();
    }

    /// Has the peer's messages draw on the seats' share of the inbound queue, which the
    /// peers without a seat cannot use up.
    pub fn seat(&self) {
        self.greeted();
        self.budget.seat();
    }

    fn greeted(&self) {
        if let Some(hello) = self.hello.upgrade() {
            hello.greeted();
        }
    }

    /// Queues a message that must arrive.
    pub fn send(&self, msg: &ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(msg) {
            self.outbox.push(frame);
        }
    }

    /// Queues a lobby state frame, coalescing with any unsent lobby state in the outbox.
    pub fn send_lobby(&self, msg: &ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(msg) {
            self.outbox.push_lobby(frame);
        }
    }

    /// Queues a line of chat, which never goes out compressed.
    pub fn send_chat(&self, msg: &ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(msg) {
            self.outbox.push_chat(frame);
        }
    }

    /// Compresses everything sent after this but chat; once is enough.
    pub fn compress(&self) {
        self.outbox.compress();
    }

    /// Queues an atomic tick frame (`ServerMsg::Tick` or `ServerMsg::Spectate`), replacing any
    /// older coalescible tick still waiting.
    pub fn send_tick(
        &self,
        frame: Vec<u8>,
        tick: dotaoss_proto::Tick,
        events: Arc<[dotaoss_proto::EventKind]>,
        workshop: Option<Vec<u8>>,
        pause_update: bool,
    ) {
        self.ticks_sent.fetch_add(1, Ordering::Relaxed);
        self.outbox
            .push_tick(frame, tick, events, workshop, pause_update);
    }

    /// Ends the connection at the end of the match: wakes any reader waiting on the
    /// inbound queue, waits for what is queued to reach the socket, and reads on until the peer
    /// hangs up.
    pub fn close_and_wait(&self) {
        self.budget.close();
        self.outbox.close(Parting::MatchOver);
        if let Some(sent) = &self.sent {
            sent.wait();
        }
    }

    /// Lets the peer go: wakes any reader waiting on the inbound queue, the writer drains
    /// what is queued and hangs up, and the connection is read on for a bounded while only.
    pub fn close(&self) {
        self.budget.close();
        self.outbox.close(Parting::LetGo);
    }

    /// Drops the connection of a peer that is gone or hopeless, without a
    /// word: what is queued is dropped, and the socket is reset (`SO_LINGER = 0`)
    /// so a client that is still there learns its connection broke (and may dial again)
    /// rather than that the server ended it.
    pub fn abort(&self) {
        self.budget.close();
        self.outbox.abort();
        if let Some(abort_tx) = &self.abort_tx {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "transport tasks may already have exited"
            )]
            let _ = abort_tx.send(true);
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.budget.close();
    }
}

/// The input machine shared by TCP, WebSocket, and in-process drivers.
pub(crate) struct Receiver {
    pub(crate) id: PlayerId,
    opened: MonoTime,
    allowance: Allowance,
    pub(super) budget: Arc<PeerBudget>,
    pub(crate) outbox: Outbox,
    world_tick: Arc<AtomicU32>,
}

impl Receiver {
    fn new(
        id: PlayerId,
        terms: &Terms<'_>,
        opened: MonoTime,
        sent: &Arc<AtomicU32>,
        budget: &Arc<PeerBudget>,
        outbox: Outbox,
    ) -> Self {
        Self {
            id,
            opened,
            allowance: Allowance::new(terms.messages_per_sec, Arc::clone(sent), opened),
            budget: Arc::clone(budget),
            outbox,
            world_tick: Arc::clone(terms.world_tick),
        }
    }

    fn decode_and_handle_control(
        &mut self,
        frame: &[u8],
        now: MonoTime,
    ) -> Result<Option<(ClientMsg, Option<u32>)>, ReadEnd> {
        if !self.allowance.take(now) {
            return Err(ReadEnd::Breach(Breach::Flood));
        }
        let bytes = payload::<MAX_CLIENT_PAYLOAD_LEN>(frame)?;
        let msg =
            decode_payload::<ClientMsg>(bytes).map_err(|_| ReadEnd::Breach(Breach::Undecodable))?;
        match msg {
            ClientMsg::Pong => Ok(None),
            ClientMsg::Probe { id } => {
                self.urgent(ServerMsg::Echo { id });
                Ok(None)
            }
            other => {
                let order = match other {
                    ClientMsg::Order { seq, .. }
                    | ClientMsg::SeatOrder { seq, .. }
                    | ClientMsg::Cheat { seq, .. } => Some(seq),
                    _ => None,
                };
                Ok(Some((other, order)))
            }
        }
    }

    fn finish_delivery(
        &self,
        queued: super::QueuedClientMessage,
        order: Option<u32>,
        now: impl FnOnce() -> MonoTime,
        deliver: impl FnOnce(NetEvent) -> bool,
    ) -> bool {
        if !deliver(NetEvent::Msg(self.id, queued)) {
            return false;
        }
        if let Some(seq) = order
            && self.budget.is_seated()
        {
            self.urgent(ServerMsg::OrderReceived {
                seq,
                tick: dotaoss_proto::Tick::new(
                    self.world_tick.load(Ordering::Relaxed).saturating_add(1),
                ),
                at_us: u64::try_from(now().saturating_duration_since(self.opened).as_micros())
                    .unwrap_or(u64::MAX),
            });
        }
        true
    }

    /// Synchronous frame ingestion for sans-I/O [`Conn`].
    fn on_frame_sync(
        &mut self,
        frame: &[u8],
        now: MonoTime,
        deliver: impl FnOnce(NetEvent) -> bool,
    ) -> Result<bool, ReadEnd> {
        let Some((msg, order)) = self.decode_and_handle_control(frame, now)? else {
            return Ok(true);
        };
        let queued = match self.budget.queue(msg) {
            Ok(queued) => queued,
            Err(Refused::PeerBacklog) => return Err(ReadEnd::Breach(Breach::InputBacklog)),
            Err(Refused::TimedOut) => return Err(ReadEnd::Gone),
            Err(Refused::Closed) => return Ok(false),
        };
        Ok(self.finish_delivery(queued, order, || now, deliver))
    }

    /// Asynchronous frame ingestion for live `tokio` TCP and WebSocket readers.
    pub(crate) async fn on_frame_async(
        &mut self,
        frame: &[u8],
        now: impl Fn() -> MonoTime,
        deliver: impl FnOnce(NetEvent) -> bool,
    ) -> Result<bool, ReadEnd> {
        let Some((msg, order)) = self.decode_and_handle_control(frame, now())? else {
            return Ok(true);
        };
        let queued = match self.budget.queue_async(msg).await {
            Ok(queued) => queued,
            Err(Refused::PeerBacklog) => return Err(ReadEnd::Breach(Breach::InputBacklog)),
            Err(Refused::TimedOut) => return Err(ReadEnd::Gone),
            Err(Refused::Closed) => return Ok(false),
        };
        Ok(self.finish_delivery(queued, order, now, deliver))
    }

    fn urgent(&self, msg: ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(&msg) {
            self.outbox.push_urgent(frame);
        }
    }

    pub(crate) fn end(&self, end: ReadEnd) -> NetEvent {
        self.outbox.reader_ended();
        match end {
            ReadEnd::Gone => NetEvent::Disconnected(self.id),
            ReadEnd::Breach(breach) => NetEvent::Breached(self.id, breach),
        }
    }
}

impl From<FrameError> for ReadEnd {
    fn from(error: FrameError) -> Self {
        Self::Breach(match error {
            FrameError::Unframed => Breach::Unframed,
            FrameError::Oversized { len } => Breach::Oversized { len },
        })
    }
}

/// Resolves only when `rx` observes `true`; if all senders drop while `false`, stays pending so a
/// clean [`Parting::MatchOver`] or [`Connection`] drop never spuriously cancels an active task.
pub(crate) async fn wait_true(rx: &mut watch::Receiver<bool>) {
    if rx.wait_for(|&flag| flag).await.is_err() {
        std::future::pending::<()>().await;
    }
}

fn is_benign_shutdown(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::NotConnected | io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
    )
}

/// Generic TCP/duplex stream spawner parameterized over async read/write halves and
/// [`SocketControl`]. Used by both live TCP sockets and deterministic `tokio::io::duplex` streams.
pub(crate) fn spawn_stream<R, W, C>(
    read: R,
    write: W,
    control: C,
    ctx: SpawnContext,
) -> io::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
    C: SocketControl,
{
    spawn_stream_inner(
        read,
        write,
        control,
        ctx,
        #[cfg(test)]
        None,
    );
    Ok(())
}

#[derive(Clone, Copy)]
struct TcpTaskParams {
    build_id: [u8; 32],
    idle_timeout: Option<Duration>,
    clock: TaskClock,
}

fn spawn_stream_inner<R, W, C>(
    read: R,
    write: W,
    control: C,
    ctx: SpawnContext,
    #[cfg(test)] on_read_exit: Option<Sender<()>>,
) where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
    C: SocketControl,
{
    // Either failure only costs latency: Nagle's delay, or the kernel's default buffer, with
    // which the peer lags longer before it is skipped ahead.
    if let Err(err) = control.set_nodelay() {
        tracing::warn!(error = %err, "TCP set_nodelay(true) failed");
    }
    if let Err(err) = control.set_send_buffer(SEND_BUFFER_BYTES) {
        tracing::warn!(error = %err, bytes = SEND_BUFFER_BYTES, "TCP set_send_buffer_size failed");
    }
    let (shut_read_tx, shut_read_rx) = watch::channel(false);

    let writer_hello = Arc::clone(&ctx.hello);
    let writer_abort = ctx.abort_rx.clone();
    let params = TcpTaskParams {
        build_id: ctx.build_id,
        idle_timeout: ctx.idle_timeout,
        clock: ctx.clock,
    };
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
        tcp_write_task(write, control, outbox, params, writer_abort, shut_read_tx).await;
    });

    let _read_abort = spawn_tracked(&runtime, task_observer.as_ref(), async move {
        let _held = hello;
        #[cfg(test)]
        let _exit = on_read_exit.map(ExitNotifier);
        tcp_read_task(read, events, receiver, params, abort_rx, shut_read_rx).await;
    });
}

#[cfg(test)]
pub(crate) fn spawn_tcp_stream(
    tcp: TcpStream,
    ctx: SpawnContext,
    on_read_exit: Option<Sender<()>>,
) {
    match TcpSocketControl::split_tcp(tcp) {
        Ok((read_half, write_half, control)) => {
            spawn_stream_inner(read_half, write_half, control, ctx, on_read_exit);
        }
        Err(err) => {
            tracing::warn!(error = %err, "TCP split_tcp failed");
            drop(ctx.events.send(ctx.receiver.end(ReadEnd::Gone)));
        }
    }
}

/// Generic framed TCP stream over arbitrary async halves and [`SocketControl`].
pub struct GenericTcpStream<R, W, C> {
    read: R,
    write: W,
    control: C,
}

impl<R, W, C> GenericTcpStream<R, W, C> {
    pub fn new(read: R, write: W, control: C) -> Self {
        Self {
            read,
            write,
            control,
        }
    }
}

impl<R, W, C> FrameStream for GenericTcpStream<R, W, C>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
    C: SocketControl,
{
    fn peer(&self) -> Option<IpAddr> {
        self.control.peer()
    }

    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let Self {
            read,
            write,
            control,
        } = *self;
        spawn_stream(read, write, control, ctx)
    }
}

#[cfg(test)]
struct ExitNotifier(Sender<()>);

#[cfg(test)]
impl Drop for ExitNotifier {
    fn drop(&mut self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "test drop notifier may fire after the test dropped its receiver"
        )]
        let _ = self.0.send(());
    }
}

impl FrameStream for TcpStream {
    fn peer(&self) -> Option<IpAddr> {
        self.peer_addr().ok().map(|addr| addr.ip())
    }

    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let (read_half, write_half, control) = TcpSocketControl::split_tcp(*self)?;
        spawn_stream(read_half, write_half, control, ctx)
    }
}

impl FrameStream for StdTcpStream {
    fn peer(&self) -> Option<IpAddr> {
        self.peer_addr().ok().map(|addr| addr.ip())
    }

    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let stream = *self;
        stream.set_nonblocking(true)?;
        let tcp = {
            let _entered = ctx.runtime.enter();
            TcpStream::from_std(stream)?
        };
        let (read_half, write_half, control) = TcpSocketControl::split_tcp(tcp)?;
        spawn_stream(read_half, write_half, control, ctx)
    }
}

async fn read_exact_guarded<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    buf: &mut [u8],
    idle_timeout: Option<Duration>,
    shut_read: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
) -> Result<(), ReadEnd> {
    if *abort_rx.borrow() || *shut_read.borrow() {
        return Err(ReadEnd::Gone);
    }
    let has_timeout = idle_timeout.is_some();
    let timeout = tokio::time::sleep(idle_timeout.unwrap_or(Duration::ZERO));
    tokio::pin!(timeout);
    tokio::select! {
        biased;
        _ = wait_true(shut_read) => Err(ReadEnd::Gone),
        _ = wait_true(abort_rx) => Err(ReadEnd::Gone),
        result = reader.read_exact(buf) => result.map(|_| ()).map_err(|_| ReadEnd::Gone),
        _ = &mut timeout, if has_timeout => Err(ReadEnd::Gone),
    }
}

async fn read_tcp_frame<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    idle_timeout: Option<Duration>,
    shut_read: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
) -> Result<Vec<u8>, ReadEnd> {
    let mut prefix = [0u8; LEN_PREFIX];
    read_exact_guarded(reader, &mut prefix, idle_timeout, shut_read, abort_rx).await?;
    let len = crate::frame::length::<MAX_CLIENT_PAYLOAD_LEN>(&prefix)?;
    let mut frame = vec![0u8; len];
    let Some((head, body)) = frame.split_at_mut_checked(LEN_PREFIX) else {
        return Err(ReadEnd::Breach(Breach::Unframed));
    };
    head.copy_from_slice(&prefix);
    read_exact_guarded(reader, body, idle_timeout, shut_read, abort_rx).await?;
    Ok(frame)
}

/// Maximum raw bytes drained after a peer has been let go before cutting off its reader.
/// Matches 64 queued messages of maximum size, preserving clean EOF delivery for honest peers
/// while preventing a refused peer from burning the shared I/O thread for the full linger.
pub(super) const MAX_LET_GO_DRAIN_BYTES: usize = 64 * 1024;

async fn drain_tcp_after_let_go<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    mut drained: usize,
    idle_timeout: Option<Duration>,
    shut_read: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
) {
    let mut scratch = [0u8; 4096];
    while drained <= MAX_LET_GO_DRAIN_BYTES {
        if *abort_rx.borrow() || *shut_read.borrow() {
            return;
        }
        let has_timeout = idle_timeout.is_some();
        let timeout = tokio::time::sleep(idle_timeout.unwrap_or(Duration::ZERO));
        tokio::pin!(timeout);
        let res = tokio::select! {
            biased;
            _ = wait_true(shut_read) => return,
            _ = wait_true(abort_rx) => return,
            res = reader.read(&mut scratch) => res,
            _ = &mut timeout, if has_timeout => return,
        };
        match res {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                drained = drained.saturating_add(n);
            }
        }
    }
}

async fn tcp_read_task<R: AsyncRead + Unpin>(
    read_half: R,
    events: Sender<NetEvent>,
    mut receiver: Receiver,
    params: TcpTaskParams,
    mut abort_rx: watch::Receiver<bool>,
    mut shut_read: watch::Receiver<bool>,
) {
    let expected_build_id = params.build_id;
    let idle_timeout = params.idle_timeout;
    let clock = params.clock;
    let mut reader = BufReader::new(read_half);
    let mut preamble = [0u8; PREAMBLE_LEN];
    let end = match read_exact_guarded(
        &mut reader,
        &mut preamble,
        idle_timeout,
        &mut shut_read,
        &mut abort_rx,
    )
    .await
    {
        Err(end) => end,
        Ok(()) => match check_preamble(&preamble, WIRE_PREAMBLE_MAGIC, expected_build_id) {
            Err(PreambleError::BuildMismatch { theirs, .. }) => {
                ReadEnd::Breach(Breach::BuildMismatch { theirs })
            }
            Err(PreambleError::BadMagic(_)) => ReadEnd::Breach(Breach::Unframed),
            Ok(()) => {
                let mut listening = true;
                loop {
                    if !listening || receiver.budget.is_closed() {
                        drain_tcp_after_let_go(
                            &mut reader,
                            0,
                            idle_timeout,
                            &mut shut_read,
                            &mut abort_rx,
                        )
                        .await;
                        break ReadEnd::Gone;
                    }
                    let frame = match read_tcp_frame(
                        &mut reader,
                        idle_timeout,
                        &mut shut_read,
                        &mut abort_rx,
                    )
                    .await
                    {
                        Ok(frame) => frame,
                        Err(end) => break end,
                    };
                    if !listening || receiver.budget.is_closed() {
                        drain_tcp_after_let_go(
                            &mut reader,
                            frame.len(),
                            idle_timeout,
                            &mut shut_read,
                            &mut abort_rx,
                        )
                        .await;
                        break ReadEnd::Gone;
                    }
                    match receiver
                        .on_frame_async(&frame, || clock.now(), |event| events.send(event).is_ok())
                        .await
                    {
                        Ok(active) => listening = active,
                        Err(end) => break end,
                    }
                }
            }
        },
    };
    #[expect(
        clippy::let_underscore_must_use,
        reason = "server event loop may already have exited and dropped its receiver"
    )]
    let _ = events.send(receiver.end(end));
}

async fn write_bytes_tcp<W: AsyncWrite + Unpin>(
    write_half: &mut W,
    bytes: &[u8],
    idle_timeout: Option<Duration>,
    outbox: &mut OutboxReader,
    abort_rx: &mut watch::Receiver<bool>,
    rx_open: &mut bool,
) -> bool {
    if *abort_rx.borrow() || outbox.is_aborted() {
        outbox.set_aborted();
        return false;
    }
    let has_timeout = idle_timeout.is_some();
    let timeout = tokio::time::sleep(idle_timeout.unwrap_or(Duration::ZERO));
    tokio::pin!(timeout);
    let mut written = 0usize;
    while let Some(remaining) = bytes.get(written..) {
        if remaining.is_empty() {
            break;
        }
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
            res = write_half.write(remaining) => {
                match res {
                    Ok(0) | Err(_) => {
                        outbox.set_aborted();
                        return false;
                    }
                    Ok(n) => {
                        written = written.saturating_add(n);
                        if let Some(idle) = idle_timeout
                            && let Some(next_due) = tokio::time::Instant::now().checked_add(idle)
                        {
                            timeout.as_mut().reset(next_due);
                        }
                    }
                }
            }
            _ = &mut timeout, if has_timeout => {
                outbox.set_aborted();
                return false;
            }
        }
    }
    true
}

async fn tcp_write_task<W: AsyncWrite + Unpin, C: SocketControl>(
    mut write_half: W,
    control: C,
    mut outbox: OutboxReader,
    params: TcpTaskParams,
    mut abort_rx: watch::Receiver<bool>,
    shut_read_tx: watch::Sender<bool>,
) {
    let build_id = params.build_id;
    let idle_timeout = params.idle_timeout;
    let clock = params.clock;
    let mut rx_open = true;
    let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id);
    if !write_bytes_tcp(
        &mut write_half,
        &preamble,
        idle_timeout,
        &mut outbox,
        &mut abort_rx,
        &mut rx_open,
    )
    .await
    {
        finish_tcp_write_abort(write_half, &control, &outbox, &abort_rx, &shut_read_tx);
        return;
    }
    let mut writer = Writer::new(clock.now());
    loop {
        if *abort_rx.borrow() {
            outbox.set_aborted();
            break;
        }
        match writer.poll(&mut outbox, clock.now()) {
            Write::Bytes(bytes) => {
                if !write_bytes_tcp(
                    &mut write_half,
                    &bytes,
                    idle_timeout,
                    &mut outbox,
                    &mut abort_rx,
                    &mut rx_open,
                )
                .await
                {
                    break;
                }
            }
            Write::Wait => {
                let left = writer.ping_due.saturating_duration_since(clock.now());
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
                if let Err(err) = write_half.shutdown().await
                    && !is_benign_shutdown(&err)
                {
                    tracing::warn!(error = %err, "TCP shutdown(Write) failed");
                }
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
    finish_tcp_write_abort(write_half, &control, &outbox, &abort_rx, &shut_read_tx);
}

fn finish_tcp_write_abort<W, C: SocketControl>(
    write_half: W,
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
        tracing::warn!(error = %err, "TCP reset_on_close failed during abort");
    }
    drop(write_half);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "reader task may already have exited"
    )]
    let _ = shut_read_tx.send(true);
}

/// Nonblocking side of a connection. Present each fragment once and
/// acknowledge only bytes the carrier accepted. Times share the origin
/// passed to [`Connection::in_memory`].
pub struct Conn {
    receiver: Receiver,
    outbox_reader: OutboxReader,
    writer: Writer,
    decoder: Decoder<MAX_CLIENT_PAYLOAD_LEN>,
    preamble: PreambleAccumulator,
    idle_timeout: Option<Duration>,
    last_read: MonoTime,
    now: MonoTime,
    hello: Option<Arc<HelloWindow>>,
    hello_deadline: MonoTime,
    bytes: Vec<u8>,
    written: usize,
    closed: bool,
}

impl Conn {
    pub fn id(&self) -> PlayerId {
        self.receiver.id
    }

    /// Consume at most one frame. A control or fragment yields no event.
    pub fn receive(&mut self, now: MonoTime, bytes: &mut &[u8]) -> Option<NetEvent> {
        self.outbox_reader.drain();
        if let Some(end) = self.on_timeout(now) {
            return Some(end);
        }
        if self.hello.is_none() || bytes.is_empty() {
            return None;
        }
        self.last_read = now;
        if !self.preamble.is_complete() {
            match self.preamble.feed(bytes) {
                Ok(PreambleStep::NeedMore) => return None,
                Ok(PreambleStep::Complete) => {}
                Err(PreambleError::BuildMismatch { theirs, .. }) => {
                    return self.end(ReadEnd::Breach(Breach::BuildMismatch { theirs }));
                }
                Err(PreambleError::BadMagic(_)) => {
                    return self.end(ReadEnd::Breach(Breach::Unframed));
                }
            }
            if bytes.is_empty() {
                return None;
            }
        }
        let frame = match self.decoder.next(bytes) {
            Ok(Some(frame)) => frame,
            Ok(None) => return None,
            Err(error) => return self.end(error.into()),
        };
        let mut pending = None;
        match self.receiver.on_frame_sync(&frame, now, |event| {
            pending = Some(event);
            true
        }) {
            Ok(_) => pending,
            Err(end) => self.end(end),
        }
    }

    fn end(&mut self, end: ReadEnd) -> Option<NetEvent> {
        self.hello.take()?;
        Some(self.receiver.end(end))
    }

    /// A broken or half-closed carrier. Reports the departure only once.
    pub fn disconnect(&mut self) -> Option<NetEvent> {
        self.end(ReadEnd::Gone)
    }

    fn expires(&self) -> Option<MonoTime> {
        self.hello.as_ref()?;
        let admission = self
            .receiver
            .budget
            .awaiting_hello()
            .then_some(self.hello_deadline);
        let idle = self
            .idle_timeout
            .and_then(|limit| self.last_read.checked_add(limit));
        admission.into_iter().chain(idle).min()
    }

    /// Earliest pending ping, idle limit or absolute greeting deadline.
    pub fn poll_timeout(&self) -> Option<MonoTime> {
        if self.is_closed() {
            return None;
        }
        self.expires()
            .into_iter()
            .chain([self.writer.ping_due])
            .min()
    }

    pub fn on_timeout(&mut self, now: MonoTime) -> Option<NetEvent> {
        self.outbox_reader.drain();
        if now < self.now || self.expires().is_some_and(|deadline| now >= deadline) {
            return self.disconnect();
        }
        self.now = now;
        None
    }

    /// A partial transmission remains stable until [`Self::written`].
    pub fn poll_transmit(&mut self, now: MonoTime) -> io::Result<Option<&[u8]>> {
        if now < self.now {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "connection clock regressed",
            ));
        }
        self.now = now;
        // Drain newly pushed commands immediately so ticks coalesce inside `OutboxState` even
        // while a partial transmission is still stalled in flight.
        self.outbox_reader.drain();
        if self.closed {
            return Ok(None);
        }
        if self.written == self.bytes.len() {
            match self.writer.poll(&mut self.outbox_reader, now) {
                Write::Wait => return Ok(None),
                Write::Abort | Write::HangUp(_) => {
                    self.closed = true;
                    return Ok(None);
                }
                Write::Bytes(bytes) => {
                    self.bytes = bytes;
                    self.written = 0;
                }
            }
        }
        Ok(self.bytes.get(self.written..))
    }

    pub fn written(&mut self, count: usize) -> io::Result<()> {
        if count > self.bytes.len().saturating_sub(self.written) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "acknowledged more bytes than offered",
            ));
        }
        self.written = self.written.saturating_add(count);
        Ok(())
    }

    pub fn is_closed(&self) -> bool {
        self.closed || self.hello.is_none()
    }
}

/// How long an accept loop rests after a failed accept, so a lasting
/// failure (no file handles left) does not spin it.
pub const ACCEPT_RETRY: Duration = Duration::from_millis(10);

/// Accepts incoming TCP streams via `acceptor`, enforcing [`TCP_FIRST_BYTE_DEADLINE`] in a
/// bounded pre-admission pool before admitting peers into [`super::pending::PendingAdmissions`].
/// Silent peers close promptly after 2 s without ever holding a pending admission slot.
pub(super) async fn accept_tcp<A: Acceptor>(
    mut acceptor: A,
    events: Sender<NetEvent>,
    pending: super::pending::PendingAdmissions,
    observer: Option<TaskObserver>,
) -> io::Result<AcceptExit> {
    let mut pre_admit = HandshakeTable::default();
    let (release_tx, mut release_rx) = mpsc::unbounded_channel::<u64>();
    let server_gone = Arc::new(AtomicBool::new(false));
    let handle = Handle::current();

    while !server_gone.load(Ordering::Relaxed) {
        tokio::select! {
            biased;
            Some(id) = release_rx.recv() => {
                pre_admit.release(id);
            }
            accepted = acceptor.accept() => {
                while let Ok(id) = release_rx.try_recv() {
                    pre_admit.release(id);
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
                let Some(slot_id) = pre_admit.reserve_groups(groups(peer_ip)) else {
                    continue;
                };
                let guard = HandshakeRelease {
                    tx: release_tx.clone(),
                    id: slot_id,
                };
                let (events, server_gone) = (events.clone(), Arc::clone(&server_gone));
                let pending = pending.clone();
                let abort = spawn_tracked(&handle, observer.as_ref(), async move {
                    let first = tokio::time::timeout(TCP_FIRST_BYTE_DEADLINE, read_first_byte(read)).await;
                    drop(guard);
                    let Ok(Ok(prefixed)) = first else {
                        return;
                    };
                    let stream: Box<dyn FrameStream> =
                        Box::new(GenericTcpStream::new(prefixed, write, control));
                    if let Some(admitted) = pending.admit(Some(peer_ip), stream).await
                        && events.send(NetEvent::Connected(admitted)).is_err()
                    {
                        server_gone.store(true, Ordering::Relaxed);
                    }
                });
                pre_admit.attach_abort(slot_id, abort);
            }
        }
    }
    Ok(AcceptExit::Shutdown)
}

/// Test-only async channel stream with a caller-driven virtual idle clock (zero OS sockets,
/// zero OS threads).
#[cfg(any(test, feature = "test-support"))]
pub struct ControlledInput(tokio::sync::mpsc::UnboundedSender<ControlledRead>);

#[cfg(any(test, feature = "test-support"))]
enum ControlledRead {
    Frame(Vec<u8>),
    Advance(Duration, std::sync::mpsc::SyncSender<()>),
}

#[cfg(any(test, feature = "test-support"))]
impl ControlledInput {
    /// Queues one encoded client frame onto the controlled transport.
    pub fn send_frame(&self, frame: Vec<u8>) -> bool {
        self.0.send(ControlledRead::Frame(frame)).is_ok()
    }

    /// Advances the controlled transport's virtual silence timer by `by`, blocking until the
    /// reader task has processed the step.
    #[expect(clippy::expect_used, reason = "test-support helper")]
    pub fn advance(&self, by: Duration, timeout: Duration) {
        let (done, advanced) = std::sync::mpsc::sync_channel(0);
        self.0
            .send(ControlledRead::Advance(by, done))
            .expect("controlled transport reader is open");
        advanced
            .recv_timeout(timeout)
            .expect("the simulated read clock advanced");
    }
}

#[cfg(any(test, feature = "test-support"))]
pub struct ControlledStream {
    reads: tokio::sync::mpsc::UnboundedReceiver<ControlledRead>,
    writes: Sender<Vec<u8>>,
}

#[cfg(any(test, feature = "test-support"))]
impl ControlledStream {
    /// Creates a matched test input handle, downstream output receiver, and [`FrameStream`].
    pub fn pair() -> (
        ControlledInput,
        std::sync::mpsc::Receiver<Vec<u8>>,
        Box<dyn FrameStream>,
    ) {
        let (read_tx, reads) = tokio::sync::mpsc::unbounded_channel();
        let (writes, downstream) = std::sync::mpsc::channel();
        (
            ControlledInput(read_tx),
            downstream,
            Box::new(Self { reads, writes }),
        )
    }
}

#[cfg(any(test, feature = "test-support"))]
impl FrameStream for ControlledStream {
    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let Self { mut reads, writes } = *self;
        let SpawnContext {
            runtime,
            clock,
            task_observer,
            events,
            mut receiver,
            mut outbox,
            hello,
            mut abort_rx,
            idle_timeout,
            ..
        } = ctx;
        let writer_hello = Arc::clone(&hello);
        let mut writer_abort = abort_rx.clone();
        let _write_abort = spawn_tracked(&runtime, task_observer.as_ref(), async move {
            let _held = writer_hello;
            let mut rx_open = true;
            let mut writer = Writer::new(clock.now());
            loop {
                if *writer_abort.borrow() {
                    outbox.set_aborted();
                    break;
                }
                match writer.poll(&mut outbox, clock.now()) {
                    Write::Bytes(bytes) => {
                        if writes.send(bytes).is_err() {
                            outbox.set_aborted();
                            break;
                        }
                    }
                    Write::Wait => {
                        let left = writer.ping_due.saturating_duration_since(clock.now());
                        tokio::select! {
                            biased;
                            _ = wait_true(&mut writer_abort) => {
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
                        outbox.mark_sent();
                        if parting == Parting::MatchOver {
                            return;
                        }
                        outbox.linger_async(&mut writer_abort).await;
                        break;
                    }
                    Write::Abort => break,
                }
            }
        });
        let _read_abort = spawn_tracked(&runtime, task_observer.as_ref(), async move {
            let _held = hello;
            let mut silent_for = Duration::ZERO;
            let mut listening = true;
            let end = loop {
                let next = tokio::select! {
                    biased;
                    _ = wait_true(&mut abort_rx) => None,
                    cmd = reads.recv() => cmd,
                };
                match next {
                    None => break ReadEnd::Gone,
                    Some(ControlledRead::Frame(frame)) => {
                        silent_for = Duration::ZERO;
                        if !listening || receiver.budget.is_closed() {
                            continue;
                        }
                        match receiver
                            .on_frame_async(
                                &frame,
                                || clock.now(),
                                |event| events.send(event).is_ok(),
                            )
                            .await
                        {
                            Ok(active) => listening = active,
                            Err(end) => break end,
                        }
                    }
                    Some(ControlledRead::Advance(by, advanced)) => {
                        silent_for = silent_for.saturating_add(by);
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "test driver may have dropped the notification channel on teardown"
                        )]
                        let _ = advanced.send(());
                        if idle_timeout.is_some_and(|idle| silent_for >= idle) {
                            break ReadEnd::Gone;
                        }
                    }
                }
            };
            #[expect(
                clippy::let_underscore_must_use,
                reason = "server event loop may already have exited and dropped its receiver"
            )]
            let _ = events.send(receiver.end(end));
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream as StdTcp};
    use std::sync::mpsc;

    use super::super::{DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE, STRANGER_CLOSE_GRACE};
    use super::*;

    fn test_socket_pair() -> (StdTcp, StdTcp) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let client = StdTcp::connect(listener.local_addr().expect("address")).expect("connect");
        (client, listener.accept().expect("accept").0)
    }

    #[test]
    fn unwelcomed_peers_are_cut_off_even_when_the_simulation_is_not_reading() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        runtime.block_on(async {
            let (events, incoming) = mpsc::channel();
            let deadlines = AdmissionDeadlines::from_handle(tokio::runtime::Handle::current());
            let inbound = crate::server::InboundBudget::default();
            let world_tick = Arc::new(AtomicU32::new(0));
            let live = LiveConnections::default();
            let terms = Terms {
                events: &events,
                inbound: &inbound,
                idle_timeout: None,
                messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
                world_tick: &world_tick,
                live: &live,
                linger: &Linger::SERVED,
                build_id: crate::test_config().build_id,
            };
            let id = PlayerId(1);
            let (_client, socket) = test_socket_pair();
            let conn = Connection::spawn(id, Box::new(socket), &terms, &deadlines, HELLO_DEADLINE)
                .expect("spawn");
            let cutoff = HELLO_DEADLINE + STRANGER_CLOSE_GRACE;

            // Let the spawned deadline task register its `tokio::time::sleep(cutoff)` at t=0
            // before advancing the paused clock.
            tokio::task::yield_now().await;

            // Tokio's timer wheel has millisecond granularity; verify the cutoff does not fire
            // early, then fires immediately once `HELLO_DEADLINE + STRANGER_CLOSE_GRACE` elapses.
            tokio::time::advance(cutoff - Duration::from_millis(1)).await;
            tokio::task::yield_now().await;
            assert!(
                incoming.try_recv().is_err(),
                "peer must not be cut off before HELLO_DEADLINE + STRANGER_CLOSE_GRACE"
            );
            assert_eq!(live.count(), 1);

            tokio::time::advance(Duration::from_millis(2)).await;
            let mut disconnected = false;
            for _ in 0..32 {
                if let Ok(NetEvent::Disconnected(player)) = incoming.try_recv() {
                    assert_eq!(player, id);
                    disconnected = true;
                }
                if disconnected && live.count() == 0 {
                    break;
                }
                tokio::task::yield_now().await;
            }
            assert!(disconnected, "hard cutoff must report Disconnected");
            assert_eq!(
                live.count(),
                0,
                "hard cutoff must terminate both transport tasks and release the live reservation"
            );
            drop(conn);
        });
    }

    #[test]
    fn the_ungreeted_thread_cap_applies_until_hello_or_both_threads_finish() {
        let live = LiveConnections::default();
        let held: Vec<_> = (0..MAX_UNGREETED)
            .map(|_| live.hold().expect("within ungreeted cap"))
            .collect();
        assert!(matches!(
            live.hold(),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
        ));
        held[0].greeted();
        let replacement = live
            .hold()
            .expect("the welcomed connection freed its reservation");
        assert!(live.hold().is_err());
        drop(replacement);
        assert!(live.hold().is_ok());
    }

    struct DuplexAcceptor {
        rx: tokio::sync::mpsc::UnboundedReceiver<(
            tokio::io::ReadHalf<tokio::io::DuplexStream>,
            tokio::io::WriteHalf<tokio::io::DuplexStream>,
            crate::server::MockSocketControl,
            IpAddr,
        )>,
    }

    impl Acceptor for DuplexAcceptor {
        type Read = tokio::io::ReadHalf<tokio::io::DuplexStream>;
        type Write = tokio::io::WriteHalf<tokio::io::DuplexStream>;
        type Control = crate::server::MockSocketControl;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write, Self::Control>> {
            match self.rx.recv().await {
                Some((r, w, c, ip)) => Ok(Accepted::Stream(r, w, c, ip)),
                None => Ok(Accepted::Closed),
            }
        }
    }

    #[test]
    fn tcp_first_byte_deadline_closes_silent_peers_promptly_without_pending_slot() {
        use crate::server::{MockSocketControl, PendingAdmissions, spawn_tcp_acceptor};
        use dotaoss_proto::Role;

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        rt.block_on(async {
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let pending = PendingAdmissions::start_with_deadlines(&deadlines).expect("pending");
            let (tx, rx) = mpsc::channel();
            let (accept_tx, accept_rx) = tokio::sync::mpsc::unbounded_channel();
            spawn_tcp_acceptor(
                DuplexAcceptor { rx: accept_rx },
                tx.clone(),
                pending.clone(),
                &deadlines,
            )
            .expect("spawn tcp acceptor");

            // 1. Silent TCP peer sends zero bytes: must never take a PendingAdmissions slot
            //    and must close promptly at TCP_FIRST_BYTE_DEADLINE (2 s), well before HELLO_DEADLINE.
            let (mut silent_client, silent_server) = tokio::io::duplex(SEND_BUFFER_BYTES);
            let (sr, sw) = tokio::io::split(silent_server);
            let silent_ip: IpAddr = "198.51.100.10".parse().expect("ip");
            accept_tx
                .send((sr, sw, MockSocketControl::new(Some(silent_ip)), silent_ip))
                .expect("send silent");
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(
                pending.active_count(),
                0,
                "silent TCP peer must not occupy a pending admission slot before byte 0"
            );
            assert!(rx.try_recv().is_err());

            // Just before 2 s: peer is still waiting for its first byte (no EOF yet).
            tokio::time::advance(TCP_FIRST_BYTE_DEADLINE - Duration::from_millis(1)).await;
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(pending.active_count(), 0);
            assert!(rx.try_recv().is_err());

            // Past 2 s: silent TCP peer is closed immediately without ever reaching PendingAdmissions.
            tokio::time::advance(Duration::from_millis(2)).await;
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(pending.active_count(), 0);
            assert!(rx.try_recv().is_err());
            let mut probe = [0u8; 1];
            let read_res = silent_client.read(&mut probe).await;
            assert!(
                matches!(read_res, Ok(0)),
                "silent TCP peer must observe EOF at 2 s first-byte deadline, got {read_res:?}"
            );

            // 2. Honest peer sending byte 0 before 2 s is admitted and preserves byte 0 through
            //    full 40-byte preamble verification and Hello delivery.
            let (mut honest_client, honest_server) = tokio::io::duplex(SEND_BUFFER_BYTES);
            let (hr, hw) = tokio::io::split(honest_server);
            let honest_ip: IpAddr = "198.51.100.11".parse().expect("ip");
            let honest_ctl = MockSocketControl::new(Some(honest_ip));
            accept_tx
                .send((hr, hw, honest_ctl.clone(), honest_ip))
                .expect("send honest");
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            let build_id = crate::test_config().build_id;
            let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id);
            let hello = encode_frame_to_vec(&ClientMsg::hello(Role::Bot, "fast", None)).unwrap();
            // Send byte 0 alone first, then the remaining 39 bytes + Hello after 500 ms.
            honest_client.write_all(&preamble[..1]).await.unwrap();
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(pending.active_count(), 1);
            let NetEvent::Connected(stream) = rx.try_recv().expect("honest peer admitted") else {
                panic!("expected Connected");
            };
            let inbound = crate::server::InboundBudget::default();
            let world_tick = Arc::new(AtomicU32::new(0));
            let live = LiveConnections::default();
            let terms = Terms {
                events: &tx,
                inbound: &inbound,
                idle_timeout: None,
                messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
                world_tick: &world_tick,
                live: &live,
                linger: &Linger::SERVED,
                build_id,
            };
            let conn = Connection::spawn(PlayerId(42), stream, &terms, &deadlines, HELLO_DEADLINE)
                .expect("spawn");
            tokio::time::advance(Duration::from_millis(500)).await;
            honest_client.write_all(&preamble[1..]).await.unwrap();
            honest_client.write_all(&hello).await.unwrap();
            let mut got_hello = false;
            for _ in 0..32 {
                if let Ok(NetEvent::Msg(PlayerId(42), queued)) = rx.try_recv() {
                    assert!(matches!(queued.into_message(), ClientMsg::Hello { .. }));
                    got_hello = true;
                    break;
                }
                tokio::task::yield_now().await;
            }
            assert!(got_hello, "byte 0 must be preserved across PrefixedRead");
            assert!(honest_ctl.nodelay_called());
            assert_eq!(honest_ctl.send_buffer_bytes(), SEND_BUFFER_BYTES);
            conn.abort();
            for _ in 0..16 {
                tokio::task::yield_now().await;
            }
            assert!(honest_ctl.reset_called());
            drop(conn);
        });
    }

    #[test]
    fn silent_tcp_slowloris_flood_cannot_block_honest_peer_or_pending_pool() {
        use crate::server::{MockSocketControl, PendingAdmissions, spawn_tcp_acceptor};

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        rt.block_on(async {
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let pending = PendingAdmissions::start_with_deadlines(&deadlines).expect("pending");
            let (tx, rx) = mpsc::channel();
            let (accept_tx, accept_rx) = tokio::sync::mpsc::unbounded_channel();
            spawn_tcp_acceptor(
                DuplexAcceptor { rx: accept_rx },
                tx,
                pending.clone(),
                &deadlines,
            )
            .expect("spawn tcp acceptor");

            // 4 attacker IPv4s x 16 silent sockets = 64 sockets filling the entire pre-admit table.
            let mut attackers = Vec::new();
            for src in 1..=4u8 {
                let ip: IpAddr = format!("203.0.113.{src}").parse().expect("ip");
                for _ in 0..crate::server::MAX_PER_IPV4 {
                    let (client, server) = tokio::io::duplex(256);
                    let (r, w) = tokio::io::split(server);
                    accept_tx
                        .send((r, w, MockSocketControl::new(Some(ip)), ip))
                        .expect("send attacker");
                    attackers.push(client);
                }
            }
            for _ in 0..16 {
                tokio::task::yield_now().await;
            }
            assert_eq!(
                pending.active_count(),
                0,
                "64 silent TCP attackers must hold zero PendingAdmissions slots"
            );

            // Honest 5th source evicts the oldest silent attacker and enters PendingAdmissions.
            let honest_ip: IpAddr = "198.51.100.99".parse().expect("ip");
            let (mut honest_client, honest_server) = tokio::io::duplex(256);
            let (hr, hw) = tokio::io::split(honest_server);
            accept_tx
                .send((hr, hw, MockSocketControl::new(Some(honest_ip)), honest_ip))
                .expect("send honest");
            honest_client.write_all(b"D").await.unwrap();
            for _ in 0..16 {
                tokio::task::yield_now().await;
            }
            assert_eq!(pending.active_count(), 1);
            assert!(matches!(rx.try_recv(), Ok(NetEvent::Connected(_))));
            drop(attackers);
        });
    }
}

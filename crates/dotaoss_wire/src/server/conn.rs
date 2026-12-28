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
    ClientMsg, PlayerId, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_frame_to_vec, encode_preamble,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};

use super::admission_deadlines::{DriverRuntime, TaskClock, TaskObserver, spawn_tracked};
use super::inbound::{PeerBudget, Refused, Standing};
use super::listeners::{AcceptErrors, AcceptExit, ListenerFailure};
use super::outbox::{SentSignal, Write, Writer};
use super::socket_control::{Accepted, Acceptor, SocketControl, read_first_byte, split_tcp};
use super::ws::{HandshakeRelease, HandshakeTable};
use crate::MonoTime;
use crate::frame::FrameError;
use crate::server::{
    AdmissionDeadline, AdmissionDeadlines, Allowance, Breach, FrameStream, Linger, Outbox,
    OutboxReader, Parting, ReadEnd, SpawnContext, groups,
};
use state::InboundPermit;

/// How long a newly accepted TCP peer has to send its first byte before its pre-admission slot
/// closes: as long as a WebSocket peer.
pub const TCP_FIRST_BYTE_DEADLINE: Duration = Duration::from_secs(2);

/// Maximum raw bytes drained after a peer has been let go before cutting off its reader.
/// Matches 64 queued messages of maximum size, preserving clean EOF delivery for honest peers
/// while preventing a refused peer from burning the shared I/O thread for the full linger.
pub(super) const MAX_LET_GO_DRAIN_BYTES: usize = 64 * 1024;

/// Consuming per-state connection protocol machine shared by TCP, WebSocket, and in-memory
/// drivers.
///
/// Until the host lets the peer in, the state itself carries the cutoff by which the connection
/// ends, whatever the peer and the host do. Before its Hello nothing of the peer's gets through,
/// and what it says between the Hello and the welcome is marked as early. `receive` and `expire`
/// are total.
pub(crate) mod state {
    use dotaoss_proto::{
        ClientMsg, MAX_CLIENT_PAYLOAD_LEN, PREAMBLE_LEN, PreambleAccumulator, PreambleError,
        PreambleStep, WIRE_PREAMBLE_MAGIC, decode_payload,
    };

    use super::MAX_LET_GO_DRAIN_BYTES;
    use crate::MonoTime;
    use crate::frame::{Decoder, payload};
    use crate::server::{Allowance, Breach, ReadEnd};

    /// Why a connection reached its terminal closed state.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CloseReason {
        /// Peer hung up, idle timeout elapsed, cutoff/drain deadline expired, or pre-Hello non-Hello.
        Gone,
        /// Peer violated framing, build preamble, rate limit, or inbound queue cap.
        Breach(Breach),
    }

    impl From<ReadEnd> for CloseReason {
        fn from(end: ReadEnd) -> Self {
            match end {
                ReadEnd::Gone => Self::Gone,
                ReadEnd::Breach(breach) => Self::Breach(breach),
            }
        }
    }

    impl From<CloseReason> for ReadEnd {
        fn from(reason: CloseReason) -> Self {
            match reason {
                CloseReason::Gone => Self::Gone,
                CloseReason::Breach(breach) => Self::Breach(breach),
            }
        }
    }

    /// Proof that the host gave the connection a seat. Only [`Seated`] has one to hand out, and
    /// the receipt of an order takes it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct InboundPermit(());

    /// Cuts the bytes of a peer with our build into frames, and holds it to its rate.
    struct Frames {
        decoder: Decoder<MAX_CLIENT_PAYLOAD_LEN>,
        rate: Allowance,
    }

    impl Frames {
        fn new(rate: Allowance) -> Self {
            Self {
                decoder: Decoder::default(),
                rate,
            }
        }

        /// The message in one complete length-prefixed frame.
        fn message(
            &mut self,
            now: MonoTime,
            frame: &[u8],
            decode: impl FnOnce(&[u8]) -> Result<ClientMsg, ()>,
        ) -> Result<ClientMsg, CloseReason> {
            if !self.rate.take(now) {
                return Err(CloseReason::Breach(Breach::Flood));
            }
            let body = payload::<MAX_CLIENT_PAYLOAD_LEN>(frame).map_err(ReadEnd::from)?;
            decode(body).map_err(|()| CloseReason::Breach(Breach::Undecodable))
        }
    }

    /// Phase 1: waiting for the 40-byte raw wire preamble before any frame is decoded.
    pub struct AwaitPreamble {
        acc: PreambleAccumulator,
        cutoff: MonoTime,
        rate: Allowance,
    }

    /// Result of feeding bytes into [`AwaitPreamble::feed`].
    pub enum PreambleTransition {
        Pending(AwaitPreamble),
        Ready(AwaitHello),
    }

    impl AwaitPreamble {
        #[must_use]
        pub fn new(build_id: [u8; 32], cutoff: MonoTime, rate: Allowance) -> Self {
            Self {
                acc: PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, build_id),
                cutoff,
                rate,
            }
        }

        /// Consumes bytes toward the 40-byte build preamble.
        pub fn feed(
            mut self,
            now: MonoTime,
            bytes: &mut &[u8],
        ) -> Result<PreambleTransition, CloseReason> {
            if now >= self.cutoff {
                return Err(CloseReason::Gone);
            }
            match self.acc.feed(bytes) {
                Ok(PreambleStep::NeedMore) => Ok(PreambleTransition::Pending(self)),
                Ok(PreambleStep::Complete) => Ok(PreambleTransition::Ready(AwaitHello::new(
                    self.cutoff,
                    self.rate,
                ))),
                Err(PreambleError::BuildMismatch { theirs, .. }) => {
                    Err(CloseReason::Breach(Breach::BuildMismatch { theirs }))
                }
                Err(PreambleError::BadMagic(_)) => Err(CloseReason::Breach(Breach::Unframed)),
            }
        }
    }

    /// Phase 2: preamble verified; waiting for `ClientMsg::Hello`, and closed by anything else.
    pub struct AwaitHello {
        cutoff: MonoTime,
        frames: Frames,
    }

    impl AwaitHello {
        pub(crate) fn new(cutoff: MonoTime, rate: Allowance) -> Self {
            Self {
                cutoff,
                frames: Frames::new(rate),
            }
        }

        /// The Hello has come, and the host is told.
        #[must_use]
        pub fn hello(self) -> AwaitWelcome {
            AwaitWelcome {
                cutoff: self.cutoff,
                frames: self.frames,
            }
        }
    }

    /// Phase 3: the host has the peer's Hello and has not decided on it yet.
    pub struct AwaitWelcome {
        cutoff: MonoTime,
        frames: Frames,
    }

    /// Phase 4a: let in without a seat, as a spectator or a referee.
    pub struct Greeted {
        frames: Frames,
    }

    /// Phase 4b: let in with a seat.
    pub struct Seated {
        frames: Frames,
        permit: InboundPermit,
    }

    /// The number the sender gave an order, of any kind, which its receipt repeats.
    pub(super) const fn order_seq(msg: &ClientMsg) -> Option<u32> {
        match msg {
            ClientMsg::Order { seq, .. }
            | ClientMsg::SeatOrder { seq, .. }
            | ClientMsg::Cheat { seq, .. } => Some(*seq),
            _ => None,
        }
    }

    /// Observable output produced by one step of [`Conn::receive`] or [`Conn::receive_frame`].
    #[derive(Debug)]
    pub enum ConnEvent {
        /// Peer sent `ClientMsg::Probe { id }`; answer urgently with `ServerMsg::Echo { id }`.
        Echo { id: u32 },
        /// The peer's Hello, for the host to decide on.
        Hello(ClientMsg),
        /// Sent behind the Hello and ahead of the welcome: the host hears it once it has let the
        /// peer in, and not before.
        Early(ClientMsg),
        /// From a peer the host has let in.
        Message(ClientMsg),
        /// Connection transitioned to terminal `Closed(reason)`.
        Closed(CloseReason),
    }

    /// Canonical consuming typestate connection core shared by TCP, WebSocket, and in-memory
    /// drivers.
    pub enum Conn {
        AwaitPreamble(AwaitPreamble),
        AwaitHello(AwaitHello),
        AwaitWelcome(AwaitWelcome),
        Greeted(Greeted),
        Seated(Seated),
        Draining { until: MonoTime, drained: usize },
        Closed(CloseReason),
    }

    fn closed(reason: CloseReason) -> (Conn, Option<ConnEvent>) {
        (Conn::Closed(reason), Some(ConnEvent::Closed(reason)))
    }

    impl Conn {
        /// Starts a connection that is over by `cutoff` unless the host lets the peer in.
        #[must_use]
        pub fn new(build_id: [u8; 32], cutoff: MonoTime, rate: Allowance) -> Self {
            Self::AwaitPreamble(AwaitPreamble::new(build_id, cutoff, rate))
        }

        /// When the connection ends at the latest: at its cutoff until the peer is let in, and
        /// where its draining ends once it is let go.
        #[must_use]
        pub const fn deadline(&self) -> Option<MonoTime> {
            match self {
                Self::AwaitPreamble(AwaitPreamble { cutoff, .. })
                | Self::AwaitHello(AwaitHello { cutoff, .. })
                | Self::AwaitWelcome(AwaitWelcome { cutoff, .. }) => Some(*cutoff),
                Self::Draining { until, .. } => Some(*until),
                Self::Greeted(_) | Self::Seated(_) | Self::Closed(_) => None,
            }
        }

        fn is_overdue(&self, now: MonoTime) -> bool {
            self.deadline().is_some_and(|deadline| now >= deadline)
        }

        #[must_use]
        pub const fn is_closed(&self) -> bool {
            matches!(self, Self::Closed(_))
        }

        /// Whether the host has let the peer in, and not let it go since.
        #[cfg(any(test, feature = "test-support"))]
        #[must_use]
        pub const fn is_welcomed(&self) -> bool {
            matches!(self, Self::Greeted(_) | Self::Seated(_))
        }

        #[must_use]
        pub const fn is_awaiting_preamble(&self) -> bool {
            matches!(self, Self::AwaitPreamble(_))
        }

        #[cfg(any(test, feature = "test-support"))]
        #[must_use]
        pub const fn is_awaiting_hello(&self) -> bool {
            matches!(self, Self::AwaitHello(_))
        }

        #[cfg(any(test, feature = "test-support"))]
        #[must_use]
        pub const fn is_awaiting_welcome(&self) -> bool {
            matches!(self, Self::AwaitWelcome(_))
        }

        #[must_use]
        pub const fn is_draining(&self) -> bool {
            matches!(self, Self::Draining { .. })
        }

        /// The proof of the peer's seat, if it has one.
        #[must_use]
        pub const fn permit(&self) -> Option<InboundPermit> {
            match self {
                Self::Seated(seated) => Some(seated.permit),
                _ => None,
            }
        }

        /// Total consuming timer transition: closes any state whose deadline is at or before
        /// `now`.
        #[must_use]
        pub fn expire(self, now: MonoTime) -> Self {
            if self.is_overdue(now) {
                Self::Closed(CloseReason::Gone)
            } else {
                self
            }
        }

        /// The server lets the peer go, and reads on until `until` at most for it to hang up. A
        /// deadline there was stays: being let go gives nobody more time.
        #[must_use]
        pub fn enter_draining(self, until: MonoTime) -> Self {
            let drained = match self {
                Self::Closed(_) => return self,
                Self::Draining { drained, .. } => drained,
                _ => 0,
            };
            let until = self
                .deadline()
                .map_or(until, |deadline| deadline.min(until));
            Self::Draining { until, drained }
        }

        /// The host lets the peer in without a seat. It may do so unasked, ahead of the Hello.
        #[must_use]
        pub fn greet(self) -> Self {
            match self {
                Self::AwaitHello(AwaitHello { frames, .. })
                | Self::AwaitWelcome(AwaitWelcome { frames, .. }) => {
                    Self::Greeted(Greeted { frames })
                }
                other => other,
            }
        }

        /// The host gives the peer a seat, whether it had let it in before or not.
        #[must_use]
        pub fn seat(self) -> Self {
            match self {
                Self::AwaitHello(AwaitHello { frames, .. })
                | Self::AwaitWelcome(AwaitWelcome { frames, .. })
                | Self::Greeted(Greeted { frames }) => Self::Seated(Seated {
                    frames,
                    permit: InboundPermit(()),
                }),
                other => other,
            }
        }

        /// Enters bounded draining after a build-preamble mismatch so the server's writer can
        /// flush its own 40-byte preamble and close cleanly without a TCP RST from unread
        /// pipelined client frames.
        #[must_use]
        pub fn drain_after_mismatch(cutoff: Option<MonoTime>) -> Self {
            Self::Draining {
                until: cutoff.unwrap_or(MonoTime(u64::MAX)),
                drained: 0,
            }
        }

        /// Transitions unconditionally to [`Self::Closed`].
        #[must_use]
        pub fn close(self, reason: CloseReason) -> Self {
            match self {
                Self::Closed(existing) => Self::Closed(existing),
                _ => Self::Closed(reason),
            }
        }

        /// Charges `count` bytes into `Draining` (for WebSocket non-binary control/text frames
        /// received after the server let the peer go).
        pub fn drain_bytes(self, now: MonoTime, count: usize) -> (Self, Option<ConnEvent>) {
            if self.is_overdue(now) {
                return closed(CloseReason::Gone);
            }
            let Self::Draining { until, drained } = self else {
                return (self, None);
            };
            let drained = drained.saturating_add(count);
            if drained > MAX_LET_GO_DRAIN_BYTES {
                return closed(CloseReason::Gone);
            }
            (Self::Draining { until, drained }, None)
        }

        /// Total consuming TCP byte-stream step: verifies preamble and decodes at most one frame.
        pub fn receive(self, now: MonoTime, bytes: &mut &[u8]) -> (Self, Option<ConnEvent>) {
            if self.is_overdue(now) {
                return closed(CloseReason::Gone);
            }
            match self {
                Self::Closed(_) => (self, None),
                Self::Draining { .. } => {
                    let count = bytes.len();
                    *bytes = &[];
                    self.drain_bytes(now, count)
                }
                _ if bytes.is_empty() => (self, None),
                Self::AwaitPreamble(state) => match state.feed(now, bytes) {
                    Ok(PreambleTransition::Pending(next)) => (Self::AwaitPreamble(next), None),
                    Ok(PreambleTransition::Ready(next)) => (Self::AwaitHello(next), None),
                    Err(reason) => closed(reason),
                },
                other => other.receive_next_tcp_frame(now, bytes),
            }
        }

        /// What cuts the peer's bytes into frames, once its build is known to be ours.
        fn frames(&mut self) -> Option<&mut Frames> {
            match self {
                Self::AwaitHello(AwaitHello { frames, .. })
                | Self::AwaitWelcome(AwaitWelcome { frames, .. })
                | Self::Greeted(Greeted { frames })
                | Self::Seated(Seated { frames, .. }) => Some(frames),
                Self::AwaitPreamble(_) | Self::Draining { .. } | Self::Closed(_) => None,
            }
        }

        fn receive_next_tcp_frame(
            mut self,
            now: MonoTime,
            bytes: &mut &[u8],
        ) -> (Self, Option<ConnEvent>) {
            let Some(frames) = self.frames() else {
                return (self, None);
            };
            match frames.decoder.next(bytes) {
                Ok(Some(frame)) => self.receive_frame(now, &frame),
                Ok(None) => (self, None),
                Err(error) => closed(ReadEnd::from(error).into()),
            }
        }

        /// Total consuming WebSocket binary message step: enforces the exact 40-byte preamble
        /// message rule in `AwaitPreamble` and single-frame length-prefix matching thereafter.
        pub fn receive_ws_binary(self, now: MonoTime, bytes: &[u8]) -> (Self, Option<ConnEvent>) {
            if self.is_overdue(now) {
                return closed(CloseReason::Gone);
            }
            match self {
                Self::Closed(_) => (self, None),
                Self::Draining { .. } => self.drain_bytes(now, bytes.len().max(64)),
                Self::AwaitPreamble(state) => {
                    if bytes.len() != PREAMBLE_LEN {
                        return closed(CloseReason::Breach(Breach::Unframed));
                    }
                    let mut rest = bytes;
                    match state.feed(now, &mut rest) {
                        Ok(PreambleTransition::Ready(next)) if rest.is_empty() => {
                            (Self::AwaitHello(next), None)
                        }
                        Ok(PreambleTransition::Ready(_) | PreambleTransition::Pending(_)) => {
                            closed(CloseReason::Breach(Breach::Unframed))
                        }
                        Err(reason) => closed(reason),
                    }
                }
                other => {
                    if payload::<MAX_CLIENT_PAYLOAD_LEN>(bytes).is_err() {
                        return closed(CloseReason::Breach(Breach::Unframed));
                    }
                    other.receive_frame(now, bytes)
                }
            }
        }

        /// Decodes one complete length-prefixed frame (rate-checked + postcard-decoded) and
        /// advances the typestate machine.
        pub fn receive_frame(self, now: MonoTime, frame: &[u8]) -> (Self, Option<ConnEvent>) {
            self.receive_frame_with(now, frame, |body| {
                decode_payload::<ClientMsg>(body).map_err(|_| ())
            })
        }

        /// [`Self::receive_frame`] with a payload decoder of the caller's: the proofs decode to any
        /// message, or to none.
        pub(crate) fn receive_frame_with(
            mut self,
            now: MonoTime,
            frame: &[u8],
            decode: impl FnOnce(&[u8]) -> Result<ClientMsg, ()>,
        ) -> (Self, Option<ConnEvent>) {
            if self.is_overdue(now) {
                return closed(CloseReason::Gone);
            }
            let Some(frames) = self.frames() else {
                return (self, None);
            };
            match frames.message(now, frame, decode) {
                Ok(msg) => self.step_decoded(msg),
                Err(reason) => closed(reason),
            }
        }

        /// Pure typestate dispatch for an already-decoded [`ClientMsg`].
        pub(crate) fn step_decoded(self, msg: ClientMsg) -> (Self, Option<ConnEvent>) {
            match (self, msg) {
                (conn @ (Self::AwaitPreamble(_) | Self::Draining { .. } | Self::Closed(_)), _) => {
                    (conn, None)
                }
                (conn, ClientMsg::Pong) => (conn, None),
                (conn, ClientMsg::Probe { id }) => (conn, Some(ConnEvent::Echo { id })),
                (Self::AwaitHello(state), hello @ ClientMsg::Hello { .. }) => (
                    Self::AwaitWelcome(state.hello()),
                    Some(ConnEvent::Hello(hello)),
                ),
                (Self::AwaitHello(_), _) => closed(CloseReason::Gone),
                (conn @ Self::AwaitWelcome(_), msg) => (conn, Some(ConnEvent::Early(msg))),
                (conn @ (Self::Greeted(_) | Self::Seated(_)), msg) => {
                    (conn, Some(ConnEvent::Message(msg)))
                }
            }
        }
    }
}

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
        let opened = deadlines.now()?;
        let hello_deadline = opened.checked_add(hello_window).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "hello deadline overflows")
        })?;
        let hard_after = hello_window
            .checked_add(super::STRANGER_CLOSE_GRACE)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "close deadline overflows")
            })?;
        let cutoff = opened.checked_add(hard_after).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "close deadline overflows")
        })?;
        let (outbox, outbox_reader, sent) = Outbox::pair(terms.linger);
        let budget = terms.inbound.peer(terms.idle_timeout);
        let (abort_tx, abort_rx) = watch::channel(false);
        let abort_tx = Arc::new(abort_tx);

        // Normally the server sends a graceful close at the Hello deadline. A peer that will
        // not read it, or a paused server, cannot extend the socket's lifetime indefinitely: the
        // reader stops at the cutoff by itself, and this ends whatever waits meanwhile, the writer
        // for the peer or the reader for the host.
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
        let receiver = Receiver::new(
            id,
            terms,
            (opened, cutoff),
            &ticks_sent,
            &budget,
            outbox.clone(),
        );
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
        let mut receiver = Receiver::new(
            id,
            terms,
            (now, hello_deadline),
            &ticks_sent,
            &budget,
            outbox.clone(),
        );
        let state = receiver.take_conn(terms.build_id);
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
            state,
            receiver,
            outbox_reader,
            writer: Writer::new(now),
            idle_timeout: terms.idle_timeout,
            last_read: now,
            now,
            hello: Some(hello),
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

/// The input adapter bridging [`state::Conn`] to the server's bounded inbound queue and outbox.
pub(crate) struct Receiver {
    pub(crate) id: PlayerId,
    opened: MonoTime,
    /// When the connection ends at the latest, unless the host lets the peer in.
    cutoff: MonoTime,
    initial_allowance: Option<Allowance>,
    pub(super) budget: Arc<PeerBudget>,
    pub(crate) outbox: Outbox,
    world_tick: Arc<AtomicU32>,
}

impl Receiver {
    fn new(
        id: PlayerId,
        terms: &Terms<'_>,
        window: (MonoTime, MonoTime),
        sent: &Arc<AtomicU32>,
        budget: &Arc<PeerBudget>,
        outbox: Outbox,
    ) -> Self {
        let (opened, cutoff) = window;
        Self {
            id,
            opened,
            cutoff,
            initial_allowance: Some(Allowance::new(
                terms.messages_per_sec,
                Arc::clone(sent),
                opened,
            )),
            budget: Arc::clone(budget),
            outbox,
            world_tick: Arc::clone(terms.world_tick),
        }
    }

    fn take_allowance(&mut self) -> Allowance {
        self.initial_allowance.take().unwrap_or_else(|| {
            Allowance::new(
                super::DEFAULT_MESSAGES_PER_SEC,
                Arc::new(AtomicU32::new(0)),
                self.opened,
            )
        })
    }

    /// Builds the canonical [`state::Conn`] starting in `AwaitPreamble`.
    pub(crate) fn take_conn(&mut self, build_id: [u8; 32]) -> state::Conn {
        let rate = self.take_allowance();
        state::Conn::new(build_id, self.cutoff, rate)
    }

    /// Builds a [`state::Conn`] starting directly in `AwaitHello` (for test `ControlledStream`).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn take_conn_awaiting_hello(&mut self) -> state::Conn {
        let rate = self.take_allowance();
        state::Conn::AwaitHello(state::AwaitHello::new(self.cutoff, rate))
    }

    /// Applies any host promotion (`greet`/`seat`) or server-side close to `conn`.
    pub(crate) fn sync_conn(&self, conn: state::Conn) -> state::Conn {
        if self.budget.is_closed() {
            // One never let in keeps its cutoff. How long any other is read on is for the writer
            // to say, which hangs up and lingers: the end of the match has no bound at all.
            return conn.enter_draining(MonoTime(u64::MAX));
        }
        match self.budget.standing() {
            Standing::Handshake => conn,
            Standing::Unseated => conn.greet(),
            Standing::Seated => conn.seat(),
        }
    }

    /// Hands the host a message that has its place in the queue, and answers the order of a seated
    /// peer with its receipt. False once the host is gone.
    fn finish_delivery(
        &self,
        queued: super::QueuedClientMessage,
        receipt: Option<(u32, InboundPermit)>,
        now: impl FnOnce() -> MonoTime,
        deliver: impl FnOnce(NetEvent) -> bool,
    ) -> bool {
        if !deliver(NetEvent::Msg(self.id, queued)) {
            return false;
        }
        if let Some((seq, _seated)) = receipt {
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

    /// Synchronous message delivery for in-memory [`Conn`], which waits for nothing: a message
    /// ahead of the welcome, or past the room there is, ends the connection.
    fn deliver_sync(
        &self,
        msg: ClientMsg,
        permit: Option<InboundPermit>,
        now: MonoTime,
    ) -> Result<Option<NetEvent>, ReadEnd> {
        let order = state::order_seq(&msg);
        let queued = match self.budget.queue(msg) {
            Ok(queued) => queued,
            Err(Refused::PeerBacklog) => return Err(ReadEnd::Breach(Breach::InputBacklog)),
            Err(Refused::TimedOut) => return Err(ReadEnd::Gone),
            Err(Refused::Closed) => return Ok(None),
        };
        let mut delivered = None;
        self.finish_delivery(
            queued,
            order.zip(permit),
            || now,
            |event| {
                delivered = Some(event);
                true
            },
        );
        Ok(delivered)
    }

    /// Asynchronous handling of one [`state::ConnEvent`] for TCP and WebSocket reader tasks. A
    /// message waits here for its place in the queue, and one ahead of the welcome for the
    /// welcome first. The wait ends when the connection does.
    pub(crate) async fn handle_event_async(
        &self,
        conn: state::Conn,
        event: state::ConnEvent,
        now: impl Fn() -> MonoTime,
        deliver: impl FnOnce(NetEvent) -> bool,
    ) -> Result<state::Conn, ReadEnd> {
        let msg = match event {
            state::ConnEvent::Echo { id } => {
                self.urgent(ServerMsg::Echo { id });
                return Ok(conn);
            }
            state::ConnEvent::Closed(reason) => return Err(reason.into()),
            state::ConnEvent::Hello(msg)
            | state::ConnEvent::Early(msg)
            | state::ConnEvent::Message(msg) => msg,
        };
        let order = state::order_seq(&msg);
        let queued = match self.budget.queue_async(msg).await {
            Ok(queued) => queued,
            Err(Refused::PeerBacklog) => return Err(ReadEnd::Breach(Breach::InputBacklog)),
            Err(Refused::TimedOut) => return Err(ReadEnd::Gone),
            Err(Refused::Closed) => return Ok(conn.enter_draining(MonoTime(u64::MAX))),
        };
        // The host may have let the peer in meanwhile, or given it a seat.
        let conn = self.sync_conn(conn);
        let receipt = order.zip(conn.permit());
        if self.finish_delivery(queued, receipt, now, deliver) {
            Ok(conn)
        } else {
            Ok(conn.enter_draining(MonoTime(u64::MAX)))
        }
    }

    pub(crate) fn urgent(&self, msg: ServerMsg) {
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

/// Generic TCP/duplex stream spawner parameterized over async read/write halves. Used by both
/// live TCP sockets and deterministic `tokio::io::duplex` streams.
pub(crate) fn spawn_stream<R, W>(
    read: R,
    write: W,
    control: SocketControl,
    ctx: SpawnContext,
) -> io::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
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

fn spawn_stream_inner<R, W>(
    read: R,
    write: W,
    control: SocketControl,
    ctx: SpawnContext,
    #[cfg(test)] on_read_exit: Option<Sender<()>>,
) where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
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
    let (read_half, write_half, control) = split_tcp(tcp);
    spawn_stream_inner(read_half, write_half, control, ctx, on_read_exit);
}

/// Generic framed TCP stream over arbitrary async halves and their [`SocketControl`].
pub(crate) struct GenericTcpStream<R, W> {
    read: R,
    write: W,
    control: SocketControl,
}

impl<R, W> GenericTcpStream<R, W> {
    pub fn new(read: R, write: W, control: SocketControl) -> Self {
        Self {
            read,
            write,
            control,
        }
    }
}

impl<R, W> FrameStream for GenericTcpStream<R, W>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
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
        let (read_half, write_half, control) = split_tcp(*self);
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
        let (read_half, write_half, control) = split_tcp(tcp);
        spawn_stream(read_half, write_half, control, ctx)
    }
}

async fn read_chunk_guarded<R: AsyncRead + Unpin>(
    reader: &mut R,
    buf: &mut [u8],
    idle_timeout: Option<Duration>,
    state_deadline: Option<Duration>,
    shut_read: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
) -> Result<usize, ReadEnd> {
    if *abort_rx.borrow() || *shut_read.borrow() {
        return Err(ReadEnd::Gone);
    }
    let effective = match (idle_timeout, state_deadline) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    let has_timeout = effective.is_some();
    let timeout = tokio::time::sleep(effective.unwrap_or(Duration::ZERO));
    tokio::pin!(timeout);
    tokio::select! {
        biased;
        _ = wait_true(shut_read) => Err(ReadEnd::Gone),
        _ = wait_true(abort_rx) => Err(ReadEnd::Gone),
        result = reader.read(buf) => match result {
            Ok(0) | Err(_) => Err(ReadEnd::Gone),
            Ok(n) => Ok(n),
        },
        _ = &mut timeout, if has_timeout => Err(ReadEnd::Gone),
    }
}

async fn tcp_read_task<R: AsyncRead + Unpin>(
    mut read_half: R,
    events: Sender<NetEvent>,
    mut receiver: Receiver,
    params: TcpTaskParams,
    mut abort_rx: watch::Receiver<bool>,
    mut shut_read: watch::Receiver<bool>,
) {
    let idle_timeout = params.idle_timeout;
    let clock = params.clock;
    let mut conn = receiver.take_conn(params.build_id);
    let mut buf = [0u8; 4096];
    let mut reported_breach = false;

    let end = 'outer: loop {
        let now = clock.now();
        conn = receiver.sync_conn(conn).expire(now);
        if let state::Conn::Closed(reason) = conn {
            break reason.into();
        }
        let state_wait = conn
            .deadline()
            .map(|due| due.saturating_duration_since(now));
        let n = match read_chunk_guarded(
            &mut read_half,
            &mut buf,
            idle_timeout,
            state_wait,
            &mut shut_read,
            &mut abort_rx,
        )
        .await
        {
            Ok(n) => n,
            Err(end) => break end,
        };
        let mut slice = buf.get(..n).unwrap_or_default();
        while !slice.is_empty() {
            let before = slice.len();
            let step_now = clock.now();
            conn = receiver.sync_conn(conn).expire(step_now);
            if let state::Conn::Closed(reason) = conn {
                break 'outer reason.into();
            }
            let cutoff = conn.deadline();
            let (next_conn, event) = conn.receive(step_now, &mut slice);
            conn = receiver.sync_conn(next_conn);
            if let Some(event) = event {
                match receiver
                    .handle_event_async(conn, event, || clock.now(), |ev| events.send(ev).is_ok())
                    .await
                {
                    Ok(next) => conn = next,
                    Err(ReadEnd::Breach(Breach::BuildMismatch { theirs })) => {
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "server event loop may already have exited and dropped its receiver"
                        )]
                        let _ = events.send(NetEvent::Breached(
                            receiver.id,
                            Breach::BuildMismatch { theirs },
                        ));
                        reported_breach = true;
                        conn = state::Conn::drain_after_mismatch(cutoff);
                    }
                    Err(end) => break 'outer end,
                }
            } else if slice.len() == before {
                break;
            }
        }
    };
    if reported_breach {
        receiver.outbox.reader_ended();
    } else {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "server event loop may already have exited and dropped its receiver"
        )]
        let _ = events.send(receiver.end(end));
    }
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
            open = outbox.take_in(), if *rx_open => {
                *rx_open = open;
                if outbox.is_aborted() {
                    return false;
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

async fn tcp_write_task<W: AsyncWrite + Unpin>(
    mut write_half: W,
    control: SocketControl,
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
                    open = outbox.take_in(), if rx_open => rx_open = open,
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

fn finish_tcp_write_abort<W>(
    write_half: W,
    control: &SocketControl,
    outbox: &OutboxReader,
    abort_rx: &watch::Receiver<bool>,
    shut_read_tx: &watch::Sender<bool>,
) {
    if outbox.is_aborted() || *abort_rx.borrow() {
        control.reset_on_close();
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
    state: state::Conn,
    receiver: Receiver,
    outbox_reader: OutboxReader,
    writer: Writer,
    idle_timeout: Option<Duration>,
    last_read: MonoTime,
    now: MonoTime,
    hello: Option<Arc<HelloWindow>>,
    bytes: Vec<u8>,
    written: usize,
    closed: bool,
}

impl Conn {
    pub fn id(&self) -> PlayerId {
        self.receiver.id
    }

    fn take_state(&mut self) -> state::Conn {
        std::mem::replace(
            &mut self.state,
            state::Conn::Closed(state::CloseReason::Gone),
        )
    }

    fn sync_state(&mut self) {
        let current = self.take_state();
        self.state = self.receiver.sync_conn(current);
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
        self.sync_state();
        self.last_read = now;
        let mut event = None;
        if self.state.is_awaiting_preamble() {
            (self.state, event) = self.take_state().receive(now, bytes);
            self.sync_state();
        }
        // The preamble is no frame: what is behind it is still to be read.
        if event.is_none() && !bytes.is_empty() {
            (self.state, event) = self.take_state().receive(now, bytes);
        }
        let delivered = match event? {
            state::ConnEvent::Echo { id } => {
                self.receiver.urgent(ServerMsg::Echo { id });
                return None;
            }
            state::ConnEvent::Closed(reason) => Err(reason.into()),
            state::ConnEvent::Hello(msg)
            | state::ConnEvent::Early(msg)
            | state::ConnEvent::Message(msg) => {
                self.receiver.deliver_sync(msg, self.state.permit(), now)
            }
        };
        match delivered {
            Ok(event) => event,
            Err(end) => self.end(end),
        }
    }

    fn end(&mut self, end: ReadEnd) -> Option<NetEvent> {
        self.state = self.take_state().close(end.into());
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
            .then(|| self.state.deadline())
            .flatten();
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
        self.sync_state();
        if now < self.now || self.expires().is_some_and(|deadline| now >= deadline) {
            return self.disconnect();
        }
        self.state = self.take_state().expire(now);
        if self.state.is_closed() {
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
    let mut errors = AcceptErrors::of("tcp");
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
                    Err(error) => {
                        errors.retry(error).await?;
                        continue;
                    }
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
    pub fn advance(&self, by: Duration) {
        let (done, advanced) = std::sync::mpsc::sync_channel(0);
        self.0
            .send(ControlledRead::Advance(by, done))
            .expect("controlled transport reader is open");
        advanced.recv().expect("the simulated read clock advanced");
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
                            open = outbox.take_in(), if rx_open => rx_open = open,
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
            let mut conn = receiver.take_conn_awaiting_hello();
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
                        conn = receiver.sync_conn(conn);
                        if conn.is_draining() {
                            continue;
                        }
                        let (next_conn, event) = conn.receive_frame(clock.now(), &frame);
                        conn = receiver.sync_conn(next_conn);
                        if let Some(event) = event {
                            match receiver
                                .handle_event_async(
                                    conn,
                                    event,
                                    || clock.now(),
                                    |ev| events.send(ev).is_ok(),
                                )
                                .await
                            {
                                Ok(next) => conn = next,
                                Err(end) => break end,
                            }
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
            SocketControl,
            IpAddr,
        )>,
    }

    impl Acceptor for DuplexAcceptor {
        type Read = tokio::io::ReadHalf<tokio::io::DuplexStream>;
        type Write = tokio::io::WriteHalf<tokio::io::DuplexStream>;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write>> {
            match self.rx.recv().await {
                Some((r, w, c, ip)) => Ok(Accepted::Stream(r, w, c, ip)),
                None => Ok(Accepted::Closed),
            }
        }
    }

    #[test]
    fn tcp_first_byte_deadline_closes_silent_peers_promptly_without_pending_slot() {
        use crate::server::{PendingAdmissions, SEND_BUFFER_BYTES, spawn_tcp_acceptor};
        use dotaoss_proto::Role;
        use futures_util::FutureExt;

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
                .send((sr, sw, SocketControl::new(Some(silent_ip)), silent_ip))
                .expect("send silent");
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(
                pending.active_count().await,
                0,
                "silent TCP peer must not occupy a pending admission slot before byte 0"
            );
            assert!(rx.try_recv().is_err());

            // Just before 2 s: the server still waits for its first byte, and the peer sees no EOF.
            let mut probe = [0u8; 1];
            tokio::time::advance(Duration::from_millis(1999)).await;
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(pending.active_count().await, 0);
            assert!(rx.try_recv().is_err());
            let early = silent_client.read(&mut probe).now_or_never();
            assert!(early.is_none(), "closed ahead of its deadline: {early:?}");

            // At 2 s it is closed without ever reaching PendingAdmissions.
            tokio::time::advance(Duration::from_millis(1)).await;
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(pending.active_count().await, 0);
            assert!(rx.try_recv().is_err());
            let read_res = silent_client.read(&mut probe).now_or_never();
            assert!(
                matches!(read_res, Some(Ok(0))),
                "silent TCP peer must observe EOF at 2 s first-byte deadline, got {read_res:?}"
            );

            // 2. Honest peer sending byte 0 before 2 s is admitted and preserves byte 0 through
            //    full 40-byte preamble verification and Hello delivery.
            let (mut honest_client, honest_server) = tokio::io::duplex(SEND_BUFFER_BYTES);
            let (hr, hw) = tokio::io::split(honest_server);
            let honest_ip: IpAddr = "198.51.100.11".parse().expect("ip");
            let honest_ctl = SocketControl::new(Some(honest_ip));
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
            assert_eq!(pending.active_count().await, 1);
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
            conn.abort();
            for _ in 0..16 {
                tokio::task::yield_now().await;
            }
            assert!(honest_ctl.resets());
            drop(conn);
        });
    }

    #[test]
    fn silent_tcp_slowloris_flood_cannot_block_honest_peer_or_pending_pool() {
        use crate::server::{PendingAdmissions, spawn_tcp_acceptor};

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
                        .send((r, w, SocketControl::new(Some(ip)), ip))
                        .expect("send attacker");
                    attackers.push(client);
                }
            }
            for _ in 0..16 {
                tokio::task::yield_now().await;
            }
            assert_eq!(
                pending.active_count().await,
                0,
                "64 silent TCP attackers must hold zero PendingAdmissions slots"
            );

            // Honest 5th source evicts the oldest silent attacker and enters PendingAdmissions.
            let honest_ip: IpAddr = "198.51.100.99".parse().expect("ip");
            let (mut honest_client, honest_server) = tokio::io::duplex(256);
            let (hr, hw) = tokio::io::split(honest_server);
            accept_tx
                .send((hr, hw, SocketControl::new(Some(honest_ip)), honest_ip))
                .expect("send honest");
            honest_client.write_all(b"D").await.unwrap();
            for _ in 0..16 {
                tokio::task::yield_now().await;
            }
            assert_eq!(pending.active_count().await, 1);
            assert!(matches!(rx.try_recv(), Ok(NetEvent::Connected(_))));
            drop(attackers);
        });
    }

    /// Runs on one thread and a clock that only the test moves.
    fn paused(test: impl Future<Output = ()>) {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime")
            .block_on(test);
    }

    /// Lets every task that can go on do so.
    async fn settle() {
        for _ in 0..64 {
            tokio::task::yield_now().await;
        }
    }

    /// A served connection and what the host hears from it.
    struct Served {
        conn: Connection,
        events: mpsc::Receiver<NetEvent>,
        _deadlines: AdmissionDeadlines,
    }

    impl Served {
        fn new(stream: Box<dyn FrameStream>) -> Self {
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let (events, heard) = mpsc::channel();
            let terms = Terms {
                events: &events,
                inbound: &crate::server::InboundBudget::default(),
                idle_timeout: None,
                messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
                world_tick: &Arc::default(),
                live: &LiveConnections::default(),
                linger: &Linger::SERVED,
                build_id: crate::test_config().build_id,
            };
            let conn = Connection::spawn(PlayerId(1), stream, &terms, &deadlines, HELLO_DEADLINE);
            Self {
                conn: conn.expect("spawned"),
                events: heard,
                _deadlines: deadlines,
            }
        }

        async fn heard(&self) -> Vec<ClientMsg> {
            settle().await;
            self.events
                .try_iter()
                .map(|event| match event {
                    NetEvent::Msg(_, queued) => queued.into_message(),
                    _ => panic!("the connection ended"),
                })
                .collect()
        }
    }

    fn preamble_hello_and_orders() -> [Vec<u8>; 4] {
        use dotaoss_proto::{Role, SeatOrder};
        let order = |seq| ClientMsg::SeatOrder {
            seq,
            order: SeatOrder::Glyph,
            seen: None,
        };
        [
            encode_preamble(WIRE_PREAMBLE_MAGIC, crate::test_config().build_id).to_vec(),
            encode_frame_to_vec(&ClientMsg::hello(Role::Bot, "early", None)).expect("hello"),
            encode_frame_to_vec(&order(7)).expect("order"),
            encode_frame_to_vec(&order(8)).expect("order"),
        ]
    }

    /// The host hears the Hello alone; once it gives the seat, both orders, each with a receipt.
    async fn orders_wait_for_the_seat(served: &Served) {
        assert!(matches!(
            served.heard().await[..],
            [ClientMsg::Hello { .. }]
        ));
        assert!(served.heard().await.is_empty());
        served.conn.seat();
        assert!(matches!(
            served.heard().await[..],
            [
                ClientMsg::SeatOrder { seq: 7, .. },
                ClientMsg::SeatOrder { seq: 8, .. }
            ]
        ));
    }

    fn receipts(sent: &[u8]) -> Vec<u32> {
        let mut frames = dotaoss_proto::FrameReader::new();
        frames.push(sent).expect("room");
        std::iter::from_fn(|| frames.next_message().expect("a frame"))
            .filter_map(|message| match message {
                ServerMsg::OrderReceived { seq, .. } => Some(seq),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn orders_sent_right_behind_the_hello_wait_for_the_seat_over_tcp() {
        paused(async {
            let (mut client, server) = tokio::io::duplex(4096);
            let (read, write) = tokio::io::split(server);
            let control = SocketControl::new(None);
            let served = Served::new(Box::new(GenericTcpStream::new(read, write, control)));
            let sent = preamble_hello_and_orders().concat();
            client.write_all(&sent).await.expect("sent");
            orders_wait_for_the_seat(&served).await;
            let mut answered = vec![0; 4096];
            let count = client.read(&mut answered).await.expect("answered");
            let frames = &answered[dotaoss_proto::PREAMBLE_LEN..count];
            assert_eq!(receipts(frames), [7, 8]);
        });
    }

    #[test]
    fn orders_sent_right_behind_the_hello_wait_for_the_seat_over_websocket() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        paused(async {
            let (client, server) = tokio::io::duplex(4096);
            let (read, write) = tokio::io::split(server);
            let stream = crate::server::socket_control::JoinedStream::new(read, write);
            let (stream, client) = tokio::join!(
                crate::server::ws::upgrade(stream, SocketControl::new(None)),
                tokio_tungstenite::client_async("ws://localhost", client),
            );
            let served = Served::new(stream.expect("upgraded"));
            let (mut client, _) = client.expect("upgraded");
            for sent in preamble_hello_and_orders() {
                client
                    .send(Message::Binary(sent.into()))
                    .await
                    .expect("sent");
            }
            orders_wait_for_the_seat(&served).await;
            let mut answered = Vec::new();
            while receipts(&answered).len() < 2 {
                let message = client.next().await.expect("open").expect("a message");
                if message.len() != dotaoss_proto::PREAMBLE_LEN {
                    answered.extend_from_slice(&message.into_data());
                }
            }
            assert_eq!(receipts(&answered), [7, 8]);
        });
    }

    const CUTOFF: MonoTime = MonoTime(20_000_000_000);

    fn awaiting_preamble() -> state::Conn {
        let rate = Allowance::new(DEFAULT_MESSAGES_PER_SEC, Arc::default(), MonoTime::ZERO);
        state::Conn::new(crate::test_config().build_id, CUTOFF, rate)
    }

    fn awaiting_hello() -> state::Conn {
        let [preamble, ..] = preamble_hello_and_orders();
        let (conn, event) = awaiting_preamble().receive(MonoTime::ZERO, &mut &preamble[..]);
        assert!(conn.is_awaiting_hello() && event.is_none());
        conn
    }

    fn awaiting_welcome() -> state::Conn {
        let [_, hello, ..] = preamble_hello_and_orders();
        let (conn, event) = awaiting_hello().receive_frame(MonoTime::ZERO, &hello);
        assert!(conn.is_awaiting_welcome());
        assert!(matches!(
            event,
            Some(state::ConnEvent::Hello(ClientMsg::Hello { .. }))
        ));
        conn
    }

    #[test]
    fn a_connection_never_welcomed_ends_by_its_cutoff_even_when_it_is_let_go() {
        let before = CUTOFF - Duration::from_nanos(1);
        for awaiting in [awaiting_preamble, awaiting_hello, awaiting_welcome] {
            assert_eq!(awaiting().deadline(), Some(CUTOFF));
            assert!(!awaiting().expire(before).is_closed());
            assert!(awaiting().expire(CUTOFF).is_closed());
            let draining = awaiting().enter_draining(MonoTime(u64::MAX));
            assert_eq!(draining.deadline(), Some(CUTOFF));
            let draining = draining.expire(before);
            assert!(draining.is_draining());
            assert!(draining.expire(CUTOFF).is_closed());
        }
    }

    #[test]
    fn what_follows_the_hello_is_early_until_the_welcome() {
        let [_, hello, order, _] = preamble_hello_and_orders();
        let probe = encode_frame_to_vec(&ClientMsg::Probe { id: 7 }).expect("probe");
        let receive = |conn: state::Conn, frame: &[u8]| conn.receive_frame(MonoTime::ZERO, frame);

        let (conn, event) = receive(awaiting_welcome(), &probe);
        assert!(matches!(event, Some(state::ConnEvent::Echo { id: 7 })));
        let (conn, event) = receive(conn, &hello);
        assert!(matches!(
            event,
            Some(state::ConnEvent::Early(ClientMsg::Hello { .. }))
        ));
        let (conn, event) = receive(conn, &order);
        assert!(matches!(
            event,
            Some(state::ConnEvent::Early(ClientMsg::SeatOrder { .. }))
        ));
        assert_eq!(
            conn.deadline(),
            Some(CUTOFF),
            "more messages gave it more time"
        );

        let (conn, event) = receive(conn.greet(), &order);
        assert!(matches!(
            event,
            Some(state::ConnEvent::Message(ClientMsg::SeatOrder { .. }))
        ));
        assert_eq!(conn.deadline(), None);
    }

    #[test]
    fn only_a_seat_gives_the_permit_that_a_receipt_takes() {
        for awaiting in [awaiting_hello, awaiting_welcome] {
            assert!(awaiting().permit().is_none());
            assert!(awaiting().greet().permit().is_none());
            assert!(awaiting().seat().permit().is_some());
            let seated = awaiting().greet().seat();
            assert!(seated.permit().is_some());
            assert!(
                seated.greet().permit().is_some(),
                "greeted again, it lost its seat"
            );
        }
        let let_go = awaiting_welcome().seat().enter_draining(MonoTime(u64::MAX));
        assert!(let_go.permit().is_none());
        assert!(awaiting_preamble().seat().permit().is_none());
    }

    #[test]
    fn an_in_memory_stranger_let_go_is_read_until_its_greeting_is_due() {
        let (events, _heard) = mpsc::channel();
        let terms = Terms {
            events: &events,
            inbound: &crate::server::InboundBudget::default(),
            idle_timeout: None,
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &Arc::default(),
            live: &LiveConnections::default(),
            linger: &Linger::SERVED,
            build_id: crate::test_config().build_id,
        };
        let (host, mut link) =
            Connection::in_memory(PlayerId(1), &terms, MonoTime::ZERO).expect("link");
        host.close();
        let due = MonoTime::ZERO + HELLO_DEADLINE;
        assert!(link.on_timeout(due - Duration::from_nanos(1)).is_none());
        assert!(matches!(
            link.on_timeout(due),
            Some(NetEvent::Disconnected(_))
        ));
    }

    #[test]
    fn conn_typestate_rejects_all_seated_and_post_hello_messages_before_hello() {
        use dotaoss_proto::{
            Audience, Body, CameraTarget, Cheat, Codec, DraftAction, Fixed, Line, MatchAction,
            NavTarget, Order, QueueMode, SeatOrder, Tick, Vec2,
        };

        let build_id = crate::test_config().build_id;
        let opened = MonoTime::ZERO;
        let deadline = opened + HELLO_DEADLINE;
        let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id);

        let forbidden_before_hello = [
            ClientMsg::Order {
                seq: 1,
                unit: None,
                order: Order::Move {
                    target: NavTarget::None,
                },
                seen: Some(Tick::new(0)),
                queue: QueueMode::Now,
                layout: None,
            },
            ClientMsg::SeatOrder {
                seq: 2,
                order: SeatOrder::Glyph,
                seen: None,
            },
            ClientMsg::Cheat {
                seq: 3,
                unit: None,
                cheat: Box::new(Cheat::Refresh),
                seen: None,
            },
            ClientMsg::Draft(DraftAction::SetReady(true)),
            ClientMsg::Ack { tick: Tick::new(1) },
            ClientMsg::Camera(CameraTarget {
                position: Vec2::ZERO,
                height: Fixed::ZERO,
                distance: Fixed::ZERO,
            }),
            ClientMsg::Match(MatchAction::Leave),
            ClientMsg::ViewAs { seat: None },
            ClientMsg::Say(Line {
                to: Audience::All,
                body: Body::Text("hi".to_owned()),
            }),
            ClientMsg::Compress(Codec::Deflate),
        ];

        for msg in forbidden_before_hello {
            let rate = Allowance::new(
                DEFAULT_MESSAGES_PER_SEC,
                Arc::new(AtomicU32::new(0)),
                opened,
            );
            let conn = state::Conn::new(build_id, deadline, rate);
            let mut pre_slice = preamble.as_slice();
            let (conn, ev) = conn.receive(opened, &mut pre_slice);
            assert!(ev.is_none());
            assert!(pre_slice.is_empty());
            assert!(conn.is_awaiting_hello());

            let frame = encode_frame_to_vec(&msg).expect("encode");
            let mut slice = frame.as_slice();
            let (conn, ev) = conn.receive(opened, &mut slice);
            assert!(
                matches!(ev, Some(state::ConnEvent::Closed(state::CloseReason::Gone))),
                "pre-Hello message {msg:?} must close cleanly without delivering a Message event"
            );
            assert!(conn.is_closed());
        }
    }
}

//! The outgoing side of one connection: bounded lock-free command channel + task-owned coalescing
//! queue with an explicit 8 MiB per-connection byte budget.
//!
//! Zero `std::sync::Mutex`, zero `Condvar`, zero per-connection OS threads.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use dotaoss_proto::{
    EventKind, LEN_PREFIX, MAX_SKIPPED_TICKS, ServerMsg, SkippedTick, Tick, decode_payload,
    encode_frame_to_vec,
};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, oneshot, watch};

use crate::MonoTime;
use crate::server::deflate::Deflater;
use crate::weight::{SKIPPED_TICK_COST, event_cost};

/// How often the writer sends [`ServerMsg::Ping`], whatever else it sends.
pub const PING_INTERVAL: Duration = Duration::from_secs(1);

/// How long a connection the server lets go is read on after its hang-up, for the peer to read
/// to the end and hang up too: a socket closed with bytes unread resets the connection, and the
/// peer would lose what it has not read yet. A peer still talking then is cut off, so a peer let
/// go cannot keep its connection by talking on.
pub(crate) const LINGER: Duration = Duration::from_secs(10);

/// Urgent frames held for the writer at most; a probe past them goes unanswered, as a lost
/// packet would.
pub const URGENT_LIMIT: usize = 8;

/// Queued entries past this many close the connection as hopeless.
pub const QUEUE_LIMIT: usize = 1024;

/// Bytes a connection's queue holds at most; past them the peer is dropped as dead.
///
/// Ticks do not add up to it: each takes the place of the one before it that still waits, all but
/// the first, which the client starts from. One that is over the budget even so goes without its
/// optional observation before the connection is given up.
pub const MAX_OUTBOX_BYTES: usize = 8 * 1024 * 1024;

/// Maximum unconsumed commands buffered in the simulation-to-I/O channel for one connection.
/// Matches [`QUEUE_LIMIT`] so a stalled transport task cannot grow channel memory unboundedly.
pub const OUTBOX_CHANNEL_CAPACITY: usize = QUEUE_LIMIT;

/// Maximum unconsumed payload bytes buffered in the simulation-to-I/O channel for one connection
/// (matching [`MAX_OUTBOX_BYTES`]) so a stalled transport task cannot accumulate unbounded frames.
pub const MAX_OUTBOX_CHANNEL_BYTES: usize = MAX_OUTBOX_BYTES;

const _: () = {
    assert!(MAX_OUTBOX_BYTES == 8 * 1024 * 1024);
    assert!(MAX_OUTBOX_CHANNEL_BYTES == MAX_OUTBOX_BYTES);
    assert!(OUTBOX_CHANNEL_CAPACITY == QUEUE_LIMIT);
    assert!(QUEUE_LIMIT > MAX_SKIPPED_TICKS);
};

/// When a peer let go stops being read, after the writer's hang-up.
#[derive(Clone)]
pub enum Linger {
    /// Once this long has passed.
    For(Duration),
    /// Only once the test holding the switch fires it: a test decides when a linger runs out,
    /// whatever the machine's pace.
    #[cfg(any(test, feature = "test-support"))]
    Held(LingerSwitch),
}

impl Linger {
    /// A server's: [`LINGER`].
    pub const SERVED: Linger = Linger::For(LINGER);
}

/// The expiry of the lingers held under it, which the test holding it fires.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone)]
pub struct LingerSwitch(Arc<watch::Sender<bool>>);

#[cfg(any(test, feature = "test-support"))]
impl Default for LingerSwitch {
    fn default() -> Self {
        Self(Arc::new(watch::channel(false).0))
    }
}

#[cfg(any(test, feature = "test-support"))]
impl LingerSwitch {
    /// Ends the linger of every outbox held under it.
    pub fn fire(&self) {
        self.0.send_replace(true);
    }

    fn subscribe(&self) -> watch::Receiver<bool> {
        self.0.subscribe()
    }
}

/// How a connection the server closes parts, once what is queued has gone out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parting {
    /// A peer let go while the server runs on: read on for its [`Linger`] at most.
    LetGo,
    /// The end of the match: read on until the peer hangs up, however long its line takes to
    /// deliver the end. The server takes no one after it, so nothing piles up.
    MatchOver,
}

/// Exact event-slice container, skipped-tick storage, and byte-weight model stored in
/// [`OutboxCore`]. Production uses `Arc<[EventKind]>` + `Vec<SkippedEntry<Vec<EventKind>>>`;
/// Kani proofs use a zero-allocation symbolic counter + weight wrapper.
pub(crate) trait OutboxEvents {
    type SkippedList: Default;

    fn skipped_len(list: &Self::SkippedList) -> usize;
    fn push_skipped(list: &mut Self::SkippedList, tick: Tick, events: Self) -> usize;
    fn append_skipped(dst: &mut Self::SkippedList, src: &mut Self::SkippedList) -> usize;
}

/// Exact payload byte-length interface for [`OutboxCore`] frames (production uses `Vec<u8>`).
pub(crate) trait OutboxPayload {
    fn byte_len(&self) -> usize;
}

impl OutboxPayload for Vec<u8> {
    fn byte_len(&self) -> usize {
        self.len()
    }
}

fn event_slice_skipped_cost(events: &[EventKind]) -> usize {
    SKIPPED_TICK_COST.saturating_add(
        events
            .iter()
            .map(event_cost)
            .fold(0usize, usize::saturating_add),
    )
}

impl OutboxEvents for Arc<[EventKind]> {
    type SkippedList = Vec<SkippedEntry<Vec<EventKind>>>;

    fn skipped_len(list: &Self::SkippedList) -> usize {
        list.len()
    }

    fn push_skipped(list: &mut Self::SkippedList, tick: Tick, events: Self) -> usize {
        let owned = events.to_vec();
        let cost = event_slice_skipped_cost(&owned);
        list.push(SkippedEntry {
            tick,
            events: owned,
        });
        cost
    }

    fn append_skipped(dst: &mut Self::SkippedList, src: &mut Self::SkippedList) -> usize {
        let mut added = 0usize;
        for existing in src.drain(..) {
            added = added.saturating_add(event_slice_skipped_cost(&existing.events));
            dst.push(existing);
        }
        added
    }
}

/// Parametric bounds for [`OutboxCore`]; production uses [`OutboxLimits::PRODUCTION`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OutboxLimits {
    pub(crate) max_queue: usize,
    pub(crate) max_bytes: usize,
    pub(crate) max_skipped: usize,
    pub(crate) max_urgent: usize,
}

impl OutboxLimits {
    pub(crate) const PRODUCTION: Self = Self {
        max_queue: QUEUE_LIMIT,
        max_bytes: MAX_OUTBOX_BYTES,
        max_skipped: MAX_SKIPPED_TICKS,
        max_urgent: URGENT_LIMIT,
    };
}

/// One skipped tick carried inside a coalesced [`QueuedTickEntry`].
pub(crate) struct SkippedEntry<S> {
    pub(crate) tick: Tick,
    pub(crate) events: S,
}

/// RAII byte reservation held by each in-flight command inside the bounded sim-to-I/O channel.
struct ChargedBytes {
    counter: Arc<AtomicUsize>,
    bytes: usize,
}

impl Drop for ChargedBytes {
    fn drop(&mut self) {
        if self.bytes > 0 {
            let underflow = self
                .counter
                .try_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                    held.checked_sub(self.bytes)
                })
                .is_err();
            debug_assert!(!underflow, "outbox channel byte reservation underflow");
        }
    }
}

fn reserve_channel_bytes(
    counter: &Arc<AtomicUsize>,
    bytes: usize,
    limit: usize,
) -> Option<ChargedBytes> {
    if bytes == 0 {
        return Some(ChargedBytes {
            counter: Arc::clone(counter),
            bytes: 0,
        });
    }
    counter
        .try_update(Ordering::AcqRel, Ordering::Acquire, |held| {
            let next = held.checked_add(bytes)?;
            (next <= limit).then_some(next)
        })
        .ok()
        .map(|_| ChargedBytes {
            counter: Arc::clone(counter),
            bytes,
        })
}

struct ChargedCmd {
    cmd: OutboxCmd,
    _charged: ChargedBytes,
}

/// Producer handle for frames waiting to leave on one connection.
///
/// The simulation thread pushes via a bounded, lock-free `tokio::sync::mpsc::channel` (capped in
/// both entry count and payload bytes) and never blocks: if the transport stalls past the channel
/// ceiling, the connection is aborted immediately so channel memory stays strictly bounded. The
/// connection's async writer task owns [`OutboxReader`] and drains onto the socket at whatever
/// pace the peer accepts, coalescing ticks within [`MAX_OUTBOX_BYTES`] and pinging every
/// [`PING_INTERVAL`].
///
/// Once the peer asks for compression, everything queued after the request goes out compressed,
/// pings among it, except chat: a line an enemy chose must never share a compression window with
/// a side's own state.
#[derive(Clone)]
pub struct Outbox {
    tx: mpsc::Sender<ChargedCmd>,
    aborted: Arc<AtomicBool>,
    abort_signal: Arc<watch::Sender<bool>>,
    /// How to part, when the channel had no room left to say so. Read without a lock, unlike the
    /// signal beside it, which only wakes the writer.
    closing: Arc<OnceLock<Parting>>,
    close_signal: Arc<watch::Sender<bool>>,
    channel_bytes: Arc<AtomicUsize>,
    reader_ended: Arc<watch::Sender<bool>>,
}

/// Race-free completion signal owned by [`super::Connection`] and unblocked once the writer
/// finishes sending (`mark_sent`) or exits for any reason (including abort or panic).
pub struct SentSignal(std_mpsc::Receiver<Infallible>);

impl SentSignal {
    /// Blocks during match-end teardown until the writer sends no more.
    ///
    /// Because [`OutboxReader`] owns the sole `Sender<Infallible>` and drops it on `mark_sent`
    /// and on `Drop`, this cannot miss a wakeup or hang.
    pub fn wait(&self) {
        for _ in self.0.iter() {}
    }
}

/// Task-owned consumer half of an [`Outbox`].
pub struct OutboxReader {
    rx: mpsc::Receiver<ChargedCmd>,
    state: OutboxState,
    linger: LingerMode,
    reader_ended: watch::Receiver<bool>,
    abort_signal: watch::Receiver<bool>,
    closing: Arc<OnceLock<Parting>>,
    close_signal: watch::Receiver<bool>,
    sent: Option<std_mpsc::Sender<Infallible>>,
    aborted_flag: Arc<AtomicBool>,
    ws_idle: Option<oneshot::Sender<()>>,
}

#[derive(Clone)]
enum LingerMode {
    For(Duration),
    #[cfg(any(test, feature = "test-support"))]
    Held(watch::Receiver<bool>),
}

pub(super) enum OutboxCmd {
    Entry(Queued),
    Urgent(Vec<u8>),
    Close(Parting),
    Abort,
    WsIdle(oneshot::Sender<()>),
}

impl OutboxCmd {
    fn channel_bytes(&self) -> usize {
        match self {
            Self::Entry(entry) => entry.byte_len(),
            Self::Urgent(bytes) => bytes.len(),
            Self::Close(_) | Self::Abort | Self::WsIdle(_) => 0,
        }
    }
}

/// Queue container abstraction for [`OutboxCore`]. Production uses `VecDeque<T>`; Kani proofs
/// instantiate a fixed stack array to avoid CBMC `VecDeque` ring-buffer / reallocation blowup
/// while verifying the exact production `OutboxCore` logic.
pub(crate) trait OutboxQueue<T> {
    fn with_bound(bound: usize) -> Self;
    fn len(&self) -> usize;
    fn push_back(&mut self, item: T);
    fn pop_front(&mut self) -> Option<T>;
    fn remove_at(&mut self, at: usize) -> Option<T>;
    fn clear(&mut self);
    fn position<F: FnMut(&T) -> bool>(&self, pred: F) -> Option<usize>;
    #[cfg(any(test, feature = "test-support", kani))]
    fn for_each<F: FnMut(&T)>(&self, f: F);
}

impl<T> OutboxQueue<T> for VecDeque<T> {
    fn with_bound(bound: usize) -> Self {
        Self::with_capacity(bound.min(16))
    }

    fn len(&self) -> usize {
        VecDeque::len(self)
    }

    fn push_back(&mut self, item: T) {
        VecDeque::push_back(self, item);
    }

    fn pop_front(&mut self) -> Option<T> {
        VecDeque::pop_front(self)
    }

    fn remove_at(&mut self, at: usize) -> Option<T> {
        if at == 0 {
            self.pop_front()
        } else if at.saturating_add(1) == self.len() {
            self.pop_back()
        } else {
            self.remove(at)
        }
    }

    fn clear(&mut self) {
        VecDeque::clear(self);
    }

    fn position<F: FnMut(&T) -> bool>(&self, mut pred: F) -> Option<usize> {
        // `Iterator::position` counts with an addition that may panic.
        (0..VecDeque::len(self))
            .zip(self)
            .find_map(|(at, item)| pred(item).then_some(at))
    }

    #[cfg(any(test, feature = "test-support", kani))]
    fn for_each<F: FnMut(&T)>(&self, mut f: F) {
        for item in self {
            f(item);
        }
    }
}

/// Optional boxing strategy for [`QueuedTickEntry`] inside [`QueuedEntry`].
/// Production boxes the tick entry to keep `QueuedEntry` compact; Kani proofs store it inline.
pub(crate) trait OutboxBox {
    type Slot<T>: std::ops::Deref<Target = T> + std::ops::DerefMut;

    fn unwrap<T>(slot: Self::Slot<T>) -> T;
}

/// Production heap boxing via [`Box`].
pub(crate) struct HeapBox;

impl OutboxBox for HeapBox {
    type Slot<T> = Box<T>;

    fn unwrap<T>(slot: Box<T>) -> T {
        *slot
    }
}

/// Default production queue family backed by [`VecDeque`].
pub(crate) trait QueueFamily {
    type Queue<T>: OutboxQueue<T>;
}

/// Production [`VecDeque`] queue family.
pub(crate) struct DequeFamily;

impl QueueFamily for DequeFamily {
    type Queue<T> = VecDeque<T>;
}

pub(crate) type OutboxState = OutboxCore<Arc<[EventKind]>>;
pub(crate) type Queued = QueuedEntry<Arc<[EventKind]>>;
pub(crate) type QueuedTick = QueuedTickEntry<Arc<[EventKind]>>;

/// Pure sans-I/O coalescing and byte-budgeted queue shared by production [`OutboxReader`],
/// fuzz targets, and Kani formal proofs.
pub(crate) struct OutboxCore<
    E: OutboxEvents,
    P = Vec<u8>,
    Q: QueueFamily = DequeFamily,
    B: OutboxBox = HeapBox,
> {
    queue: Q::Queue<QueuedEntry<E, P, B>>,
    /// Frames that go out before the queue: answers to probes.
    urgent: Q::Queue<P>,
    /// Exact byte count of every payload currently stored in `queue` and `urgent`.
    queued_bytes: usize,
    limits: OutboxLimits,
    /// Drain what is queued, then hang up and part so.
    closed: Option<Parting>,
    /// Drop what is queued and stop at once: the peer is gone or hopeless.
    aborted: bool,
    /// Whether a tick was ever queued: the first one is kept whole.
    ticked: bool,
}

impl<E: OutboxEvents, P, Q: QueueFamily, B: OutboxBox> Default for OutboxCore<E, P, Q, B> {
    fn default() -> Self {
        Self::with_limits(OutboxLimits::PRODUCTION)
    }
}

/// What the writer does next.
pub(crate) enum Step<E: OutboxEvents = Arc<[EventKind]>, P = Vec<u8>, B: OutboxBox = HeapBox> {
    Send(QueuedEntry<E, P, B>),
    Ping,
    /// The queue is drained after a close: hang up, and part so.
    HangUp(Parting),
    Abort,
}

/// One entry of the queue.
pub(crate) enum QueuedEntry<E: OutboxEvents, P = Vec<u8>, B: OutboxBox = HeapBox> {
    /// A frame that must arrive as it is.
    Frame(P),
    /// A lobby state frame: latest wins when an older one is still waiting in the queue.
    Lobby(P),
    /// An atomic tick frame, its shared events slice, and any ticks it replaced.
    Tick(B::Slot<QueuedTickEntry<E, P>>),
    /// A chat frame, never compressed.
    Chat(P),
    /// Compress everything after this.
    Compress,
}

impl<E: OutboxEvents, P: OutboxPayload, B: OutboxBox> QueuedEntry<E, P, B> {
    pub(crate) fn byte_len(&self) -> usize {
        match self {
            Self::Frame(bytes) | Self::Lobby(bytes) | Self::Chat(bytes) => bytes.byte_len(),
            Self::Tick(tick) => tick.byte_len(),
            Self::Compress => 0,
        }
    }
}

pub(crate) struct QueuedTickEntry<E: OutboxEvents, P = Vec<u8>> {
    /// The encoded atomic `ServerMsg::Tick` or `ServerMsg::Spectate` frame, without skipped ticks.
    pub(crate) frame: P,
    pub(crate) tick: Tick,
    /// Events of `tick`, kept beside the encoded frame so slow-peer coalescing never decodes
    /// `frame` on the simulation thread.
    pub(crate) events: E,
    /// An observation of this tick's snapshot alone. Dropped when the tick is skipped, and when
    /// only without it the tick is within the budget.
    pub(crate) workshop: Option<P>,
    /// Ticks this one replaced, oldest first.
    pub(crate) skipped: E::SkippedList,
    /// Exact byte cost sum of `self.skipped` (maintained incrementally on every coalesce).
    pub(crate) skipped_bytes: usize,
    /// Whether it is the first tick the peer is sent, which no later one replaces.
    pub(crate) first: bool,
    /// Whether this entry is a same-tick pause update while the simulation tick is frozen.
    pub(crate) pause_update: bool,
}

impl<E: OutboxEvents, P> QueuedTickEntry<E, P> {
    pub(crate) fn new(
        frame: P,
        tick: Tick,
        events: E,
        workshop: Option<P>,
        pause_update: bool,
    ) -> Self {
        Self {
            frame,
            tick,
            events,
            workshop,
            skipped: E::SkippedList::default(),
            skipped_bytes: 0,
            first: false,
            pause_update,
        }
    }
}

impl<E: OutboxEvents, P: OutboxPayload> QueuedTickEntry<E, P> {
    pub(crate) fn byte_len(&self) -> usize {
        self.frame
            .byte_len()
            .saturating_add(self.workshop.as_ref().map_or(0, OutboxPayload::byte_len))
            .saturating_add(self.skipped_bytes)
    }
}

impl Outbox {
    /// Creates a matched producer [`Outbox`], consumer [`OutboxReader`], and [`SentSignal`].
    pub fn pair(linger: &Linger) -> (Self, OutboxReader, SentSignal) {
        let (tx, rx) = mpsc::channel(OUTBOX_CHANNEL_CAPACITY);
        let (reader_ended_tx, reader_ended_rx) = watch::channel(false);
        let (abort_signal_tx, abort_signal_rx) = watch::channel(false);
        let closing = Arc::new(OnceLock::new());
        let (close_signal_tx, close_signal_rx) = watch::channel(false);
        let (sent_tx, sent_rx) = std_mpsc::channel::<Infallible>();
        let aborted = Arc::new(AtomicBool::new(false));
        let channel_bytes = Arc::new(AtomicUsize::new(0));
        let mode = match linger {
            Linger::For(span) => LingerMode::For(*span),
            #[cfg(any(test, feature = "test-support"))]
            Linger::Held(switch) => LingerMode::Held(switch.subscribe()),
        };
        let producer = Self {
            tx,
            aborted: Arc::clone(&aborted),
            abort_signal: Arc::new(abort_signal_tx),
            closing: Arc::clone(&closing),
            close_signal: Arc::new(close_signal_tx),
            channel_bytes,
            reader_ended: Arc::new(reader_ended_tx),
        };
        let reader = OutboxReader {
            rx,
            state: OutboxState::default(),
            linger: mode,
            reader_ended: reader_ended_rx,
            abort_signal: abort_signal_rx,
            closing,
            close_signal: close_signal_rx,
            sent: Some(sent_tx),
            aborted_flag: aborted,
            ws_idle: None,
        };
        (producer, reader, SentSignal(sent_rx))
    }

    fn send_cmd(&self, cmd: OutboxCmd) {
        if self.aborted.load(Ordering::Acquire) {
            return;
        }
        let size = cmd.channel_bytes();
        match cmd {
            OutboxCmd::Urgent(bytes) => {
                let Some(charged) =
                    reserve_channel_bytes(&self.channel_bytes, size, MAX_OUTBOX_CHANNEL_BYTES)
                else {
                    return;
                };
                drop(self.tx.try_send(ChargedCmd {
                    cmd: OutboxCmd::Urgent(bytes),
                    _charged: charged,
                }));
            }
            OutboxCmd::Close(parting) => {
                let charged = ChargedBytes {
                    counter: Arc::clone(&self.channel_bytes),
                    bytes: 0,
                };
                if let Err(TrySendError::Full(_)) = self.tx.try_send(ChargedCmd {
                    cmd: OutboxCmd::Close(parting),
                    _charged: charged,
                }) {
                    self.closing.get_or_init(|| parting);
                    self.close_signal.send_replace(true);
                }
            }
            OutboxCmd::Abort => self.abort(),
            OutboxCmd::WsIdle(ack) => {
                let charged = ChargedBytes {
                    counter: Arc::clone(&self.channel_bytes),
                    bytes: 0,
                };
                drop(self.tx.try_send(ChargedCmd {
                    cmd: OutboxCmd::WsIdle(ack),
                    _charged: charged,
                }));
            }
            OutboxCmd::Entry(entry) => {
                let Some(charged) =
                    reserve_channel_bytes(&self.channel_bytes, size, MAX_OUTBOX_CHANNEL_BYTES)
                else {
                    self.abort();
                    return;
                };
                match self.tx.try_send(ChargedCmd {
                    cmd: OutboxCmd::Entry(entry),
                    _charged: charged,
                }) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => self.abort(),
                    Err(TrySendError::Closed(_)) => {
                        self.aborted.store(true, Ordering::Release);
                    }
                }
            }
        }
    }

    /// Whether this outbox has been aborted (including due to channel or byte-budget overflow).
    #[must_use]
    pub fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }

    /// Current unconsumed payload bytes buffered in the sim-to-I/O channel.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn channel_bytes(&self) -> usize {
        self.channel_bytes.load(Ordering::Acquire)
    }

    /// Queues a frame that must arrive.
    pub fn push(&self, bytes: Vec<u8>) {
        self.send_cmd(OutboxCmd::Entry(Queued::Frame(bytes)));
    }

    /// Queues a lobby state frame, replacing any older lobby state still waiting in the queue.
    pub fn push_lobby(&self, bytes: Vec<u8>) {
        self.send_cmd(OutboxCmd::Entry(Queued::Lobby(bytes)));
    }

    /// Queues a frame to go out before everything queued, behind only the frame the writer is
    /// sending now, and wakes the writer: for what a peer times, which must not wait its turn.
    /// Dropped when the peer already lags that many.
    pub fn push_urgent(&self, bytes: Vec<u8>) {
        self.send_cmd(OutboxCmd::Urgent(bytes));
    }

    /// Queues a chat frame, which never goes out compressed.
    pub fn push_chat(&self, bytes: Vec<u8>) {
        self.send_cmd(OutboxCmd::Entry(Queued::Chat(bytes)));
    }

    /// Compresses everything queued after this (chat aside); once is enough.
    pub fn compress(&self) {
        self.send_cmd(OutboxCmd::Entry(Queued::Compress));
    }

    /// Queues an atomic tick frame (`ServerMsg::Tick` or `ServerMsg::Spectate`), replacing any
    /// older coalescible tick still waiting.
    pub fn push_tick(
        &self,
        frame: Vec<u8>,
        tick: Tick,
        events: Arc<[EventKind]>,
        workshop: Option<Vec<u8>>,
        pause_update: bool,
    ) {
        self.send_cmd(OutboxCmd::Entry(Queued::Tick(Box::new(QueuedTick::new(
            frame,
            tick,
            events,
            workshop,
            pause_update,
        )))));
    }

    /// Lets the writer drain what is queued, then hang up and part as `parting` says.
    pub fn close(&self, parting: Parting) {
        self.send_cmd(OutboxCmd::Close(parting));
    }

    /// Drops what is queued and stops the writer without a word to the peer.
    pub fn abort(&self) {
        self.aborted.store(true, Ordering::Release);
        self.abort_signal.send_replace(true);
        let charged = ChargedBytes {
            counter: Arc::clone(&self.channel_bytes),
            bytes: 0,
        };
        drop(self.tx.try_send(ChargedCmd {
            cmd: OutboxCmd::Abort,
            _charged: charged,
        }));
    }

    /// Tells a writer that reads on after its hang-up that the reader has ended.
    pub fn reader_ended(&self) {
        self.reader_ended.send_replace(true);
    }

    /// Signals a WebSocket writer that the reader hit its idle timeout and asks it to flush
    /// the WebSocket idle close frame (`4001`) before acknowledging on `ack`.
    pub(super) fn notify_ws_idle(&self, ack: oneshot::Sender<()>) -> bool {
        if self.aborted.load(Ordering::Acquire) {
            return false;
        }
        let charged = ChargedBytes {
            counter: Arc::clone(&self.channel_bytes),
            bytes: 0,
        };
        self.tx
            .try_send(ChargedCmd {
                cmd: OutboxCmd::WsIdle(ack),
                _charged: charged,
            })
            .is_ok()
    }
}

impl OutboxReader {
    /// Drains all immediately queued producer commands into local state.
    pub(super) fn drain(&mut self) {
        while let Ok(charged) = self.rx.try_recv() {
            self.apply(charged.cmd);
        }
        if self.state.closed.is_none() {
            self.state.closed = self.closing.get().copied();
        }
        if self.is_aborted() {
            self.set_aborted();
        }
    }

    /// Awaits the next command from producers (`None` when all [`Outbox`] handles dropped).
    pub(super) async fn recv_cmd(&mut self) -> Option<OutboxCmd> {
        if self.is_aborted() {
            return Some(OutboxCmd::Abort);
        }
        let open = self.state.closed.is_none();
        let next = tokio::select! {
            biased;
            _ = super::conn::wait_true(&mut self.abort_signal) => return Some(OutboxCmd::Abort),
            next = self.rx.recv() => next,
            _ = super::conn::wait_true(&mut self.close_signal), if open => None,
        };
        match next {
            Some(charged) => Some(charged.cmd),
            None if open => self.closing.get().copied().map(OutboxCmd::Close),
            None => None,
        }
    }

    /// Applies one producer command to the local outbox state.
    pub(super) fn apply(&mut self, cmd: OutboxCmd) {
        match cmd {
            OutboxCmd::Entry(entry) => self.state.enqueue(entry),
            OutboxCmd::Urgent(bytes) => self.state.push_urgent(bytes),
            OutboxCmd::Close(parting) => self.state.close(parting),
            OutboxCmd::Abort => self.set_aborted(),
            OutboxCmd::WsIdle(ack) => {
                if self.ws_idle.is_none() {
                    self.ws_idle = Some(ack);
                }
            }
        }
        if self.state.aborted {
            self.aborted_flag.store(true, Ordering::Release);
        }
    }

    pub(super) fn set_aborted(&mut self) {
        self.state.abort();
        self.aborted_flag.store(true, Ordering::Release);
    }

    pub(super) fn is_aborted(&self) -> bool {
        self.state.aborted || self.aborted_flag.load(Ordering::Acquire)
    }

    pub(super) fn take_ws_idle(&mut self) -> Option<oneshot::Sender<()>> {
        self.ws_idle.take()
    }

    /// Marks the writer done sending and immediately unblocks [`SentSignal::wait`].
    pub(super) fn mark_sent(&mut self) {
        drop(self.sent.take());
    }

    /// Awaits reader completion, explicit abort, or linger expiry after a [`Parting::LetGo`]
    /// hang-up. Dropping senders without firing them does not cut the linger short.
    pub(super) async fn linger_async(&mut self, abort_rx: &mut watch::Receiver<bool>) {
        if *self.reader_ended.borrow() || self.is_aborted() || *abort_rx.borrow() {
            return;
        }
        let mut rx_open = true;
        match self.linger.clone() {
            LingerMode::For(span) => {
                if span.is_zero() {
                    return;
                }
                let sleep = tokio::time::sleep(span);
                tokio::pin!(sleep);
                loop {
                    tokio::select! {
                        biased;
                        _ = &mut sleep => return,
                        _ = super::conn::wait_true(&mut self.reader_ended) => return,
                        _ = super::conn::wait_true(abort_rx) => return,
                        _ = super::conn::wait_true(&mut self.abort_signal) => {
                            self.set_aborted();
                            return;
                        }
                        cmd = self.rx.recv(), if rx_open => {
                            match cmd {
                                Some(charged) => {
                                    self.apply(charged.cmd);
                                    if self.is_aborted() {
                                        return;
                                    }
                                }
                                None => rx_open = false,
                            }
                        }
                    }
                }
            }
            #[cfg(any(test, feature = "test-support"))]
            LingerMode::Held(mut switch) => {
                if *switch.borrow() {
                    return;
                }
                loop {
                    tokio::select! {
                        biased;
                        _ = super::conn::wait_true(&mut switch) => return,
                        _ = super::conn::wait_true(&mut self.reader_ended) => return,
                        _ = super::conn::wait_true(abort_rx) => return,
                        _ = super::conn::wait_true(&mut self.abort_signal) => {
                            self.set_aborted();
                            return;
                        }
                        cmd = self.rx.recv(), if rx_open => {
                            match cmd {
                                Some(charged) => {
                                    self.apply(charged.cmd);
                                    if self.is_aborted() {
                                        return;
                                    }
                                }
                                None => rx_open = false,
                            }
                        }
                    }
                }
            }
        }
    }

    /// Takes one entry from the real queue when a simulated wire has room for it.
    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::expect_used, reason = "test-support helper")]
    #[expect(clippy::panic, reason = "test-support helper")]
    pub(crate) fn take_for_test(&mut self) -> Option<Vec<u8>> {
        self.drain();
        assert!(!self.state.aborted, "the simulated transport was aborted");
        match self
            .state
            .pop_urgent()
            .map(Queued::Frame)
            .or_else(|| self.state.pop_queue())?
        {
            Queued::Frame(bytes) | Queued::Lobby(bytes) | Queued::Chat(bytes) => Some(bytes),
            Queued::Tick(tick) => Some(tick_frames(*tick).expect("test tick encodes")),
            Queued::Compress => panic!("test transport sends uncompressed frames"),
        }
    }

    /// Drives a synchronous test [`crate::server::FrameSink`] on a dedicated current-thread
    /// `tokio` runtime (test-support only, used by `dotaoss_server::net::tests` parting checks).
    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::expect_used, reason = "test-support helper")]
    pub fn run_test_writer(
        mut self,
        mut sink: Box<dyn crate::server::TestFrameSink>,
        build_id: [u8; 32],
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("test writer runtime");
        let (_abort_tx, mut abort_rx) = watch::channel(false);
        runtime.block_on(async move {
            let preamble =
                dotaoss_proto::encode_preamble(dotaoss_proto::WIRE_PREAMBLE_MAGIC, build_id);
            if sink.send_preamble(preamble).is_err() {
                self.set_aborted();
                sink.shut_read();
                return;
            }
            let mut writer = Writer::new(crate::time::WallClock::now());
            loop {
                match writer.poll(&mut self, crate::time::WallClock::now()) {
                    Write::Bytes(bytes) => {
                        if sink.send_frames(bytes).is_err() {
                            self.set_aborted();
                            break;
                        }
                    }
                    Write::Wait => {
                        let left = writer
                            .ping_due
                            .saturating_duration_since(crate::time::WallClock::now());
                        tokio::select! {
                            cmd = self.recv_cmd() => {
                                match cmd {
                                    Some(cmd) => self.apply(cmd),
                                    None => break,
                                }
                            }
                            _ = tokio::time::sleep(left) => {}
                        }
                    }
                    Write::HangUp(parting) => {
                        sink.hang_up();
                        self.mark_sent();
                        if parting == Parting::MatchOver {
                            return;
                        }
                        self.linger_async(&mut abort_rx).await;
                        break;
                    }
                    Write::Abort => break,
                }
            }
            sink.shut_read();
        });
    }

    /// Exposes exact queued byte count for transport tests and fuzz oracles.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn queued_bytes(&self) -> usize {
        self.state.queued_bytes()
    }

    /// Exposes exact recomputed queued byte count (sum of stored entries) for drift assertions.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn recomputed_bytes(&self) -> usize {
        self.state.recomputed_bytes()
    }

    /// Exposes current queue length for transport tests and fuzz oracles.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn queue_len(&self) -> usize {
        self.state.queue_len()
    }

    /// Exposes current urgent queue length for transport tests and fuzz oracles.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn urgent_len(&self) -> usize {
        self.state.urgent_len()
    }

    /// Exposes maximum skipped-tick count across all queued ticks for fuzz oracles.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn max_skipped_len(&self) -> usize {
        self.state.max_skipped_len()
    }

    /// Exposes number of queued lobby frames for transport tests and fuzz oracles.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn lobby_count(&self) -> usize {
        self.state.lobby_count()
    }

    /// Polls one outbound frame batch directly via [`Writer`] for deterministic fuzzing.
    #[cfg(any(test, feature = "test-support"))]
    pub fn drain_for_fuzz(&mut self) {
        self.drain();
    }
}

impl Drop for OutboxReader {
    fn drop(&mut self) {
        self.mark_sent();
    }
}

impl<E: OutboxEvents, P, Q: QueueFamily, B: OutboxBox> OutboxCore<E, P, Q, B> {
    pub(crate) fn with_limits(limits: OutboxLimits) -> Self {
        Self {
            queue: Q::Queue::with_bound(limits.max_queue),
            urgent: Q::Queue::with_bound(limits.max_urgent),
            queued_bytes: 0,
            limits,
            closed: None,
            aborted: false,
            ticked: false,
        }
    }

    pub(crate) fn close(&mut self, parting: Parting) {
        self.closed = Some(parting);
    }

    pub(crate) fn abort(&mut self) {
        self.aborted = true;
        self.queue.clear();
        self.urgent.clear();
        self.queued_bytes = 0;
    }

    #[cfg(any(test, kani))]
    pub(crate) fn is_aborted(&self) -> bool {
        self.aborted
    }

    #[cfg(any(test, feature = "test-support", kani))]
    pub(crate) fn queued_bytes(&self) -> usize {
        self.queued_bytes
    }

    #[cfg(any(test, feature = "test-support", kani))]
    pub(crate) fn queue_len(&self) -> usize {
        self.queue.len()
    }

    #[cfg(any(test, feature = "test-support", kani))]
    pub(crate) fn urgent_len(&self) -> usize {
        self.urgent.len()
    }

    #[cfg(any(test, feature = "test-support", kani))]
    pub(crate) fn lobby_count(&self) -> usize {
        let mut count = 0usize;
        self.queue.for_each(|entry| {
            if matches!(entry, QueuedEntry::Lobby(_)) {
                count = count.saturating_add(1);
            }
        });
        count
    }

    #[cfg(any(test, feature = "test-support", kani))]
    pub(crate) fn max_skipped_len(&self) -> usize {
        let mut max_len = 0usize;
        self.queue.for_each(|entry| {
            if let QueuedEntry::Tick(tick) = entry {
                max_len = max_len.max(E::skipped_len(&tick.skipped));
            }
        });
        max_len
    }
}

impl<E: OutboxEvents, P: OutboxPayload, Q: QueueFamily, B: OutboxBox> OutboxCore<E, P, Q, B> {
    #[cfg(kani)]
    pub(crate) fn check_invariants(&self) {
        assert!(self.queue.len() <= self.limits.max_queue);
        assert!(self.urgent.len() <= self.limits.max_urgent);
        assert!(self.queued_bytes <= self.limits.max_bytes);
        if self.aborted {
            assert_eq!(self.queued_bytes, 0);
            assert_eq!(self.queue.len(), 0);
            assert_eq!(self.urgent.len(), 0);
            return;
        }
        let mut bytes = 0usize;
        let mut lobbies = 0usize;
        let max_skipped = self.limits.max_skipped;
        self.queue.for_each(|entry| {
            bytes = bytes.saturating_add(entry.byte_len());
            if matches!(entry, QueuedEntry::Lobby(_)) {
                lobbies = lobbies.saturating_add(1);
            }
            if let QueuedEntry::Tick(tick) = entry {
                let skipped = E::skipped_len(&tick.skipped);
                assert!(skipped <= max_skipped);
                assert!(!tick.first || skipped == 0);
            }
        });
        self.urgent.for_each(|frame| {
            bytes = bytes.saturating_add(frame.byte_len());
        });
        assert!(lobbies <= 1);
        assert_eq!(self.queued_bytes, bytes);
    }

    #[cfg(any(test, feature = "test-support", kani))]
    pub(crate) fn recomputed_bytes(&self) -> usize {
        let mut total = 0usize;
        self.queue.for_each(|entry| {
            total = total.saturating_add(entry.byte_len());
        });
        self.urgent.for_each(|frame| {
            total = total.saturating_add(frame.byte_len());
        });
        total
    }

    fn push_queue(&mut self, entry: QueuedEntry<E, P, B>) {
        self.queued_bytes = self.queued_bytes.saturating_add(entry.byte_len());
        self.queue.push_back(entry);
    }

    /// Takes the first entry that `is` picks out of the queue.
    fn take_queued(
        &mut self,
        is: impl Fn(&QueuedEntry<E, P, B>) -> bool,
    ) -> Option<QueuedEntry<E, P, B>> {
        let at = self.queue.position(is)?;
        let taken = self.queue.remove_at(at)?;
        let len = taken.byte_len();
        debug_assert!(
            self.queued_bytes >= len,
            "outbox byte accounting underflow on take: {} < {len}",
            self.queued_bytes
        );
        self.queued_bytes = self.queued_bytes.saturating_sub(len);
        Some(taken)
    }

    fn pop_queue(&mut self) -> Option<QueuedEntry<E, P, B>> {
        let popped = self.queue.pop_front()?;
        let len = popped.byte_len();
        debug_assert!(
            self.queued_bytes >= len,
            "outbox byte accounting underflow on pop: {} < {len}",
            self.queued_bytes
        );
        self.queued_bytes = self.queued_bytes.saturating_sub(len);
        Some(popped)
    }

    pub(crate) fn push_urgent(&mut self, bytes: P) {
        let len = bytes.byte_len();
        if self.closed.is_none()
            && !self.aborted
            && self.urgent.len() < self.limits.max_urgent
            && !self.exceeds_budget(len)
        {
            self.queued_bytes = self.queued_bytes.saturating_add(len);
            self.urgent.push_back(bytes);
        }
    }

    fn pop_urgent(&mut self) -> Option<P> {
        let popped = self.urgent.pop_front()?;
        let len = popped.byte_len();
        debug_assert!(
            self.queued_bytes >= len,
            "outbox byte accounting underflow on urgent pop: {} < {len}",
            self.queued_bytes
        );
        self.queued_bytes = self.queued_bytes.saturating_sub(len);
        Some(popped)
    }

    pub(crate) fn next(&mut self, ping_due: bool) -> Option<Step<E, P, B>> {
        if self.aborted {
            return Some(Step::Abort);
        }
        if ping_due {
            return Some(Step::Ping);
        }
        self.pop_urgent()
            .map(QueuedEntry::Frame)
            .or_else(|| self.pop_queue())
            .map(Step::Send)
            .or_else(|| self.closed.map(Step::HangUp))
    }

    fn fold_older_into(
        older: QueuedTickEntry<E, P>,
        newer: &mut QueuedTickEntry<E, P>,
        max_skipped: usize,
    ) -> bool {
        if older.tick >= newer.tick {
            return false;
        }
        let total_skipped = E::skipped_len(&older.skipped)
            .saturating_add(1)
            .saturating_add(E::skipped_len(&newer.skipped));
        if total_skipped > max_skipped {
            return false;
        }
        let mut skipped = older.skipped;
        let added_cost = E::push_skipped(&mut skipped, older.tick, older.events);
        let mut skipped_bytes = older.skipped_bytes.saturating_add(added_cost);
        if E::skipped_len(&newer.skipped) > 0 {
            let moved_cost = E::append_skipped(&mut skipped, &mut newer.skipped);
            skipped_bytes = skipped_bytes.saturating_add(moved_cost);
        }
        newer.skipped = skipped;
        newer.skipped_bytes = skipped_bytes;
        true
    }

    /// Has `newer` take the place of the tick that waits to be sent, never of the first one. False
    /// when it would then stand for more ticks than a client is told of.
    fn replace_queued_tick(&mut self, newer: &mut QueuedTickEntry<E, P>) -> bool {
        newer.first = !self.ticked;
        self.ticked = true;
        let waiting = self.take_queued(
            |queued| matches!(queued, QueuedEntry::Tick(tick) if !tick.first && !tick.pause_update),
        );
        match waiting {
            Some(QueuedEntry::Tick(older)) => {
                Self::fold_older_into(B::unwrap(older), newer, self.limits.max_skipped)
            }
            _ => true,
        }
    }

    pub(crate) fn enqueue(&mut self, mut entry: QueuedEntry<E, P, B>) {
        if self.closed.is_some() || self.aborted {
            return;
        }
        match &mut entry {
            QueuedEntry::Lobby(_) => {
                drop(self.take_queued(|queued| matches!(queued, QueuedEntry::Lobby(_))));
            }
            QueuedEntry::Tick(newer) => {
                // At most one pause update waits. Another of its tick, or a later tick, has its say.
                let (tick, pause_update) = (newer.tick, newer.pause_update);
                drop(self.take_queued(|queued| {
                    matches!(
                        queued,
                        QueuedEntry::Tick(older) if older.pause_update
                            && (older.tick < tick || pause_update && older.tick == tick)
                    )
                }));
                if !pause_update && !self.replace_queued_tick(newer) {
                    self.abort();
                    return;
                }
                if self.exceeds_budget(newer.byte_len()) {
                    newer.workshop = None;
                }
            }
            QueuedEntry::Frame(_) | QueuedEntry::Chat(_) | QueuedEntry::Compress => {}
        }
        if self.exceeds_budget(entry.byte_len()) || self.queue.len() >= self.limits.max_queue {
            self.abort();
            return;
        }
        self.push_queue(entry);
    }

    fn exceeds_budget(&self, more: usize) -> bool {
        self.queued_bytes.saturating_add(more) > self.limits.max_bytes
    }
}

pub(super) enum Write {
    Bytes(Vec<u8>),
    Wait,
    HangUp(Parting),
    Abort,
}

/// Per-stream compressor and ping schedule. Take exactly one entry at a
/// time so later ticks cannot replace any part of a write in progress.
pub(super) struct Writer {
    pub(super) ping_due: MonoTime,
    deflater: Option<Deflater>,
}

impl Writer {
    pub(super) fn new(now: MonoTime) -> Self {
        Self {
            ping_due: now.saturating_add(PING_INTERVAL),
            deflater: None,
        }
    }

    pub(super) fn poll(&mut self, outbox: &mut OutboxReader, now: MonoTime) -> Write {
        outbox.drain();
        if outbox.is_aborted() {
            outbox.set_aborted();
            return Write::Abort;
        }
        loop {
            let step = outbox.state.next(now >= self.ping_due);
            let bytes = match step {
                None => return Write::Wait,
                Some(Step::Abort) => return Write::Abort,
                Some(Step::HangUp(parting)) => return Write::HangUp(parting),
                Some(Step::Ping) => {
                    self.ping_due = now.saturating_add(PING_INTERVAL);
                    encode_frame_to_vec(&ServerMsg::Ping).ok()
                }
                Some(Step::Send(Queued::Chat(bytes))) => return Write::Bytes(bytes),
                Some(Step::Send(Queued::Compress)) => {
                    self.deflater.get_or_insert_with(Deflater::new);
                    continue;
                }
                Some(Step::Send(Queued::Frame(bytes) | Queued::Lobby(bytes))) => Some(bytes),
                Some(Step::Send(Queued::Tick(tick))) => tick_frames(*tick),
            };
            let bytes = match &mut self.deflater {
                Some(deflater) => bytes.and_then(|bytes| deflater.pack(&bytes)),
                None => bytes,
            };
            return match bytes {
                Some(bytes) => Write::Bytes(bytes),
                None => {
                    outbox.set_aborted();
                    Write::Abort
                }
            };
        }
    }
}

/// Public fuzz/test driver wrapping [`Writer`] for deterministic [`OutboxReader`] verification.
#[cfg(any(test, feature = "test-support"))]
pub struct OutboxDriver {
    writer: Writer,
}

/// Outcome of one [`OutboxDriver::poll`] step.
#[cfg(any(test, feature = "test-support"))]
pub enum OutboxPoll {
    Bytes(Vec<u8>),
    Wait,
    HangUp(Parting),
    Abort,
}

#[cfg(any(test, feature = "test-support"))]
impl OutboxDriver {
    #[must_use]
    pub fn new(now: MonoTime) -> Self {
        Self {
            writer: Writer::new(now),
        }
    }

    pub fn poll(&mut self, outbox: &mut OutboxReader, now: MonoTime) -> OutboxPoll {
        match self.writer.poll(outbox, now) {
            Write::Bytes(bytes) => OutboxPoll::Bytes(bytes),
            Write::Wait => OutboxPoll::Wait,
            Write::HangUp(parting) => OutboxPoll::HangUp(parting),
            Write::Abort => OutboxPoll::Abort,
        }
    }
}

/// Optional Workshop castability frame followed by the atomic `ServerMsg::Tick` / `Spectate` frame.
fn tick_frames(queued: QueuedTick) -> Option<Vec<u8>> {
    let mut frame = queued.frame;
    if !queued.skipped.is_empty() {
        let skipped: Vec<SkippedTick> = queued
            .skipped
            .into_iter()
            .map(|entry| SkippedTick {
                tick: entry.tick,
                events: entry.events,
            })
            .collect();
        let msg = match decode_payload::<ServerMsg>(frame.get(LEN_PREFIX..)?).ok()? {
            ServerMsg::Tick(mut record) => {
                if !record.view.skipped_ticks.is_empty() || record.tick != queued.tick {
                    return None;
                }
                record.view.skipped_ticks = skipped;
                ServerMsg::Tick(record)
            }
            ServerMsg::Spectate(mut record) => {
                if !record.view.skipped_ticks.is_empty() || record.tick != queued.tick {
                    return None;
                }
                record.view.skipped_ticks = skipped;
                ServerMsg::Spectate(record)
            }
            _ => return None,
        };
        frame = encode_frame_to_vec(&msg).ok()?;
    }
    if let Some(mut bytes) = queued.workshop {
        bytes.extend(frame);
        Some(bytes)
    } else {
        Some(frame)
    }
}

#[cfg(test)]
mod channel_bound_tests {
    use super::*;
    use dotaoss_proto::{SlotId, Team};

    fn dummy_tick_entry(
        tick: u32,
        frame_bytes: usize,
        events: Vec<EventKind>,
        workshop_bytes: Option<usize>,
        pause_update: bool,
    ) -> Queued {
        Queued::Tick(Box::new(QueuedTick::new(
            vec![0x55; frame_bytes],
            Tick::new(tick),
            Arc::from(events),
            workshop_bytes.map(|n| vec![0x77; n]),
            pause_update,
        )))
    }

    #[test]
    fn stalled_transport_bounds_sim_to_io_channel_by_entry_count_and_aborts() {
        let (outbox, mut reader, _sent) = Outbox::pair(&Linger::SERVED);
        for _ in 0..OUTBOX_CHANNEL_CAPACITY {
            outbox.push(vec![0xAA; 16]);
            assert!(!outbox.is_aborted());
        }
        assert_eq!(outbox.channel_bytes(), OUTBOX_CHANNEL_CAPACITY * 16);

        // One more entry past channel capacity aborts immediately without growing channel memory.
        outbox.push(vec![0xBB; 16]);
        assert!(outbox.is_aborted());
        assert_eq!(outbox.channel_bytes(), OUTBOX_CHANNEL_CAPACITY * 16);

        // Further pushes are O(1) no-ops once aborted.
        for _ in 0..100 {
            outbox.push(vec![0xCC; 4096]);
        }
        assert_eq!(outbox.channel_bytes(), OUTBOX_CHANNEL_CAPACITY * 16);

        let mut writer = Writer::new(MonoTime::ZERO);
        assert!(matches!(
            writer.poll(&mut reader, MonoTime::ZERO),
            Write::Abort
        ));
        assert_eq!(outbox.channel_bytes(), 0);
    }

    #[test]
    fn stalled_transport_bounds_sim_to_io_channel_by_bytes_and_releases_on_drop() {
        let (outbox, reader, _sent) = Outbox::pair(&Linger::SERVED);
        let chunk = 2 * 1024 * 1024;
        for i in 1..=4 {
            outbox.push(vec![0x11; chunk]);
            assert!(!outbox.is_aborted());
            assert_eq!(outbox.channel_bytes(), i * chunk);
        }
        // 5th 2 MiB push would exceed MAX_OUTBOX_CHANNEL_BYTES (8 MiB): aborts immediately.
        outbox.push(vec![0x22; chunk]);
        assert!(outbox.is_aborted());
        assert_eq!(outbox.channel_bytes(), MAX_OUTBOX_CHANNEL_BYTES);

        // Dropping the reader drains the channel and releases all charged bytes cleanly.
        drop(reader);
        assert_eq!(outbox.channel_bytes(), 0);
    }

    #[test]
    fn a_close_past_a_full_channel_comes_after_everything_queued() {
        let full = || {
            let (outbox, reader, _) = Outbox::pair(&Linger::SERVED);
            for _ in 0..OUTBOX_CHANNEL_CAPACITY {
                outbox.push(vec![0xAA; 16]);
            }
            outbox.close(Parting::MatchOver);
            assert!(!outbox.is_aborted());
            (outbox, reader)
        };

        // A writer that polls takes in all there is at once.
        let (_outbox, mut reader) = full();
        let mut writer = Writer::new(MonoTime::ZERO);
        let mut sent = 0;
        let parting = loop {
            match writer.poll(&mut reader, MonoTime::ZERO) {
                Write::Bytes(_) => sent += 1,
                Write::HangUp(parting) => break parting,
                Write::Wait => panic!("the writer was not told to hang up"),
                Write::Abort => panic!("the writer gave up"),
            }
        };
        assert_eq!(
            (sent, parting),
            (OUTBOX_CHANNEL_CAPACITY, Parting::MatchOver)
        );

        // One that waits takes one command after another.
        let (_outbox, mut reader) = full();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let mut entries = 0;
        let parting = runtime.block_on(async {
            loop {
                match reader.recv_cmd().await {
                    Some(OutboxCmd::Entry(_)) => entries += 1,
                    Some(OutboxCmd::Close(parting)) => break parting,
                    _ => panic!("the writer was told something else"),
                }
            }
        });
        assert_eq!(
            (entries, parting),
            (OUTBOX_CHANNEL_CAPACITY, Parting::MatchOver)
        );
    }

    #[test]
    fn urgent_probes_drop_silently_when_channel_is_full_without_aborting() {
        let (outbox, mut reader, _sent) = Outbox::pair(&Linger::SERVED);
        for _ in 0..OUTBOX_CHANNEL_CAPACITY {
            outbox.push(vec![1; 8]);
        }
        outbox.push_urgent(vec![2; 8]);
        assert!(
            !outbox.is_aborted(),
            "dropping an urgent probe when full must not abort the connection"
        );
        reader.drain();
        assert_eq!(outbox.channel_bytes(), 0);
    }

    const MIB: usize = 1024 * 1024;

    /// The ticks that go out, in their order, each with those it replaced.
    fn ticks_sent(state: &mut OutboxState) -> Vec<(u32, Vec<u32>)> {
        std::iter::from_fn(|| state.next(false))
            .filter_map(|step| match step {
                Step::Send(Queued::Tick(tick)) => Some((
                    tick.tick.index(),
                    tick.skipped
                        .iter()
                        .map(|skipped| skipped.tick.index())
                        .collect(),
                )),
                _ => None,
            })
            .collect()
    }

    fn assert_dropped(state: &OutboxState) {
        assert!(state.is_aborted());
        assert_eq!(state.queued_bytes(), 0);
        assert_eq!(state.recomputed_bytes(), 0);
        assert_eq!(state.queue_len(), 0);
    }

    /// It is the state the client starts from, as `dotaoss_proto::contract` promises.
    #[test]
    fn the_first_tick_is_sent_whole_however_many_come_after_it() {
        let mut state = OutboxState::default();
        for tick in 1..=4 {
            state.enqueue(dummy_tick_entry(tick, 3 * MIB, Vec::new(), None, false));
        }
        assert_eq!(state.queued_bytes(), state.recomputed_bytes());
        assert_eq!(ticks_sent(&mut state), [(1, vec![]), (4, vec![2, 3])]);
        assert!(!state.is_aborted());
    }

    #[test]
    fn a_tick_with_room_only_in_place_of_the_first_drops_the_connection() {
        let mut state = OutboxState::default();
        state.enqueue(dummy_tick_entry(1, 5 * MIB, Vec::new(), None, false));
        assert_eq!(state.queued_bytes(), 5 * MIB);
        state.enqueue(dummy_tick_entry(2, 4 * MIB, Vec::new(), Some(1024), false));
        assert_dropped(&state);
    }

    #[test]
    fn a_frame_with_room_only_in_place_of_the_first_tick_drops_the_connection() {
        let mut state = OutboxState::default();
        state.enqueue(dummy_tick_entry(1, 3 * MIB, Vec::new(), None, false));
        state.enqueue(dummy_tick_entry(2, 3 * MIB, Vec::new(), None, false));
        state.enqueue(Queued::Frame(vec![0x99; 3 * MIB]));
        assert_dropped(&state);
    }

    #[test]
    fn a_tick_past_the_budget_goes_without_its_observation() {
        let mut state = OutboxState::default();
        state.enqueue(dummy_tick_entry(1, MIB, Vec::new(), None, false));
        state.enqueue(dummy_tick_entry(
            2,
            4 * MIB,
            Vec::new(),
            Some(4 * MIB),
            false,
        ));
        assert_eq!(state.queued_bytes(), 5 * MIB);
        assert_eq!(state.queued_bytes(), state.recomputed_bytes());
        assert_eq!(ticks_sent(&mut state), [(1, vec![]), (2, vec![])]);
        assert!(!state.is_aborted());
    }

    #[test]
    fn outbox_byte_accounting_has_zero_drift_across_enqueue_coalesce_lobby_urgent_and_pop() {
        let mut state = OutboxState::default();

        state.enqueue(Queued::Lobby(vec![1; 100]));
        assert_eq!(state.queued_bytes(), state.recomputed_bytes());
        assert_eq!(state.queued_bytes(), 100);

        // Replacing lobby replaces its exact byte count.
        state.enqueue(Queued::Lobby(vec![2; 250]));
        assert_eq!(state.lobby_count(), 1);
        assert_eq!(state.queued_bytes(), state.recomputed_bytes());
        assert_eq!(state.queued_bytes(), 250);

        // Urgent frames count toward queued_bytes and decrement on pop.
        state.push_urgent(vec![3; 64]);
        assert_eq!(state.queued_bytes(), state.recomputed_bytes());
        assert_eq!(state.queued_bytes(), 314);

        // The first tick stays, and tick 3 takes the place of tick 2.
        state.enqueue(dummy_tick_entry(
            1,
            1000,
            vec![EventKind::BoughtBack {
                slot: SlotId::of::<0>(),
            }],
            Some(200),
            false,
        ));
        state.enqueue(dummy_tick_entry(
            2,
            1200,
            vec![EventKind::MegaCreeps {
                team: Team::Radiant,
            }],
            Some(300),
            false,
        ));
        state.enqueue(dummy_tick_entry(2, 150, Vec::new(), None, true));
        state.enqueue(dummy_tick_entry(2, 180, Vec::new(), None, true));
        assert_eq!(state.queued_bytes(), state.recomputed_bytes());

        // Advancing tick 3 drops tick-2 pause updates and coalesces tick 2 into tick 3.
        state.enqueue(dummy_tick_entry(3, 1400, Vec::new(), Some(100), false));
        assert_eq!(state.queued_bytes(), state.recomputed_bytes());
        assert_eq!(state.max_skipped_len(), 1);

        // Pop everything and verify exact return to zero.
        while let Some(step) = state.next(false) {
            assert!(!matches!(step, Step::Abort));
            assert_eq!(state.queued_bytes(), state.recomputed_bytes());
        }
        assert_eq!(state.queued_bytes(), 0);
        assert_eq!(state.queue_len(), 0);
        assert_eq!(state.urgent_len(), 0);
    }
}

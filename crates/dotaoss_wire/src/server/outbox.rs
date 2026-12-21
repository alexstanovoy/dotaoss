//! The outgoing side of one connection: bounded lock-free command channel + task-owned coalescing
//! queue.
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

/// How often the writer sends [`ServerMsg::Ping`], whatever else it sends.
pub const PING_INTERVAL: Duration = Duration::from_secs(1);

/// How long a connection the server lets go is read on after its hang-up, for the peer to read
/// to the end and hang up too: a socket closed with bytes unread resets the connection, and the
/// peer would lose what it has not read yet. A peer still talking then is cut off, so a peer let
/// go cannot keep its connection by talking on.
pub(crate) const LINGER: Duration = Duration::from_secs(10);

/// Maximum unconsumed commands buffered in the simulation-to-I/O channel for one connection.
/// Matches [`QUEUE_LIMIT`] so a stalled transport task cannot grow channel memory unboundedly.
pub const OUTBOX_CHANNEL_CAPACITY: usize = QUEUE_LIMIT;

/// Maximum unconsumed payload bytes buffered in the simulation-to-I/O channel for one connection
/// (8 MiB) so a stalled transport task cannot accumulate unbounded frames.
pub const MAX_OUTBOX_CHANNEL_BYTES: usize = 8 * 1024 * 1024;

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
/// pace the peer accepts, coalescing ticks and pinging every [`PING_INTERVAL`].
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
            Self::Entry(entry) => entry.channel_bytes(),
            Self::Urgent(bytes) => bytes.len(),
            Self::Close(_) | Self::Abort | Self::WsIdle(_) => 0,
        }
    }
}

#[derive(Default)]
struct OutboxState {
    queue: VecDeque<Queued>,
    /// Frames that go out before the queue: answers to probes.
    urgent: VecDeque<Vec<u8>>,
    /// Drain what is queued, then hang up and part so.
    closed: Option<Parting>,
    /// Drop what is queued and stop at once: the peer is gone or hopeless.
    aborted: bool,
    /// Whether a tick was ever queued: the first one is kept whole.
    ticked: bool,
}

/// What the writer does next.
pub(super) enum Step {
    Send(Queued),
    Ping,
    /// The queue is drained after a close: hang up, and part so.
    HangUp(Parting),
    Abort,
}

/// One entry of the queue.
pub(super) enum Queued {
    /// A frame that must arrive as it is.
    Frame(Vec<u8>),
    /// A lobby state frame: latest wins when an older one is still waiting in the queue.
    Lobby(Vec<u8>),
    /// An atomic tick frame, its shared events slice, and any ticks it replaced.
    Tick(Box<QueuedTick>),
    /// A chat frame, never compressed.
    Chat(Vec<u8>),
    /// Compress everything after this.
    Compress,
}

impl Queued {
    fn channel_bytes(&self) -> usize {
        match self {
            Self::Frame(bytes) | Self::Lobby(bytes) | Self::Chat(bytes) => bytes.len(),
            Self::Tick(tick) => tick
                .frame
                .len()
                .saturating_add(tick.workshop.as_ref().map_or(0, Vec::len)),
            Self::Compress => 0,
        }
    }
}

pub(super) struct QueuedTick {
    /// The encoded atomic `ServerMsg::Tick` or `ServerMsg::Spectate` frame, without skipped ticks.
    frame: Vec<u8>,
    tick: Tick,
    /// Events of `tick`, kept beside the encoded frame so slow-peer coalescing never decodes
    /// `frame` on the simulation thread.
    events: Arc<[EventKind]>,
    /// An observation of this tick's snapshot alone. Dropped when the tick is skipped.
    workshop: Option<Vec<u8>>,
    /// Ticks this one replaced, oldest first.
    skipped: Vec<SkippedTick>,
    /// Whether it is the first tick the peer is sent, which no later one replaces.
    first: bool,
    /// Whether this entry is a same-tick pause update while the simulation tick is frozen.
    pause_update: bool,
}

/// Urgent frames held for the writer at most; a probe past them goes unanswered, as a lost
/// packet would.
const URGENT_LIMIT: usize = 8;

/// Queued entries past this many close the connection as hopeless.
const QUEUE_LIMIT: usize = 1024;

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

    /// Whether this outbox has been aborted (including due to sim-to-I/O channel overflow).
    #[must_use]
    pub fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }

    /// Current unconsumed payload bytes buffered in the sim-to-I/O channel.
    #[cfg(test)]
    pub(crate) fn channel_bytes(&self) -> usize {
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
        self.send_cmd(OutboxCmd::Entry(Queued::Tick(Box::new(QueuedTick {
            frame,
            tick,
            events,
            workshop,
            skipped: Vec::new(),
            first: false,
            pause_update,
        }))));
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
        #[expect(
            clippy::let_underscore_must_use,
            reason = "abort_signal wakes the writer even when the bounded command channel is full"
        )]
        let _ = self.tx.try_send(ChargedCmd {
            cmd: OutboxCmd::Abort,
            _charged: charged,
        });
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
            OutboxCmd::Urgent(bytes) => {
                if self.state.closed.is_none()
                    && !self.state.aborted
                    && self.state.urgent.len() < URGENT_LIMIT
                {
                    self.state.urgent.push_back(bytes);
                }
            }
            OutboxCmd::Close(parting) => {
                self.state.closed = Some(parting);
            }
            OutboxCmd::Abort => {
                self.set_aborted();
            }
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
        self.state.aborted = true;
        self.state.queue.clear();
        self.state.urgent.clear();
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
            .urgent
            .pop_front()
            .map(Queued::Frame)
            .or_else(|| self.state.queue.pop_front())?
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
}

impl Drop for OutboxReader {
    fn drop(&mut self) {
        self.mark_sent();
    }
}

impl OutboxState {
    fn enqueue(&mut self, mut entry: Queued) {
        if self.closed.is_some() || self.aborted {
            return;
        }
        if matches!(entry, Queued::Lobby(_))
            && let Some(at) = self
                .queue
                .iter()
                .position(|queued| matches!(queued, Queued::Lobby(_)))
        {
            self.queue.remove(at);
        }
        if let Queued::Tick(newer) = &mut entry {
            if newer.pause_update {
                if let Some(at) = self.queue.iter().position(|queued| {
                    matches!(
                        queued,
                        Queued::Tick(older) if older.pause_update && older.tick == newer.tick
                    )
                }) {
                    self.queue.remove(at);
                }
            } else {
                newer.first = !self.ticked;
                self.ticked = true;
                // Drop any older queued pause updates superseded by this advancing tick.
                while let Some(at) = self.queue.iter().position(|queued| {
                    matches!(
                        queued,
                        Queued::Tick(older) if older.pause_update && older.tick < newer.tick
                    )
                }) {
                    self.queue.remove(at);
                }
                if let Some(at) = self.queue.iter().position(|queued| {
                    matches!(
                        queued,
                        Queued::Tick(tick) if !tick.first && !tick.pause_update
                    )
                }) {
                    match self.queue.remove(at) {
                        Some(Queued::Tick(older)) if older.tick < newer.tick => {
                            let older = *older;
                            let mut skipped = older.skipped;
                            skipped.push(SkippedTick {
                                tick: older.tick,
                                events: older.events.to_vec(),
                            });
                            newer.skipped = skipped;
                            if newer.skipped.len() > MAX_SKIPPED_TICKS {
                                self.aborted = true;
                            }
                        }
                        _ => {
                            self.aborted = true;
                            return;
                        }
                    }
                }
            }
        }
        self.queue.push_back(entry);
        if self.queue.len() > QUEUE_LIMIT {
            self.aborted = true;
        }
    }

    fn next(&mut self, ping_due: bool) -> Option<Step> {
        if self.aborted {
            return Some(Step::Abort);
        }
        if ping_due {
            return Some(Step::Ping);
        }
        self.urgent
            .pop_front()
            .map(Queued::Frame)
            .or_else(|| self.queue.pop_front())
            .map(Step::Send)
            .or_else(|| self.closed.map(Step::HangUp))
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

/// Optional Workshop castability frame followed by the atomic `ServerMsg::Tick` / `Spectate` frame.
fn tick_frames(queued: QueuedTick) -> Option<Vec<u8>> {
    let mut frame = queued.frame;
    if !queued.skipped.is_empty() {
        let msg = match decode_payload::<ServerMsg>(frame.get(LEN_PREFIX..)?).ok()? {
            ServerMsg::Tick(mut record) => {
                if !record.view.skipped_ticks.is_empty() || record.tick != queued.tick {
                    return None;
                }
                record.view.skipped_ticks = queued.skipped;
                ServerMsg::Tick(record)
            }
            ServerMsg::Spectate(mut record) => {
                if !record.view.skipped_ticks.is_empty() || record.tick != queued.tick {
                    return None;
                }
                record.view.skipped_ticks = queued.skipped;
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
}

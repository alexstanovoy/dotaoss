//! The outgoing side of one connection: lock-free command channel + task-owned coalescing queue.
//!
//! Zero `std::sync::Mutex`, zero `Condvar`, zero per-connection OS threads.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use dotaoss_proto::{
    EventKind, LEN_PREFIX, MAX_SKIPPED_TICKS, ServerMsg, SkippedTick, Tick, decode_payload,
    encode_frame_to_vec,
};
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
        #[expect(
            clippy::let_underscore_must_use,
            reason = "fire succeeds even if no outbox is currently subscribed"
        )]
        let _ = self.0.send(true);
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

/// Producer handle for frames waiting to leave on one connection.
///
/// The simulation thread pushes via a lock-free `tokio::sync::mpsc::unbounded_channel` and never
/// blocks; the connection's async writer task owns [`OutboxReader`] and drains onto the socket at
/// whatever pace the peer accepts, coalescing ticks and pinging every [`PING_INTERVAL`].
///
/// Once the peer asks for compression, everything queued after the request goes out compressed,
/// pings among it, except chat: a line an enemy chose must never share a compression window with
/// a side's own state.
#[derive(Clone)]
pub struct Outbox {
    tx: mpsc::UnboundedSender<OutboxCmd>,
    aborted: Arc<AtomicBool>,
    sent: Arc<AtomicBool>,
    reader_ended: Arc<watch::Sender<bool>>,
}

/// Task-owned consumer half of an [`Outbox`].
pub struct OutboxReader {
    rx: mpsc::UnboundedReceiver<OutboxCmd>,
    state: OutboxState,
    linger: LingerMode,
    reader_ended: watch::Receiver<bool>,
    sent_flag: Arc<AtomicBool>,
    aborted_flag: Arc<AtomicBool>,
    sent_waiters: Vec<std_mpsc::Sender<()>>,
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
    WaitSent(std_mpsc::Sender<()>),
    WsIdle(oneshot::Sender<()>),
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
    /// The writer sends no more: it hung up, or stopped.
    sent: bool,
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

pub(super) struct QueuedTick {
    /// The encoded atomic `ServerMsg::Tick` or `ServerMsg::Spectate` frame, without skipped ticks.
    frame: Vec<u8>,
    tick: Tick,
    /// Events of `tick`, kept beside the encoded frame so slow-peer coalescing never decodes
    /// `frame` under the simulation lock.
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
    /// Creates a matched producer [`Outbox`] and consumer [`OutboxReader`].
    pub fn pair(linger: &Linger) -> (Self, OutboxReader) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (reader_ended_tx, reader_ended_rx) = watch::channel(false);
        let aborted = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(AtomicBool::new(false));
        let mode = match linger {
            Linger::For(span) => LingerMode::For(*span),
            #[cfg(any(test, feature = "test-support"))]
            Linger::Held(switch) => LingerMode::Held(switch.subscribe()),
        };
        let producer = Self {
            tx,
            aborted: Arc::clone(&aborted),
            sent: Arc::clone(&sent),
            reader_ended: Arc::new(reader_ended_tx),
        };
        let reader = OutboxReader {
            rx,
            state: OutboxState::default(),
            linger: mode,
            reader_ended: reader_ended_rx,
            sent_flag: sent,
            aborted_flag: aborted,
            sent_waiters: Vec::new(),
            ws_idle: None,
        };
        (producer, reader)
    }

    fn send_cmd(&self, cmd: OutboxCmd) {
        if self.aborted.load(Ordering::Acquire) {
            return;
        }
        #[expect(
            clippy::let_underscore_must_use,
            reason = "writer task may already have exited and dropped its receiver"
        )]
        let _ = self.tx.send(cmd);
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
        #[expect(
            clippy::let_underscore_must_use,
            reason = "writer task may already have exited and dropped its receiver"
        )]
        let _ = self.tx.send(OutboxCmd::Abort);
    }

    /// Waits until the writer sends no more: after a [`close`](Outbox::close), what was queued
    /// has reached the socket.
    pub fn wait_sent(&self) {
        if self.sent.load(Ordering::Acquire) {
            return;
        }
        let (tx, rx) = std_mpsc::channel::<()>();
        if self.tx.send(OutboxCmd::WaitSent(tx)).is_err() {
            return;
        }
        // Unblocks as soon as the writer calls `mark_sent()` or drops `OutboxReader`.
        #[expect(
            clippy::let_underscore_must_use,
            reason = "both Ok(()) and Disconnected mean the writer finished sending"
        )]
        let _ = rx.recv();
    }

    /// Tells a writer that reads on after its hang-up that the reader has ended.
    pub fn reader_ended(&self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "writer task may already have exited"
        )]
        let _ = self.reader_ended.send(true);
    }

    /// Signals a WebSocket writer that the reader hit its idle timeout and asks it to flush
    /// the WebSocket idle close frame (`4001`) before acknowledging on `ack`.
    pub(super) fn notify_ws_idle(&self, ack: oneshot::Sender<()>) -> bool {
        if self.aborted.load(Ordering::Acquire) {
            return false;
        }
        self.tx.send(OutboxCmd::WsIdle(ack)).is_ok()
    }
}

impl OutboxReader {
    /// Drains all immediately queued producer commands into local state.
    pub(super) fn drain(&mut self) {
        while let Ok(cmd) = self.rx.try_recv() {
            self.apply(cmd);
        }
    }

    /// Awaits the next command from producers (`None` when all [`Outbox`] handles dropped).
    pub(super) async fn recv_cmd(&mut self) -> Option<OutboxCmd> {
        self.rx.recv().await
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
            OutboxCmd::WaitSent(waiter) => {
                if self.state.sent {
                    drop(waiter);
                } else {
                    self.sent_waiters.push(waiter);
                }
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

    /// Marks the writer done sending and immediately wakes all `wait_sent()` callers.
    pub(super) fn mark_sent(&mut self) {
        self.state.sent = true;
        self.sent_flag.store(true, Ordering::Release);
        self.sent_waiters.clear();
    }

    /// Awaits reader completion or linger expiry after a [`Parting::LetGo`] hang-up.
    pub(super) async fn linger_async(&mut self, abort_rx: &mut watch::Receiver<bool>) {
        if *self.reader_ended.borrow() || self.is_aborted() || *abort_rx.borrow() {
            return;
        }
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
                        res = self.reader_ended.changed() => {
                            if res.is_err() || *self.reader_ended.borrow() {
                                return;
                            }
                        }
                        res = abort_rx.changed() => {
                            if res.is_err() || *abort_rx.borrow() {
                                return;
                            }
                        }
                        cmd = self.rx.recv() => {
                            match cmd {
                                Some(cmd) => {
                                    self.apply(cmd);
                                    if self.is_aborted() {
                                        return;
                                    }
                                }
                                None => return,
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
                        res = switch.changed() => {
                            if res.is_err() || *switch.borrow() {
                                return;
                            }
                        }
                        res = self.reader_ended.changed() => {
                            if res.is_err() || *self.reader_ended.borrow() {
                                return;
                            }
                        }
                        res = abort_rx.changed() => {
                            if res.is_err() || *abort_rx.borrow() {
                                return;
                            }
                        }
                        cmd = self.rx.recv() => {
                            match cmd {
                                Some(cmd) => {
                                    self.apply(cmd);
                                    if self.is_aborted() {
                                        return;
                                    }
                                }
                                None => return,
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
                            cmd = self.rx.recv() => {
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

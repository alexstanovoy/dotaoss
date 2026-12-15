//! The outgoing side of one connection.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use dotaoss_proto::{
    EventKind, LEN_PREFIX, MAX_SKIPPED_TICKS, ServerMsg, SkippedTick, Tick, decode_payload,
    encode_frame_to_vec,
};

use crate::MonoTime;
use crate::server::FrameSink;
use crate::server::deflate::Deflater;
use crate::time::WallClock;

/// How often the writer sends [`ServerMsg::Ping`], whatever else it sends.
pub const PING_INTERVAL: Duration = Duration::from_secs(1);

/// How long a connection the server lets go is read on after its hang-up, for the peer to read
/// to the end and hang up too: a socket closed with bytes unread resets the connection, and the
/// peer would lose what it has not read yet. A peer still talking then is cut off, so a peer let
/// go cannot keep its connection (and its thread) by talking on.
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
#[derive(Clone, Default)]
pub struct LingerSwitch(Arc<Mutex<Vec<std::sync::Weak<Outbox>>>>);

#[cfg(any(test, feature = "test-support"))]
impl LingerSwitch {
    /// Ends the linger of every outbox held under it.
    pub fn fire(&self) {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for outbox in held.iter().filter_map(std::sync::Weak::upgrade) {
            outbox.lock().linger_over = true;
            outbox.parting.notify_all();
        }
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

/// Frames waiting to leave on one connection.
///
/// The simulation thread pushes and never blocks; a writer thread drains onto
/// the socket at whatever pace the peer accepts, and pings the peer every
/// [`PING_INTERVAL`] so it hears from the server even when nothing happens. A
/// tick, its snapshot and its events, is coalescible: queueing a new one
/// replaces any older tick still waiting, whose events then ride along in the
/// new snapshot's [`skipped_ticks`](dotaoss_proto::WorldView::skipped_ticks), so
/// a slow consumer skips states but no events. The first tick queued is never
/// replaced: it is the state the peer starts from, and a peer still reading
/// the opening when the match moves on would otherwise start further in.
/// Everything else is kept in
/// order and never dropped; a queue that overflows, or a peer that skips more
/// than [`MAX_SKIPPED_TICKS`] in a row, aborts the connection instead.
///
/// Once the peer asks for compression, everything queued after the request
/// goes out compressed, pings among it, but chat: a line an enemy chose must
/// never share a compression window with a side's own state, or the sizes of
/// what follows it would tell whether it guessed some of that state.
pub struct Outbox {
    state: Mutex<OutboxState>,
    wake: Condvar,
    /// Wakes whoever waits for the writer to be done sending or for the reader to end.
    parting: Condvar,
    /// How long a peer let go is read on: absent for as long as a test holds it.
    linger: Option<Duration>,
}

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
    /// The connection's reader has ended.
    reader_ended: bool,
    /// A held linger was ended by its switch.
    linger_over: bool,
}

/// What the writer does next.
enum Step {
    Send(Queued),
    Ping,
    /// The queue is drained after a close: hang up, and part so.
    HangUp(Parting),
    Abort,
}

/// One entry of the queue.
enum Queued {
    /// A frame that must arrive as it is.
    Frame(Vec<u8>),
    /// A lobby state frame: latest wins when an older one is still waiting in the queue.
    Lobby(Vec<u8>),
    /// A tick: its snapshot frame, its events and the ticks it replaced.
    Tick(Box<QueuedTick>),
    /// A chat frame, never compressed.
    Chat(Vec<u8>),
    /// Compress everything after this.
    Compress,
}

struct QueuedTick {
    /// The encoded atomic `ServerMsg::Tick` or `ServerMsg::Spectate` frame, without skipped ticks.
    frame: Vec<u8>,
    tick: Tick,
    /// An observation of this tick's snapshot alone. Dropped when the tick is skipped.
    workshop: Option<Vec<u8>>,
    /// Ticks this one replaced, oldest first.
    skipped: Vec<SkippedTick>,
    /// Whether it is the first tick the peer is sent, which no later one
    /// replaces.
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
    /// An empty, open outbox whose peer, let go, is read on as `linger` says.
    pub fn new(linger: &Linger) -> Arc<Outbox> {
        let outbox = Arc::new(Outbox {
            state: Mutex::new(OutboxState {
                queue: VecDeque::new(),
                urgent: VecDeque::new(),
                closed: None,
                aborted: false,
                ticked: false,
                sent: false,
                reader_ended: false,
                linger_over: false,
            }),
            wake: Condvar::new(),
            parting: Condvar::new(),
            linger: match linger {
                Linger::For(span) => Some(*span),
                #[cfg(any(test, feature = "test-support"))]
                Linger::Held(_) => None,
            },
        });
        #[cfg(any(test, feature = "test-support"))]
        if let Linger::Held(switch) = linger {
            switch
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Arc::downgrade(&outbox));
        }
        outbox
    }

    /// Queues a frame that must arrive.
    pub fn push(&self, bytes: Vec<u8>) {
        self.enqueue(Queued::Frame(bytes));
    }

    /// Queues a lobby state frame, replacing any older lobby state still waiting in the queue.
    pub fn push_lobby(&self, bytes: Vec<u8>) {
        self.enqueue(Queued::Lobby(bytes));
    }

    /// Queues a frame to go out before everything queued, behind only the frame the writer is
    /// sending now, and wakes the writer: for what a peer times, which must not wait its turn.
    /// Dropped when the peer already lags that many.
    pub fn push_urgent(&self, bytes: Vec<u8>) {
        let mut state = self.lock();
        if state.closed.is_some() || state.aborted || state.urgent.len() >= URGENT_LIMIT {
            return;
        }
        state.urgent.push_back(bytes);
        drop(state);
        self.wake.notify_one();
    }

    /// Queues a chat frame, which never goes out compressed.
    pub fn push_chat(&self, bytes: Vec<u8>) {
        self.enqueue(Queued::Chat(bytes));
    }

    /// Compresses everything queued after this (chat aside); once is enough.
    pub fn compress(&self) {
        self.enqueue(Queued::Compress);
    }

    /// Queues an atomic tick frame (`ServerMsg::Tick` or `ServerMsg::Spectate`), replacing any
    /// older coalescible tick still waiting.
    pub fn push_tick(
        &self,
        frame: Vec<u8>,
        tick: Tick,
        workshop: Option<Vec<u8>>,
        pause_update: bool,
    ) {
        self.enqueue(Queued::Tick(Box::new(QueuedTick {
            frame,
            tick,
            workshop,
            skipped: Vec::new(),
            first: false,
            pause_update,
        })));
    }

    fn enqueue(&self, mut entry: Queued) {
        let mut state = self.lock();
        if state.closed.is_some() || state.aborted {
            return;
        }
        if matches!(entry, Queued::Lobby(_))
            && let Some(at) = state
                .queue
                .iter()
                .position(|queued| matches!(queued, Queued::Lobby(_)))
        {
            state.queue.remove(at);
        }
        if let Queued::Tick(newer) = &mut entry {
            if newer.pause_update {
                if let Some(at) = state.queue.iter().position(|queued| {
                    matches!(
                        queued,
                        Queued::Tick(older) if older.pause_update && older.tick == newer.tick
                    )
                }) {
                    if let Some(Queued::Tick(older)) = state.queue.remove(at) {
                        newer.skipped = older.skipped;
                    }
                }
            } else {
                newer.first = !state.ticked;
                state.ticked = true;
                // Drop any older queued pause updates superseded by this advancing tick.
                while let Some(at) = state.queue.iter().position(|queued| {
                    matches!(
                        queued,
                        Queued::Tick(older) if older.pause_update && older.tick < newer.tick
                    )
                }) {
                    if let Some(Queued::Tick(older)) = state.queue.remove(at) {
                        newer.skipped.extend(older.skipped);
                    }
                }
                if let Some(at) = state.queue.iter().position(|queued| {
                    matches!(
                        queued,
                        Queued::Tick(tick) if !tick.first && !tick.pause_update
                    )
                }) {
                    match state.queue.remove(at) {
                        Some(Queued::Tick(older)) if older.tick < newer.tick => {
                            let older = *older;
                            let Some(events) = extract_tick_events(&older.frame) else {
                                state.aborted = true;
                                drop(state);
                                self.wake.notify_one();
                                return;
                            };
                            let mut skipped = older.skipped;
                            skipped.push(SkippedTick {
                                tick: older.tick,
                                events,
                            });
                            skipped.extend(std::mem::take(&mut newer.skipped));
                            newer.skipped = skipped;
                            if newer.skipped.len() > MAX_SKIPPED_TICKS {
                                state.aborted = true;
                            }
                        }
                        _ => {
                            state.aborted = true;
                            drop(state);
                            self.wake.notify_one();
                            return;
                        }
                    }
                }
            }
        }
        state.queue.push_back(entry);
        if state.queue.len() > QUEUE_LIMIT {
            state.aborted = true;
        }
        drop(state);
        self.wake.notify_one();
    }

    /// Lets the writer drain what is queued, then hang up and part as `parting` says.
    pub fn close(&self, parting: Parting) {
        self.lock().closed = Some(parting);
        self.wake.notify_one();
    }

    /// Drops what is queued and stops the writer without a word to the peer.
    pub fn abort(&self) {
        let mut state = self.lock();
        state.aborted = true;
        state.queue.clear();
        state.urgent.clear();
        drop(state);
        self.wake.notify_one();
    }

    /// Waits until the writer sends no more: after a [`close`](Outbox::close), what was queued
    /// has reached the socket.
    pub fn wait_sent(&self) {
        let mut state = self.lock();
        while !state.sent {
            state = self
                .parting
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Tells a writer that reads on after its hang-up that the reader has ended.
    pub fn reader_ended(&self) {
        self.lock().reader_ended = true;
        self.parting.notify_all();
    }

    /// Whether nothing waits for the writer: it has taken all there was.
    #[cfg(any(test, feature = "test-support"))]
    pub fn is_empty(&self) -> bool {
        self.lock().queue.is_empty()
    }

    /// Takes one entry from the real queue when a simulated wire has room for it.
    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::expect_used, reason = "test-support helper")]
    #[expect(clippy::panic, reason = "test-support helper")]
    pub(crate) fn take_for_test(&self) -> Option<Vec<u8>> {
        let mut state = self.lock();
        assert!(!state.aborted, "the simulated transport was aborted");
        match state
            .urgent
            .pop_front()
            .map(Queued::Frame)
            .or_else(|| state.queue.pop_front())?
        {
            Queued::Frame(bytes) | Queued::Lobby(bytes) | Queued::Chat(bytes) => Some(bytes),
            Queued::Tick(tick) => Some(tick_frames(*tick).expect("test tick encodes")),
            Queued::Compress => panic!("test transport sends uncompressed frames"),
        }
    }

    fn lock(&self) -> MutexGuard<'_, OutboxState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait only in the socket driver. The queue and its deadlines use the
    /// same transitions when the caller pumps a link by hand.
    fn wait(&self, due: MonoTime) {
        let state = self.lock();
        if state.aborted
            || state.closed.is_some()
            || !state.queue.is_empty()
            || !state.urgent.is_empty()
        {
            return;
        }
        let left = due.saturating_duration_since(WallClock::now());
        drop(
            self.wake
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// Marks the writer done sending, and wakes whoever waits for it. A lock
    /// poisoned by a writer's panic still marks it.
    fn mark_sent(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sent = true;
        self.parting.notify_all();
    }

    /// Waits after a hang-up for the reader to end, at most its linger.
    fn linger(&self) {
        let until = self.linger.map(|span| Instant::now() + span);
        let mut state = self.lock();
        while !state.reader_ended && !state.linger_over {
            state = match until {
                Some(until) => {
                    let Some(left) = until.checked_duration_since(Instant::now()) else {
                        return;
                    };
                    self.parting
                        .wait_timeout(state, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => self
                    .parting
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner),
            };
        }
    }

    /// The writer thread body: drains frames into the sink until the outbox
    /// closes and empties, then hangs up and lets the reader drain the
    /// connection, for at most [`LINGER`] when the peer is let go. Then, or at
    /// once when the outbox is aborted or the sink fails, it shuts the
    /// connection's reading side, so the connection's reader reports the peer
    /// gone.
    pub fn run_writer(self: &Arc<Outbox>, mut sink: Box<dyn FrameSink>, build_id: [u8; 32]) {
        let _sent = SentOnExit(self);
        let preamble = dotaoss_proto::encode_preamble(dotaoss_proto::WIRE_PREAMBLE_MAGIC, build_id);
        if sink.send_preamble(preamble).is_err() {
            self.abort();
            sink.shut_read();
            return;
        }
        let mut writer = Writer::new(WallClock::now());
        loop {
            match writer.poll(self, WallClock::now()) {
                Write::Bytes(bytes) => {
                    if sink.send_frames(bytes).is_err() {
                        self.abort();
                        break;
                    }
                }
                Write::Wait => self.wait(writer.ping_due),
                Write::HangUp(parting) => {
                    sink.hang_up();
                    self.mark_sent();
                    if parting == Parting::MatchOver {
                        return;
                    }
                    self.linger();
                    break;
                }
                Write::Abort => break,
            }
        }
        sink.shut_read();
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

    pub(super) fn poll(&mut self, outbox: &Outbox, now: MonoTime) -> Write {
        loop {
            let step = outbox.lock().next(now >= self.ping_due);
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
                    outbox.abort();
                    Write::Abort
                }
            };
        }
    }
}

impl OutboxState {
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

/// Marks the writer done sending however it stops, a panic included, so
/// nobody waits for it for ever.
struct SentOnExit<'a>(&'a Outbox);

impl Drop for SentOnExit<'_> {
    fn drop(&mut self) {
        self.0.mark_sent();
    }
}

fn extract_tick_events(frame: &[u8]) -> Option<Vec<EventKind>> {
    match decode_payload::<ServerMsg>(frame.get(LEN_PREFIX..)?).ok()? {
        ServerMsg::Tick(record) => Some(record.events),
        ServerMsg::Spectate(record) => Some(record.events),
        _ => None,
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

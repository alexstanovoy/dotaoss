//! Kani bounded model-checking proofs for `dotaoss_wire`'s transport core: the outbox's queue (W10)
//! and the connection's state machine (W11).
//!
//! `tools/kani.sh --lane all --harness W10a` runs one of them within its limits of memory and time.
//!
//! # When a connection ends
//!
//! 1. *The host never lets the peer in.* Every state ahead of the welcome carries one cutoff, the
//!    deadline of the Hello plus the linger, and so does the draining entered from it. At the
//!    cutoff each of them closes, whatever was sent. That much is proved here, of the machine.
//!    That it is stepped by then is tested: a reader times its reads by `Conn::deadline`, and what
//!    waits elsewhere, a reader for the host or a writer for its peer, is ended by the timer that
//!    `Connection::spawn` arms for the same moment.
//! 2. *The host let the peer in.* The machine then has no deadline, and its draining lasts for as
//!    long as the driver says, which is without end. What ends it is the cap on the bytes drained,
//!    proved here, and outside the machine the idle timeout and the writer, which hangs up, lingers
//!    and then stops the reader. After the end of the match there is no linger: the peer is read
//!    until it hangs up.

#![cfg(kani)]

use std::num::NonZeroU32;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;

use dotaoss_proto::{
    Audience, Body, CameraTarget, Cheat, ClientMsg, Codec, DraftAction, Fixed, Line, MatchAction,
    NavTarget, Order, PREAMBLE_LEN, QueueMode, Role, SeatOrder, Tick, Vec2, WIRE_PREAMBLE_MAGIC,
    encode_preamble,
};

use super::conn::MAX_LET_GO_DRAIN_BYTES;
use super::conn::state::{
    AwaitHello, AwaitPreamble, CloseReason, Conn, ConnEvent, PreambleTransition,
};
use super::outbox::{
    OutboxBox, OutboxCore, OutboxEvents, OutboxLimits, OutboxPayload, OutboxQueue, QueueFamily,
    QueuedEntry, QueuedTickEntry, Step,
};
use super::{Allowance, Breach, Parting};
use crate::MonoTime;

const TEST_BUILD_ID: [u8; 32] = [0x42u8; 32];
const WRONG_BUILD_ID: [u8; 32] = {
    let mut b = TEST_BUILD_ID;
    b[0] ^= 0xFF;
    b
};
const VALID_PREAMBLE: [u8; PREAMBLE_LEN] = encode_preamble(WIRE_PREAMBLE_MAGIC, TEST_BUILD_ID);
const WRONG_PREAMBLE: [u8; PREAMBLE_LEN] = encode_preamble(WIRE_PREAMBLE_MAGIC, WRONG_BUILD_ID);

/// The byte budget of the proofs, instead of 8 MiB: small enough for a frame of 0 to 80 bytes to be
/// within it, at it and past it, alone or after another.
const PROOF_MAX_BYTES: usize = 64;

/// Zero-heap fixed-capacity stack queue implementing [`OutboxQueue`] so Kani verifies the exact
/// production `OutboxCore` state machine without CBMC `VecDeque` ring-buffer/reallocation blowup.
struct FixedQueue<T, const N: usize> {
    items: [Option<T>; N],
    len: usize,
}

impl<T, const N: usize> OutboxQueue<T> for FixedQueue<T, N> {
    fn with_bound(_bound: usize) -> Self {
        Self {
            items: [const { None }; N],
            len: 0,
        }
    }

    fn len(&self) -> usize {
        self.len
    }

    fn push_back(&mut self, item: T) {
        assert!(self.len < N, "FixedQueue capacity exceeded");
        self.items[self.len] = Some(item);
        self.len += 1;
    }

    fn pop_front(&mut self) -> Option<T> {
        self.remove_at(0)
    }

    fn remove_at(&mut self, at: usize) -> Option<T> {
        if at >= self.len {
            return None;
        }
        let out = self.items[at].take();
        let mut i = at;
        while i + 1 < N {
            if i + 1 < self.len {
                self.items[i] = self.items[i + 1].take();
            }
            i += 1;
        }
        self.len -= 1;
        out
    }

    fn clear(&mut self) {
        let mut i = 0;
        while i < N {
            self.items[i] = None;
            i += 1;
        }
        self.len = 0;
    }

    fn position<F: FnMut(&T) -> bool>(&self, mut pred: F) -> Option<usize> {
        let mut i = 0;
        while i < N {
            if i < self.len
                && let Some(ref item) = self.items[i]
                && pred(item)
            {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn for_each<F: FnMut(&T)>(&self, mut f: F) {
        let mut i = 0;
        while i < N {
            if i < self.len
                && let Some(ref item) = self.items[i]
            {
                f(item);
            }
            i += 1;
        }
    }
}

struct FixedQueueFamily;

impl QueueFamily for FixedQueueFamily {
    type Queue<T> = FixedQueue<T, 3>;
}

/// Zero-heap inline wrapper implementing [`OutboxBox`] for Kani proofs.
struct InlineSlot<T>(T);

impl<T> Deref for InlineSlot<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for InlineSlot<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

struct InlineBox;

impl OutboxBox for InlineBox {
    type Slot<T> = InlineSlot<T>;

    fn unwrap<T>(slot: InlineSlot<T>) -> T {
        slot.0
    }
}

/// Zero-allocation symbolic payload carrying a bounded byte length (0..=80 B).
#[derive(Clone, Copy)]
struct SymbolicPayload(usize);

impl OutboxPayload for SymbolicPayload {
    fn byte_len(&self) -> usize {
        self.0
    }
}

/// Zero-allocation symbolic event weight container and skipped-tick accumulator for proofs.
#[derive(Clone, Copy)]
struct SymbolicEvents(usize);

#[derive(Clone, Copy, Default)]
struct SymbolicSkipped {
    count: usize,
    bytes: usize,
}

impl OutboxEvents for SymbolicEvents {
    type SkippedList = SymbolicSkipped;

    fn skipped_len(list: &Self::SkippedList) -> usize {
        list.count
    }

    fn push_skipped(list: &mut Self::SkippedList, _tick: Tick, events: Self) -> usize {
        let cost = skipped_cost(events.0);
        list.count = list.count.saturating_add(1);
        list.bytes = list.bytes.saturating_add(cost);
        cost
    }

    fn append_skipped(dst: &mut Self::SkippedList, src: &mut Self::SkippedList) -> usize {
        let moved = src.bytes;
        dst.count = dst.count.saturating_add(src.count);
        dst.bytes = dst.bytes.saturating_add(moved);
        *src = SymbolicSkipped::default();
        moved
    }
}

type ProofOutbox = OutboxCore<SymbolicEvents, SymbolicPayload, FixedQueueFamily, InlineBox>;
type ProofEntry = QueuedEntry<SymbolicEvents, SymbolicPayload, InlineBox>;

fn any_payload() -> SymbolicPayload {
    let n: u8 = kani::any();
    kani::assume(n <= 80);
    SymbolicPayload(usize::from(n))
}

/// What a tick with events of this cost adds to the one that takes its place.
fn skipped_cost(events: usize) -> usize {
    events.saturating_add(1)
}

fn any_ev_cost() -> usize {
    let n: u8 = kani::any();
    kani::assume(n <= 32);
    usize::from(n)
}

/// Small enough for a few steps to pass each of them: a cap no harness passes proves nothing.
fn proof_outbox_limits() -> OutboxLimits {
    OutboxLimits {
        max_queue: 2,
        max_bytes: PROOF_MAX_BYTES,
        max_skipped: 1,
        max_urgent: 1,
    }
}

fn tick_entry(
    frame: SymbolicPayload,
    tick: u32,
    ev_cost: usize,
    workshop: Option<SymbolicPayload>,
    pause_update: bool,
) -> ProofEntry {
    QueuedEntry::Tick(InlineSlot(QueuedTickEntry::new(
        frame,
        Tick::new(tick),
        SymbolicEvents(ev_cost),
        workshop,
        pause_update,
    )))
}

/// The tick that goes out next, if one does: its number, the bytes of its frame, and how many it
/// took the place of.
fn sent_tick(core: &mut ProofOutbox) -> Option<(u32, usize, usize)> {
    match core.next(false) {
        Some(Step::Send(QueuedEntry::Tick(tick))) => {
            Some((tick.tick.index(), tick.frame.0, tick.skipped.count))
        }
        _ => None,
    }
}

fn apply_outbox_op(core: &mut ProofOutbox, last_tick: &mut u32, op: u8) {
    match op % 7 {
        0 => core.enqueue(QueuedEntry::Frame(any_payload())),
        1 => core.enqueue(QueuedEntry::Lobby(any_payload())),
        2 => {
            if kani::any() {
                core.enqueue(QueuedEntry::Chat(any_payload()));
            } else {
                core.enqueue(QueuedEntry::Compress);
            }
        }
        3 => {
            let pause_update: bool = kani::any();
            let tick_val = if pause_update {
                *last_tick
            } else {
                *last_tick = last_tick.saturating_add(1);
                *last_tick
            };
            let workshop = if kani::any() {
                Some(any_payload())
            } else {
                None
            };
            core.enqueue(tick_entry(
                any_payload(),
                tick_val,
                any_ev_cost(),
                workshop,
                pause_update,
            ));
        }
        4 => core.push_urgent(any_payload()),
        5 => {
            let _ = core.next(kani::any());
        }
        _ => {
            if kani::any() {
                core.close(if kani::any() {
                    Parting::LetGo
                } else {
                    Parting::MatchOver
                });
            } else {
                core.abort();
            }
        }
    }
}

/// Proves that the queue keeps to its byte budget by dropping the connection, once a tick has
/// given up its observation, and never in place of the first tick, which stays as it was queued.
#[kani::proof]
#[kani::unwind(4)]
fn outbox_byte_budget() {
    let mut core = ProofOutbox::with_limits(proof_outbox_limits());
    let (first, first_events) = (any_payload(), any_ev_cost());
    let next = any_payload();
    let is_tick: bool = kani::any();
    let observation = if is_tick && kani::any() {
        Some(any_payload())
    } else {
        None
    };

    core.enqueue(tick_entry(first, 1, first_events, None, false));
    core.enqueue(if is_tick {
        tick_entry(next, 2, any_ev_cost(), observation, false)
    } else {
        QueuedEntry::Frame(next)
    });

    let both = first.0 + next.0;
    let with_observation = both + observation.map_or(0, |frame| frame.0);
    assert!(core.is_aborted() == (both > PROOF_MAX_BYTES));
    if !core.is_aborted() {
        assert_eq!(core.queue_len(), 2);
        assert!(
            core.queued_bytes()
                == if with_observation > PROOF_MAX_BYTES {
                    both
                } else {
                    with_observation
                }
        );
    }
    core.check_invariants();
    kani::cover!(
        is_tick && core.is_aborted() && skipped_cost(first_events) + next.0 <= PROOF_MAX_BYTES,
        "a tick with room only in place of the first drops the connection"
    );
    kani::cover!(
        !is_tick && core.is_aborted() && first.0 <= PROOF_MAX_BYTES,
        "a frame past the budget drops the connection"
    );
    kani::cover!(
        !core.is_aborted() && with_observation > PROOF_MAX_BYTES,
        "a tick past the budget goes without its observation"
    );
    kani::cover!(
        !core.is_aborted() && with_observation > both && with_observation <= PROOF_MAX_BYTES,
        "a tick within the budget keeps its observation"
    );
}

/// Proves that the first tick goes out as it was queued whatever comes after it, and that each
/// later one takes the place of the one before it and tells of it. A tick that would tell of more
/// than the cap drops the connection, and so does an entry past the count, however small they are.
#[kani::proof]
#[kani::unwind(4)]
fn outbox_tick_replacement() {
    let mut core = ProofOutbox::with_limits(proof_outbox_limits());
    let [first, second, third, last] = [any_payload(), any_payload(), any_payload(), any_payload()];
    let [second_events, third_events] = [any_ev_cost(), any_ev_cost()];
    core.enqueue(tick_entry(first, 1, any_ev_cost(), None, false));
    core.enqueue(tick_entry(second, 2, second_events, None, false));
    core.enqueue(tick_entry(third, 3, third_events, None, false));

    let queued = first.0 + third.0 + skipped_cost(second_events);
    let within_budget = first.0 + second.0 <= PROOF_MAX_BYTES && queued <= PROOF_MAX_BYTES;
    assert!(core.is_aborted() != within_budget);
    core.check_invariants();
    kani::cover!(
        !within_budget && first.0 + second.0 <= PROOF_MAX_BYTES,
        "a tick past the budget in place of the one before it drops the connection"
    );
    if within_budget && kani::any() {
        core.enqueue(tick_entry(last, 4, 0, None, false));
        assert!(core.is_aborted());
        let told = skipped_cost(second_events) + skipped_cost(third_events);
        kani::cover!(
            first.0 + last.0 + told <= PROOF_MAX_BYTES,
            "a tick within the budget drops the connection when it tells of more than the cap"
        );
    } else if within_budget && kani::any() {
        core.enqueue(QueuedEntry::Frame(last));
        assert!(core.is_aborted());
        kani::cover!(
            queued + last.0 <= PROOF_MAX_BYTES,
            "an entry within the budget drops the connection when it is past the count"
        );
    } else if within_budget {
        assert!(sent_tick(&mut core) == Some((1, first.0, 0)));
        assert!(sent_tick(&mut core) == Some((3, third.0, 1)));
        assert!(core.next(false).is_none());
        assert_eq!(core.queued_bytes(), 0);
        kani::cover!(
            true,
            "the first tick goes out whole, the third tells of the second"
        );
    }
    core.check_invariants();
}

/// Proves that an answer to a probe past the cap or the byte budget is left out, and that the
/// connection lives on with the one that waits.
#[kani::proof]
#[kani::unwind(4)]
fn outbox_urgent_cap() {
    let mut core = ProofOutbox::with_limits(proof_outbox_limits());
    let [first, second] = [any_payload(), any_payload()];
    core.push_urgent(first);
    core.push_urgent(second);

    let waiting = if first.0 <= PROOF_MAX_BYTES {
        Some(first.0)
    } else if second.0 <= PROOF_MAX_BYTES {
        Some(second.0)
    } else {
        None
    };
    assert!(!core.is_aborted());
    assert_eq!(core.urgent_len(), usize::from(waiting.is_some()));
    assert!(core.queued_bytes() == waiting.unwrap_or(0));
    core.check_invariants();
    kani::cover!(
        first.0 + second.0 <= PROOF_MAX_BYTES,
        "an answer within the budget is left out when it is past the cap"
    );
    kani::cover!(waiting.is_none(), "an answer past the budget is left out");
}

/// Proves arbitrary 2-step entry/lifecycle sequences (`Frame`, `Lobby`, `Chat`, `Compress`,
/// advancing/pause `Tick`, `Urgent`, `next`, `close`, `abort`), lobby latest-wins replacement,
/// urgent cap, and exact zero-drift byte accounting.
#[kani::proof]
#[kani::unwind(4)]
fn outbox_ops_accounting() {
    let limits = proof_outbox_limits();
    let mut core = ProofOutbox::with_limits(limits);
    let mut last_tick: u32 = 0;

    let op1: u8 = kani::any();
    apply_outbox_op(&mut core, &mut last_tick, op1);
    let op2: u8 = kani::any();
    apply_outbox_op(&mut core, &mut last_tick, op2);

    core.check_invariants();
    kani::cover!(core.is_aborted(), "ops sequence reaches abort cleanly");
    kani::cover!(
        !core.is_aborted() && core.lobby_count() == 1,
        "lobby entry stays single latest-wins"
    );
    kani::cover!(
        !core.is_aborted() && core.urgent_len() >= 1,
        "urgent probe fits within byte budget and urgent cap"
    );
    kani::cover!(
        !core.is_aborted() && core.queued_bytes() == 0,
        "draining returns byte count to zero without underflow"
    );
}

fn any_client_msg() -> ClientMsg {
    let tag: u8 = kani::any();
    match tag % 13 {
        0 => ClientMsg::Hello {
            role: if kani::any() {
                Role::Bot
            } else {
                Role::Spectator
            },
            name: String::new(),
            key: None,
            agent: None,
        },
        1 => ClientMsg::Pong,
        2 => ClientMsg::Probe { id: kani::any() },
        3 => ClientMsg::Order {
            seq: kani::any(),
            unit: None,
            order: Order::Move {
                target: NavTarget::None,
            },
            seen: Some(Tick::new(kani::any())),
            queue: QueueMode::Now,
            layout: None,
        },
        4 => ClientMsg::Draft(DraftAction::SetReady(kani::any())),
        5 => ClientMsg::Ack {
            tick: Tick::new(kani::any()),
        },
        6 => ClientMsg::Camera(CameraTarget {
            position: Vec2::ZERO,
            height: Fixed::ZERO,
            distance: Fixed::ZERO,
        }),
        7 => ClientMsg::Match(MatchAction::Leave),
        8 => ClientMsg::ViewAs { seat: None },
        9 => ClientMsg::Say(Line {
            to: Audience::All,
            body: Body::Text(String::new()),
        }),
        10 => ClientMsg::Compress(Codec::Deflate),
        11 => ClientMsg::SeatOrder {
            seq: kani::any(),
            order: SeatOrder::Glyph,
            seen: None,
        },
        _ => ClientMsg::Cheat {
            seq: kani::any(),
            unit: None,
            cheat: Box::new(Cheat::Refresh),
            seen: None,
        },
    }
}

fn symbolic_decode(_body: &[u8]) -> Result<ClientMsg, ()> {
    if kani::any() {
        Ok(any_client_msg())
    } else {
        Err(())
    }
}

/// When a connection opened, when it is over unless the peer is let in, and some moment since.
struct Window {
    opened: MonoTime,
    cutoff: MonoTime,
    now: MonoTime,
}

fn any_window() -> Window {
    let opened_ms: u32 = kani::any();
    let window_ms: u32 = kani::any();
    let since_ms: u32 = kani::any();
    kani::assume(opened_ms <= 1_000_000);
    kani::assume(window_ms > 0 && window_ms <= 60_000);
    kani::assume(since_ms <= window_ms + 20_000);
    let at = |ms: u32| MonoTime(u64::from(ms) * 1_000_000);
    Window {
        opened: at(opened_ms),
        cutoff: at(opened_ms + window_ms),
        now: at(opened_ms + since_ms),
    }
}

fn some_rate(opened: MonoTime) -> Allowance {
    Allowance::new(
        NonZeroU32::new(60).unwrap_or(NonZeroU32::MIN),
        Arc::new(AtomicU32::new(0)),
        opened,
    )
}

/// The first layer: a peer the host never let in is over by the cutoff, whatever it went through.
fn check_never_welcomed(conn: Conn, cutoff: MonoTime) {
    if conn.is_draining() {
        assert!(conn.deadline().is_some_and(|until| until <= cutoff));
    } else if !conn.is_closed() {
        assert!(!conn.is_welcomed());
        assert!(conn.deadline() == Some(cutoff));
    }
    assert!(conn.expire(cutoff).is_closed());
}

/// Proves `AwaitPreamble::feed` is total across split, whole, build-mismatch, bad-magic, and
/// overdue preambles, and that a verified peer keeps the cutoff it had.
#[kani::proof]
#[kani::unwind(34)]
fn conn_preamble_total() {
    let Window {
        opened,
        cutoff,
        now,
    } = any_window();
    let pre_state = AwaitPreamble::new(TEST_BUILD_ID, cutoff, some_rate(opened));

    let mode: u8 = kani::any();
    let next = match mode % 4 {
        0 => {
            let split: usize = kani::any();
            kani::assume(split > 0 && split < VALID_PREAMBLE.len());
            let mut p1 = &VALID_PREAMBLE[..split];
            match pre_state.feed(now, &mut p1) {
                Ok(PreambleTransition::Pending(still)) => {
                    assert!(now < cutoff);
                    let mut p2 = &VALID_PREAMBLE[split..];
                    match still.feed(now, &mut p2) {
                        Ok(PreambleTransition::Ready(h)) => {
                            assert!(p2.is_empty());
                            kani::cover!(true, "split preamble completes to AwaitHello");
                            Conn::AwaitHello(h)
                        }
                        Ok(PreambleTransition::Pending(_)) => {
                            panic!("40 bytes must complete preamble")
                        }
                        Err(r) => Conn::Closed(r),
                    }
                }
                Ok(PreambleTransition::Ready(_)) => panic!("strict prefix cannot complete"),
                Err(r) => {
                    assert!(now >= cutoff);
                    assert_eq!(r, CloseReason::Gone);
                    kani::cover!(true, "expired preamble closes cleanly with Gone");
                    Conn::Closed(r)
                }
            }
        }
        1 => {
            let mut slice = VALID_PREAMBLE.as_slice();
            match pre_state.feed(now, &mut slice) {
                Ok(PreambleTransition::Ready(h)) => {
                    assert!(now < cutoff);
                    assert!(slice.is_empty());
                    Conn::AwaitHello(h)
                }
                Ok(PreambleTransition::Pending(_)) => panic!("40 bytes must complete"),
                Err(r) => {
                    assert!(now >= cutoff);
                    Conn::Closed(r)
                }
            }
        }
        2 => {
            let mut slice = WRONG_PREAMBLE.as_slice();
            match pre_state.feed(now, &mut slice) {
                Err(r) => {
                    if now < cutoff {
                        assert_eq!(
                            r,
                            CloseReason::Breach(Breach::BuildMismatch {
                                theirs: WRONG_BUILD_ID,
                            })
                        );
                        kani::cover!(true, "wrong build id breaches BuildMismatch");
                    }
                    Conn::Closed(r)
                }
                Ok(_) => panic!("mismatched build must never succeed"),
            }
        }
        _ => {
            let bad_byte: u8 = kani::any();
            kani::assume(bad_byte != WIRE_PREAMBLE_MAGIC[0]);
            let buf = [bad_byte; PREAMBLE_LEN];
            let mut slice = buf.as_slice();
            match pre_state.feed(now, &mut slice) {
                Err(r) => {
                    if now < cutoff {
                        assert_eq!(r, CloseReason::Breach(Breach::Unframed));
                        kani::cover!(true, "bad magic breaches Unframed");
                    }
                    Conn::Closed(r)
                }
                Ok(_) => panic!("bad magic must never succeed"),
            }
        }
    };
    check_never_welcomed(next, cutoff);
}

/// The states of `state::Conn` but the one ahead of the preamble, and whether the host never let
/// the peer in.
fn any_verified_conn(cutoff: MonoTime, rate: Allowance) -> (Conn, bool) {
    let await_hello = AwaitHello::new(cutoff, rate);
    let state: u8 = kani::any();
    match state % 7 {
        0 => (Conn::AwaitHello(await_hello), true),
        1 => (Conn::AwaitWelcome(await_hello.hello()), true),
        2 => (Conn::AwaitWelcome(await_hello.hello()).greet(), false),
        3 => (Conn::AwaitWelcome(await_hello.hello()).seat(), false),
        4 => {
            let until = MonoTime(kani::any());
            (
                Conn::AwaitWelcome(await_hello.hello()).enter_draining(until),
                true,
            )
        }
        5 => {
            let until = MonoTime(kani::any());
            (
                Conn::AwaitHello(await_hello).seat().enter_draining(until),
                false,
            )
        }
        _ => (Conn::Closed(CloseReason::Gone), true),
    }
}

/// Which way the messages of a peer in this state may go.
fn check_event(was: (bool, bool, bool), event: &Option<ConnEvent>) {
    let (awaited_hello, awaited_welcome, welcomed) = was;
    match event {
        Some(ConnEvent::Hello(_)) => assert!(awaited_hello),
        Some(ConnEvent::Early(_)) => assert!(awaited_welcome),
        Some(ConnEvent::Message(_)) => assert!(welcomed),
        Some(ConnEvent::Echo { .. }) => assert!(awaited_hello || awaited_welcome || welcomed),
        Some(ConnEvent::Closed(_)) | None => {}
    }
}

/// Inductive proof over all 7 states and all 13 `ClientMsg` variants of `state::Conn`:
/// - `step_decoded`, `greet`, `seat`, `enter_draining`, `drain_bytes`, and `expire` never panic.
/// - Only a peer that was let in has its messages delivered. What it says between its Hello and
///   the welcome is marked as early, and anything but a Hello ahead of it closes the connection.
/// - Only a seat gives the permit a receipt takes.
/// - A peer never let in is over by its cutoff.
/// - Draining ends once more than its cap was drained.
#[kani::proof]
#[kani::unwind(6)]
fn conn_typestate_total() {
    let Window {
        opened,
        cutoff,
        now,
    } = any_window();
    let rate = some_rate(opened);
    let (conn, never_welcomed) = if kani::any() {
        (Conn::new(TEST_BUILD_ID, cutoff, rate), true)
    } else {
        any_verified_conn(cutoff, rate)
    };

    let was = (
        conn.is_awaiting_hello(),
        conn.is_awaiting_welcome(),
        conn.is_welcomed(),
    );
    let (awaited_hello, awaited_welcome, welcomed) = was;
    let was_seated = conn.permit().is_some();
    let action: u8 = kani::any();
    let next = match action % 5 {
        0 => {
            let msg = any_client_msg();
            let is_hello = matches!(msg, ClientMsg::Hello { .. });
            let is_control = matches!(msg, ClientMsg::Pong | ClientMsg::Probe { .. });
            let (next, event) = conn.step_decoded(msg);
            check_event(was, &event);
            if awaited_hello && is_hello {
                assert!(next.is_awaiting_welcome());
                assert!(matches!(event, Some(ConnEvent::Hello(_))));
                kani::cover!(true, "a Hello has the peer await its welcome");
            } else if awaited_hello && !is_control {
                assert!(next.is_closed());
                kani::cover!(
                    true,
                    "anything else ahead of the Hello closes the connection"
                );
            } else if awaited_welcome && !is_control {
                assert!(next.is_awaiting_welcome());
                assert!(matches!(event, Some(ConnEvent::Early(_))));
                kani::cover!(true, "a message ahead of the welcome is marked as early");
            }
            next
        }
        1 => {
            let to_seat: bool = kani::any();
            let next = if to_seat { conn.seat() } else { conn.greet() };
            let can_be_let_in = awaited_hello || awaited_welcome || welcomed;
            assert!(next.is_welcomed() == can_be_let_in);
            assert!(next.permit().is_some() == (was_seated || to_seat && can_be_let_in));
            kani::cover!(
                awaited_welcome && next.permit().is_some(),
                "the welcome comes with a seat"
            );
            next
        }
        2 => {
            let until = MonoTime(kani::any());
            let before = conn.deadline();
            let next = conn.enter_draining(until);
            assert!(next.is_closed() || next.is_draining());
            if let (Some(before), Some(after)) = (before, next.deadline()) {
                assert!(after <= before);
                kani::cover!(before < until, "being let go gives nobody more time");
            }
            next
        }
        3 => {
            let was_draining = conn.is_draining();
            let count: usize = kani::any();
            let (next, event) = conn.drain_bytes(now, count);
            assert!(matches!(event, None | Some(ConnEvent::Closed(_))));
            if was_draining && count > MAX_LET_GO_DRAIN_BYTES {
                assert!(next.is_closed());
                kani::cover!(!never_welcomed, "a peer let go is cut off past the cap");
            }
            next
        }
        _ => conn.expire(now),
    };
    if never_welcomed && !next.is_welcomed() {
        check_never_welcomed(next, cutoff);
    }
}

/// Proves framing + rate-limit + symbolic decode totality (`receive_frame_with`) across every
/// state a frame can reach, and that it keeps to the cutoff and to who may be heard.
#[kani::proof]
#[kani::unwind(6)]
fn conn_receive_frame_total() {
    let Window {
        opened,
        cutoff,
        now,
    } = any_window();
    let (conn, never_welcomed) = any_verified_conn(cutoff, some_rate(opened));
    let was = (
        conn.is_awaiting_hello(),
        conn.is_awaiting_welcome(),
        conn.is_welcomed(),
    );
    let frame: [u8; 6] = kani::any();
    let (next, event) = conn.receive_frame_with(now, &frame, symbolic_decode);
    check_event(was, &event);
    kani::cover!(
        matches!(
            event,
            Some(ConnEvent::Closed(CloseReason::Breach(
                Breach::Oversized { .. }
            )))
        ),
        "receive_frame_with rejects oversized frame prefix"
    );
    kani::cover!(
        matches!(
            event,
            Some(ConnEvent::Closed(CloseReason::Breach(Breach::Undecodable)))
        ),
        "receive_frame_with rejects undecodable frame payload"
    );
    kani::cover!(
        matches!(event, Some(ConnEvent::Early(_))),
        "a frame ahead of the welcome is marked as early"
    );
    if never_welcomed {
        check_never_welcomed(next, cutoff);
    }
}

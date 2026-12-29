#![cfg(kani)]
//! Bounded Kani proofs of what an order rests on in the world: the purse it is paid from, the line it waits in, the leave to
//! scan and the queue of a unit.
//!
//! Each proves the code that the match runs. Where that code reads the world, which is too large for the prover, the world
//! hands what it read to a part that needs no world: [`Purse`], [`OrderLine`] and [`ScanPermit`].

use std::collections::VecDeque;

use dotaoss_core::ScanLedger;
use dotaoss_core::rules::{
    MAX_HELD_GOLD, MAX_ORDER_DELAY_TICKS, MAX_ORDERS_PER_TICK, MAX_QUEUED_ORDERS, SCAN_MAX_CHARGES,
    SCAN_RECHARGE_TICKS,
};
use dotaoss_proto::{Fixed, MAX_SCAN_RADARS, RejectReason, Team, Vec2};

use crate::game::{
    DueOrder, GoldPool, OrderLine, OrderQueue, Purse, Queued, Radar, ResolvedOrder, ScanPermit,
    ScanSide,
};

// ---------------------------------------------------------------------------
// C6: purse_invariant (gate)
// ---------------------------------------------------------------------------
fn assert_whole(purse: Purse) {
    assert!(0 <= purse.reliable());
    assert!(purse.reliable() <= purse.gold());
    assert!(purse.gold() <= MAX_HELD_GOLD);
}

/// One change of a purse by any amount moves the gold it is for by all that fits, and no other.
fn change(purse: &mut Purse, amount: i32) {
    let before = *purse;
    let room = MAX_HELD_GOLD - before.gold();
    match kani::any::<u8>() % 5 {
        0 => {
            let paid = purse.earn(amount, GoldPool::Unreliable);
            assert_eq!(paid, amount.clamp(0, room));
            assert_eq!(purse.gold(), before.gold() + paid);
            assert_eq!(purse.reliable(), before.reliable());
            kani::cover!(0 < paid && paid < amount, "a full purse takes a part");
        }
        1 => {
            let paid = purse.earn(amount, GoldPool::Reliable);
            assert_eq!(paid, amount.clamp(0, room));
            assert_eq!(purse.gold(), before.gold() + paid);
            assert_eq!(purse.reliable(), before.reliable() + paid);
        }
        2 => {
            let paid = purse.spend(amount);
            assert_eq!(paid.is_ok(), (0..=before.gold()).contains(&amount));
            if paid.is_ok() {
                assert_eq!(purse.gold(), before.gold() - amount);
                let of_the_reliable = (amount - before.unreliable()).max(0);
                assert_eq!(purse.reliable(), before.reliable() - of_the_reliable);
                kani::cover!(of_the_reliable > 0, "a price reaches the reliable gold");
            } else {
                assert_eq!(*purse, before);
                kani::cover!(amount < 0, "a negative price is refused");
                kani::cover!(amount > 0, "a price above the purse is refused");
            }
        }
        3 => {
            purse.adjust(amount);
            let moved = amount.clamp(-before.unreliable(), room);
            assert_eq!(purse.gold(), before.gold() + moved);
            assert_eq!(purse.reliable(), before.reliable());
            kani::cover!(amount < moved, "no more is taken than there is");
        }
        _ => {
            purse.adjust_reliable(amount);
            let moved = amount.clamp(-before.reliable(), room);
            assert_eq!(purse.gold(), before.gold() + moved);
            assert_eq!(purse.reliable(), before.reliable() + moved);
        }
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn purse_invariant() {
    // Any gold, of which any part is reliable: every purse there can be, whatever led to it.
    let mut purse = Purse::starting(kani::any());
    assert_whole(purse);
    purse.adjust_reliable(kani::any());
    assert_whole(purse);
    kani::cover!(
        0 < purse.reliable() && 0 < purse.unreliable() && purse.gold() < MAX_HELD_GOLD,
        "the changes start from a purse of both kinds with room left"
    );
    for _ in 0..3 {
        change(&mut purse, kani::any());
        assert_whole(purse);
    }
    kani::cover!(purse.gold() == MAX_HELD_GOLD, "a full purse");
    kani::cover!(purse.gold() == 0, "an empty purse");
}

// ---------------------------------------------------------------------------
// C7: delay_line_core (ext)
// ---------------------------------------------------------------------------
// By induction: any line that can stand, whatever led to it, takes one order or has one tick released, and still is one that
// can stand. So the four claims hold after any number of orders and ticks, for lines of at most `MOST_HELD` orders.

/// The most orders of a line drawn here: all that a line of two orders a tick and one tick of delay can hold.
const MOST_HELD: usize = 4;

/// An order as the line sees one: something to tell it from the others, and which orders it replaces. With its due tick it takes
/// eight bytes, which the line moves at once.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Given {
    number: u8,
    body: u8,
}

/// What a line holds, from front to back.
#[derive(Clone, Copy)]
struct Held {
    count: usize,
    dues: [u32; MOST_HELD + 1],
    orders: [Given; MOST_HELD + 1],
}

impl Held {
    const NOTHING: Self = Self {
        count: 0,
        dues: [0; MOST_HELD + 1],
        orders: [Given { number: 0, body: 0 }; MOST_HELD + 1],
    };

    fn of<const PER_TICK: usize, const LATEST: u32>(
        line: &OrderLine<Given, PER_TICK, LATEST>,
    ) -> Self {
        let mut held = Self::NOTHING;
        for order in line.iter() {
            held.add(order.due, order.order);
        }
        held
    }

    fn add(&mut self, due: u32, order: Given) {
        self.dues[self.count] = due;
        self.orders[self.count] = order;
        self.count += 1;
    }

    fn due_on(&self, due: u32) -> usize {
        let mut count = 0;
        for at in 0..=MOST_HELD {
            count += usize::from(at < self.count && self.dues[at] == due);
        }
        count
    }

    /// Whether a line may hold this while the world stands on `tick`: none late, none later than `LATEST` allows, none
    /// before one given sooner, and so, the dues being in order, no more on a tick than `PER_TICK`.
    fn stands<const PER_TICK: usize, const LATEST: u32>(&self, tick: u32) -> bool {
        let mut stands = true;
        for at in 0..=MOST_HELD {
            if at < self.count {
                stands &= tick < self.dues[at] && self.dues[at] <= tick + 1 + LATEST;
                if at > 0 {
                    stands &= self.dues[at - 1] <= self.dues[at];
                    stands &= self.orders[at - 1].number < self.orders[at].number;
                }
                if at >= PER_TICK {
                    stands &= self.dues[at - PER_TICK] != self.dues[at];
                }
            }
        }
        stands
    }

    /// This is what `other` holds once its first `gone` orders are out.
    fn assert_rest_of(&self, other: &Self, gone: usize) {
        assert_eq!(self.count + gone, other.count);
        for at in 0..=MOST_HELD {
            if at < self.count {
                assert_eq!(self.dues[at], other.dues[at + gone]);
                assert!(self.orders[at] == other.orders[at + gone]);
            }
        }
    }
}

/// Any line of `count` orders that can stand on `tick`, with the tick its last order was given on and what that was due.
fn any_line<const PER_TICK: usize, const LATEST: u32>(
    count: usize,
    tick: u32,
) -> (OrderLine<Given, PER_TICK, LATEST>, Held, Option<(u32, u32)>) {
    let mut held = Held::NOTHING;
    let mut orders = VecDeque::with_capacity(MOST_HELD + 1);
    for _ in 0..count {
        let (due, order) = (
            kani::any(),
            Given {
                number: kani::any(),
                body: kani::any(),
            },
        );
        kani::assume(order.number < u8::MAX);
        held.add(due, order);
        orders.push_back(DueOrder { due, order });
    }
    kani::assume(held.stands::<PER_TICK, LATEST>(tick));
    let burst: Option<(u32, u32)> = kani::any();
    match burst {
        Some((given, due)) => {
            kani::assume(given <= tick && given < due && due - given <= LATEST + 1);
            kani::assume(count == 0 || held.dues[count - 1] <= due);
        }
        None => kani::assume(count == 0),
    }
    (OrderLine::standing(orders, burst), held, burst)
}

fn give<const PER_TICK: usize, const LATEST: u32>(count: usize, tick: u32) {
    let (mut line, before, burst) = any_line::<PER_TICK, LATEST>(count, tick);
    let wait: u32 = kani::any();
    kani::assume(wait <= LATEST);
    let due = line
        .burst_due(tick)
        .unwrap_or_else(|| line.due_after(tick, wait));
    let order = Given {
        number: u8::MAX,
        body: kani::any(),
    };
    let replaces_any: bool = kani::any();

    let mut expected = Held::NOTHING;
    for at in 0..count {
        let same_body = before.orders[at].body == order.body;
        if !(before.dues[at] == due && replaces_any && same_body) {
            expected.add(before.dues[at], before.orders[at]);
        }
    }
    let full = expected.due_on(due) == PER_TICK;
    kani::cover!(
        full || PER_TICK > MOST_HELD,
        "an order there is no room for, if these lines can lack it"
    );
    let taken = line.give(tick, due, order, |other| {
        replaces_any && other.body == order.body
    });
    let after = Held::of(&line);
    if full {
        assert_eq!(taken, Err(RejectReason::QueueFull));
        after.assert_rest_of(&before, 0);
        if let Some((given, due)) = burst {
            assert_eq!(line.burst_due(given), Some(due));
        }
    } else {
        assert_eq!(taken, Ok(()));
        kani::cover!(expected.count < count, "an order in the place of another");
        expected.add(due, order);
        after.assert_rest_of(&expected, 0);
        assert_eq!(line.burst_due(tick), Some(due));
    }
    assert!(after.count <= OrderLine::<Given, PER_TICK, LATEST>::MOST);
    assert!(after.stands::<PER_TICK, LATEST>(tick));
}

fn release<const PER_TICK: usize, const LATEST: u32>(count: usize, tick: u32) {
    let (mut line, before, burst) = any_line::<PER_TICK, LATEST>(count, tick);
    let due = before.due_on(tick + 1);
    for at in 0..count {
        let released = line.release(tick + 1);
        assert_eq!(released.is_some(), at < due);
        if let Some(released) = released {
            assert_eq!(released.due, tick + 1);
            assert!(released.order == before.orders[at]);
            kani::cover!(true, "an order takes effect");
        }
    }
    assert!(line.release(tick + 1).is_none());
    let after = Held::of(&line);
    after.assert_rest_of(&before, due);
    assert!(after.stands::<PER_TICK, LATEST>(tick + 1));
    kani::cover!(0 < due && due < count, "some orders go and others wait");
    if let Some((given, due)) = burst {
        assert_eq!(line.burst_due(given), Some(due));
    }
}

/// A tick that leaves room for the latest due tick after the next one: no match lasts the four years that others take.
fn any_tick() -> u32 {
    let tick = kani::any();
    kani::assume(tick < u32::MAX - MAX_ORDER_DELAY_TICKS - 1);
    tick
}

fn give_to_any_line<const PER_TICK: usize, const LATEST: u32>() {
    let tick = any_tick();
    match kani::any::<u8>() {
        0 => give::<PER_TICK, LATEST>(0, tick),
        1 => give::<PER_TICK, LATEST>(1, tick),
        2 => give::<PER_TICK, LATEST>(2, tick),
        3 => give::<PER_TICK, LATEST>(3, tick),
        _ => give::<PER_TICK, LATEST>(MOST_HELD, tick),
    }
}

fn release_from_any_line<const PER_TICK: usize, const LATEST: u32>() {
    let tick = any_tick();
    match kani::any::<u8>() {
        0 => release::<PER_TICK, LATEST>(0, tick),
        1 => release::<PER_TICK, LATEST>(1, tick),
        2 => release::<PER_TICK, LATEST>(2, tick),
        3 => release::<PER_TICK, LATEST>(3, tick),
        _ => release::<PER_TICK, LATEST>(MOST_HELD, tick),
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn delay_line_core_gives() {
    assert_eq!(OrderLine::<Given, 2, 1>::MOST, MOST_HELD);
    assert_eq!(Held::of(&OrderLine::<Given, 2, 1>::new()).count, 0);
    give_to_any_line::<2, 1>();
    kani::cover!(true, "a line of two orders a tick takes one");
}

#[kani::proof]
#[kani::unwind(7)]
fn delay_line_core_releases() {
    release_from_any_line::<2, 1>();
    kani::cover!(true, "a line of two orders a tick lets a tick go");
}

/// The limits of a match, for lines of at most four orders.
#[kani::proof]
#[kani::unwind(7)]
fn delay_line_core_gives_at_match_limits() {
    give_to_any_line::<MAX_ORDERS_PER_TICK, MAX_ORDER_DELAY_TICKS>();
    kani::cover!(true, "the line of a match takes an order");
}

#[kani::proof]
#[kani::unwind(7)]
fn delay_line_core_releases_at_match_limits() {
    release_from_any_line::<MAX_ORDERS_PER_TICK, MAX_ORDER_DELAY_TICKS>();
    kani::cover!(true, "the line of a match lets a tick go");
}

// ---------------------------------------------------------------------------
// C8: scan_permit (gate)
// ---------------------------------------------------------------------------
fn any_radar() -> Radar {
    Radar {
        at: Vec2 {
            x: Fixed { raw: kani::any() },
            y: Fixed { raw: kani::any() },
        },
        ticks_left: kani::any(),
        next_look: kani::any(),
        found: kani::any(),
    }
}

fn any_ledger() -> ScanLedger {
    let ledger = ScanLedger {
        charges: kani::any(),
        next_charge: kani::any(),
    };
    kani::assume(ledger.charges <= SCAN_MAX_CHARGES);
    kani::assume(ledger.next_charge.is_none() || ledger.charges < SCAN_MAX_CHARGES);
    ledger
}

#[kani::proof]
#[kani::unwind(6)]
fn scan_permit() {
    let clock: u32 = kani::any();
    let mut ledger = any_ledger();
    ledger.catch_up(clock);
    let mut side = kani::any::<bool>().then(|| ScanSide {
        ledger: any_ledger(),
        radars: [(); MAX_SCAN_RADARS].map(|()| kani::any::<bool>().then(any_radar)),
    });
    let looking = side.map_or(0, |side| side.radars.iter().flatten().count());
    let mut spent = ledger;
    let charged = spent.spend(clock);

    match ScanPermit::of(0, Team::Radiant, side.as_ref(), ledger, clock) {
        Ok(permit) => {
            assert!(charged);
            assert!(looking < MAX_SCAN_RADARS);
            let (before, radar) = (side, any_radar());
            permit.set_up(&mut side, radar);
            let after = side.expect("a scan was set up");
            assert_eq!(after.ledger, spent);
            assert_eq!(after.ledger.charges, ledger.charges - 1);
            // A wait for a charge that runs goes on, and where none does one begins.
            let next = clock.saturating_add(SCAN_RECHARGE_TICKS);
            assert_eq!(after.ledger.next_charge, ledger.next_charge.or(Some(next)));
            assert_eq!(after.radars.iter().flatten().count(), looking + 1);
            let radars = before.map_or([None; MAX_SCAN_RADARS], |side| side.radars);
            let mut taken = 0;
            for at in 0..MAX_SCAN_RADARS {
                if after.radars[at] != radars[at] {
                    assert!(radars[at].is_none());
                    assert!(after.radars[at] == Some(radar));
                    taken += 1;
                }
            }
            assert_eq!(taken, 1);
            kani::cover!(
                ledger.next_charge.is_none(),
                "a wait for the next charge begins"
            );
            kani::cover!(before.is_none(), "the first scan of a side");
            kani::cover!(looking + 1 == MAX_SCAN_RADARS, "the last free place");
        }
        Err(reason) => {
            assert_eq!(reason, RejectReason::NoScanCharge);
            assert!(!charged || looking == MAX_SCAN_RADARS);
            kani::cover!(!charged, "no charge");
            kani::cover!(charged, "no free place");
        }
    }
}

// ---------------------------------------------------------------------------
// C9: order_queue_bounds (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(35)]
fn order_queue_bounds() {
    let first: u32 = kani::any();
    let queued = |number: usize| Queued {
        order: ResolvedOrder::LearnAttributeBonus,
        seq: first.wrapping_add(number as u32),
        giver: None,
        layout_epoch: 0,
        resumed: false,
    };
    let mut queue = OrderQueue::default();
    for number in 0..=MAX_QUEUED_ORDERS {
        let full = queue.is_full();
        assert_eq!(full, number == MAX_QUEUED_ORDERS);
        assert_eq!(queue.push(queued(number)), !full);
        assert_eq!(
            queue.iter().size_hint().0,
            (number + 1).min(MAX_QUEUED_ORDERS)
        );
        kani::cover!(full, "a full queue takes no more");
    }
    assert!(queue.pop().is_some_and(|next| next.seq == first));
    assert!(queue.push(queued(MAX_QUEUED_ORDERS)));
    assert!(!queue.push(queued(0)));
    assert!(
        queue
            .iter()
            .enumerate()
            .all(|(at, held)| held.seq == first.wrapping_add(at as u32 + 1))
    );
    kani::cover!(queue.is_full(), "a place that is freed is taken again");
}

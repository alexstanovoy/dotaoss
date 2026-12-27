//! Orders in flight between a seat and the simulation.

use std::collections::VecDeque;

use dotaoss_core::rules::{MAX_ORDER_DELAY_TICKS, MAX_ORDERS_PER_TICK};
use dotaoss_proto::{
    EntityId, OrderDelayView, RecordedOrder, RejectReason, SlotId, SlotOrder, Team,
};

use crate::engine::{Specimen, StateHash};
use crate::game::{
    Command, Drift, Entity, Event, MatchConfig, OrderTag, Stream, World, WorldOrder,
};

/// How late one seat's orders take effect, in ticks past the earliest tick
/// each one could.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OrderDelay {
    /// Ticks every order waits.
    pub base: u32,
    /// Most ticks one order waits on top of `base`, drawn evenly from
    /// `0..=jitter` on the seat's own hidden stream. Zero draws nothing.
    pub jitter: u32,
}

impl OrderDelay {
    /// Every order takes effect on the earliest tick it can.
    pub const NONE: OrderDelay = OrderDelay { base: 0, jitter: 0 };
}

/// Why the order delays of a match were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderDelayError {
    /// Base and jitter together exceed [`MAX_ORDER_DELAY_TICKS`].
    TooLong { base: u32, jitter: u32 },
    /// Neither one delay for every seat nor one per seat.
    SeatCount { seats: usize, delays: usize },
}

impl core::fmt::Display for OrderDelayError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            OrderDelayError::TooLong { base, jitter } => write!(
                f,
                "order delay of {base} ticks plus {jitter} of jitter exceeds {MAX_ORDER_DELAY_TICKS}"
            ),
            OrderDelayError::SeatCount { seats, delays } => write!(
                f,
                "{delays} order delays for {seats} seats; give one for all or one per seat"
            ),
        }
    }
}

impl std::error::Error for OrderDelayError {}

/// Whether `delays` may hold back the orders of a match of `seats` seats:
/// nothing, one delay for every seat or one per seat, each within
/// [`MAX_ORDER_DELAY_TICKS`].
pub fn check_order_delays(delays: &[OrderDelay], seats: usize) -> Result<(), OrderDelayError> {
    if !(delays.len() <= 1 || delays.len() == seats) {
        return Err(OrderDelayError::SeatCount {
            seats,
            delays: delays.len(),
        });
    }
    for delay in delays {
        if delay.base.saturating_add(delay.jitter) > MAX_ORDER_DELAY_TICKS {
            return Err(OrderDelayError::TooLong {
                base: delay.base,
                jitter: delay.jitter,
            });
        }
    }
    Ok(())
}

/// An order that did not take effect when its tick came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RefusedOrder {
    pub slot: SlotId,
    pub seq: u32,
    pub reason: RejectReason,
}

#[derive(Clone, Copy, Debug)]
pub struct AbilityOrderStamp {
    pub unit: Entity,
    pub epoch: u32,
}

#[derive(Clone, Debug)]
pub struct ReleasedOrder {
    /// Validated, book-resolved command executed by the world.
    pub cmd: Command,
    /// Clamped HUD/view order recorded into `ReplayRecord::Orders` and live
    /// order mirrors so recorded slots match the projected HUD bar on tick `T - 1`.
    /// Absent for trusted/unrecorded test helpers.
    pub recorded: Option<RecordedOrder>,
    /// Ability-book layout stamp verified at release and application.
    pub ability: Option<AbilityOrderStamp>,
}

/// An order and the tick it takes effect on.
#[derive(Clone, Debug)]
pub struct DueOrder<T> {
    pub due: u32,
    pub order: T,
}

/// Orders in flight, whatever they say: when each is due, which of them a new one replaces, and how many there may be. At most
/// `PER_TICK` fall due on one tick, and each is due at most `LATEST` ticks past the earliest one it could be.
#[derive(Clone, Debug)]
pub struct OrderLine<T, const PER_TICK: usize, const LATEST: u32> {
    /// Due ticks never decrease from front to back: orders never overtake
    /// one another. Those due on one tick stand in the order given.
    held: VecDeque<DueOrder<T>>,
    /// The tick the world stood on when the seat last gave an order, and
    /// the tick that order was due: every order given while the world
    /// stands on one tick is due together.
    burst: Option<(u32, u32)>,
}

impl<T, const PER_TICK: usize, const LATEST: u32> OrderLine<T, PER_TICK, LATEST> {
    /// The most orders in flight: every tick one may still be waiting for, full.
    pub const MOST: usize = (LATEST as usize + 1) * PER_TICK;

    pub fn new() -> Self {
        Self {
            held: VecDeque::with_capacity(LATEST as usize + 1),
            burst: None,
        }
    }

    /// A line in the middle of a match, for a proof to go on from.
    #[cfg(all(test, kani))]
    pub fn standing(held: VecDeque<DueOrder<T>>, burst: Option<(u32, u32)>) -> Self {
        Self { held, burst }
    }

    pub fn iter(&self) -> impl Iterator<Item = &DueOrder<T>> {
        self.held.iter()
    }

    /// When an order given on `tick` is due if one was given on it before.
    pub fn burst_due(&self, tick: u32) -> Option<u32> {
        self.burst
            .filter(|(given, _)| *given == tick)
            .map(|(_, due)| due)
    }

    /// When the first order given on `tick` is due if it waits `wait` ticks: no sooner than those before it.
    pub fn due_after(&self, tick: u32, wait: u32) -> u32 {
        let earliest = tick.saturating_add(1).saturating_add(wait);
        self.held
            .back()
            .map_or(earliest, |last| earliest.max(last.due))
    }

    /// Takes an order given on `tick` in, last of those due on `due`, in the place of those due then that it `replaces`. One
    /// there is no room for is refused before anything is changed.
    pub fn give(
        &mut self,
        tick: u32,
        due: u32,
        order: T,
        replaces: impl Fn(&T) -> bool,
    ) -> Result<(), RejectReason> {
        debug_assert!(
            self.held.back().is_none_or(|last| last.due <= due),
            "an order overtakes another"
        );
        let stays = |held: &DueOrder<T>| held.due != due || !replaces(&held.order);
        let (mut staying, mut due_then) = (0, 0);
        for held in self.held.iter().filter(|held| stays(held)) {
            staying += 1;
            due_then += usize::from(held.due == due);
        }
        if due_then >= PER_TICK || staying >= Self::MOST {
            return Err(RejectReason::QueueFull);
        }
        if staying < self.held.len() {
            self.held.retain(stays);
        }
        self.burst = Some((tick, due));
        self.held.push_back(DueOrder { due, order });
        Ok(())
    }

    /// Takes the next order out that is due by `next`.
    pub fn release(&mut self, next: u32) -> Option<DueOrder<T>> {
        self.held.pop_front_if(|held| held.due <= next)
    }

    pub fn clear(&mut self) {
        self.held.clear();
        self.burst = None;
    }
}

impl<T, const PER_TICK: usize, const LATEST: u32> Default for OrderLine<T, PER_TICK, LATEST> {
    fn default() -> Self {
        Self::new()
    }
}

/// An accepted order on its way.
#[derive(Clone, Debug)]
struct HeldOrder {
    /// The unit it is for, as the world named it when it was given; nothing
    /// for an order that needs no body.
    key: Option<EntityId>,
    /// Validated, book-resolved command executed by the world.
    cmd: Command,
    /// Clamped pre-book HUD/view order preserved for replay recording.
    recorded: RecordedOrder,
    ability: Option<AbilityOrderStamp>,
    admitted_at: u32,
    /// The tick of the view it was given on, as its sender said.
    seen: Option<u32>,
    connection: Option<dotaoss_proto::PlayerId>,
}

/// One seat's orders in flight.
#[derive(Clone, Debug)]
struct SeatLine {
    slot: SlotId,
    team: Team,
    delay: OrderDelay,
    stream: Stream,
    orders: OrderLine<HeldOrder, MAX_ORDERS_PER_TICK, MAX_ORDER_DELAY_TICKS>,
    /// The delay the latest applied order that named its view took effect
    /// with. Absent until one does.
    measured: Option<u32>,
    settled: Option<dotaoss_proto::OrderSettlement>,
}

/// Every seat's orders in flight, and how late each seat's took effect.
///
/// Every order is validated when it is given and again on the tick it takes
/// effect. With no delay the two see the same world.
#[derive(Clone, Debug)]
pub struct DelayLine {
    /// One line per seat, in slot order.
    seats: Vec<SeatLine>,
}

impl DelayLine {
    /// The lines of a match: `delays` holds nothing for no delay, one delay
    /// for every seat, or one per seat in slot order.
    pub fn new(cfg: &MatchConfig, delays: &[OrderDelay]) -> Result<DelayLine, OrderDelayError> {
        check_order_delays(delays, cfg.picks.len())?;
        let rng = cfg.rng();
        let lines = cfg
            .picks
            .iter()
            .enumerate()
            .map(|(i, pick)| SeatLine {
                slot: pick.slot,
                team: pick.team,
                delay: match delays.len() {
                    0 => OrderDelay::NONE,
                    1 => delays[0],
                    _ => delays[i],
                },
                stream: rng.for_order_delay(pick.slot),
                orders: OrderLine::new(),
                measured: None,
                settled: None,
            })
            .collect::<Vec<_>>();
        debug_assert!(lines.windows(2).all(|w| w[0].slot < w[1].slot));
        Ok(DelayLine { seats: lines })
    }

    /// Validates an order a seat gives while `world` stands on its tick and,
    /// when it is valid, sends it on its way. An unqueued order to a body
    /// replaces the body's orders due on the same tick. After Map2 completes,
    /// MatchOver cancels admitted orders without application or a separate
    /// refusal; advancing a completed world releases no commands.
    #[cfg(any(
        test,
        feature = "testing",
        feature = "unstable",
        feature = "test-support"
    ))]
    pub fn give(
        &mut self,
        world: &World,
        cmd: Command,
        seen: Option<u32>,
    ) -> Result<(), RejectReason> {
        self.give_from(world, cmd, seen, None)
    }

    /// Capture the connection identity on admission, before a later reconnect
    /// can replace the holder of this seat.
    pub fn give_from(
        &mut self,
        world: &World,
        mut cmd: Command,
        seen: Option<u32>,
        connection: Option<dotaoss_proto::PlayerId>,
    ) -> Result<(), RejectReason> {
        // The one door of a seat's orders: no ground off the map goes further,
        // and no order given on a view of a tick the world has not reached.
        if seen.is_some_and(|seen| seen > world.tick) {
            return Err(RejectReason::NotReady);
        }
        world.check_craft_view(&cmd, seen.unwrap_or(world.tick))?;
        let ability = world.stamp_ability_order(&cmd, seen)?;
        let clamped = cmd.order.on_map();
        let recorded = clamped
            .clone()
            .try_into_recorded(cmd.unit, cmd.queue)
            .ok_or(RejectReason::EmptySlot)?;
        cmd.order = world.resolve_order_slots(cmd.slot, cmd.unit, clamped)?;
        let Some(line) = self.seats.iter_mut().find(|line| line.slot == cmd.slot) else {
            return Err(RejectReason::NotYourUnit);
        };
        let (due, next_stream) = line.peek_due(world.tick);
        let has_pending_tx = line
            .orders
            .iter()
            .any(|held| held.due <= due && !held.order.cmd.order.queues());
        world.check_incoming_order(&cmd, has_pending_tx)?;
        let key = world.order_key(cmd.slot, cmd.unit, &cmd.order);
        let deferred = has_pending_tx && super::admission::inventory_dependent(&cmd.order);
        // What the body carries out (a move, an attack, a cast...) given
        // unqueued replaces what was given it on the same tick: the last
        // command of a tick is what the body does. What is carried out at
        // once (a purchase, a sale, a swap, learning, a cheat, the Glyph)
        // is no order to a body, and neither replaces nor is replaced:
        // several on a tick all go through, as Dota's purchases do.
        let body = |order: &WorldOrder| order.queues();
        let replaces = cmd.queue == dotaoss_proto::QueueMode::Now && body(&cmd.order) && !deferred;
        let order = HeldOrder {
            key,
            cmd,
            recorded,
            ability,
            admitted_at: world.tick,
            seen,
            connection,
        };
        line.orders.give(world.tick, due, order, |held| {
            replaces && held.key == key && body(&held.cmd.order)
        })?;
        line.stream = next_stream;
        Ok(())
    }

    /// Cancels pending network requests when a seat leaves permanently. An order already
    /// applied to its hero remains a world action, rather than a pending request here.
    pub fn cancel_slot(&mut self, slot: SlotId) {
        if let Some(line) = self.seats.iter_mut().find(|line| line.slot == slot) {
            line.orders.clear();
        }
    }

    /// Releases the next tick's player requests and advances the world,
    /// validating each immediately before application. The returned commands
    /// include admitted attempts refused at application, for the order tape;
    /// every refusal is appended to `refused`. A completed Map2 releases no
    /// commands and advances no tick; callers must not record a tick then.
    #[cfg(any(
        test,
        feature = "testing",
        feature = "unstable",
        feature = "test-support"
    ))]
    #[must_use]
    pub fn advance(
        &mut self,
        world: &mut World,
        refused: &mut Vec<RefusedOrder>,
    ) -> (Vec<SlotOrder>, Vec<Event>) {
        let mut released = Vec::new();
        let mut commands = Vec::new();
        let mut events = Vec::new();
        self.advance_into(world, refused, &mut released, &mut commands, &mut events);
        (commands, events)
    }

    /// Like [`Self::advance`], reusing caller-owned scratch and output buffers in place.
    pub fn advance_into(
        &mut self,
        world: &mut World,
        refused: &mut Vec<RefusedOrder>,
        released: &mut Vec<ReleasedOrder>,
        commands: &mut Vec<SlotOrder>,
        events: &mut Vec<Event>,
    ) {
        released.clear();
        commands.clear();
        events.clear();
        if !world.map2_finished() {
            for late in self.release_into(world, refused, released) {
                world.with_order_in_hand(late, |world| {
                    world.note_drift(Drift::new("an order outlived its tick"));
                });
            }
        }
        world.advance_admitted_into(released, commands, events);
        refused.append(&mut world.refused);
    }

    /// The orders that take effect on the tick after the one `world` stands
    /// on, seat by seat in slot order and each seat's in the order given,
    /// checked as at admission. Final validation of every request happens
    /// in [`World::revalidate`], in application order. Refusals found
    /// here are appended to `refused`, an order whose tick has passed among
    /// them: it drifted and is answered, by who gave it and its number, and
    /// the rest are released all the same.
    #[must_use]
    fn release_into(
        &mut self,
        world: &World,
        refused: &mut Vec<RefusedOrder>,
        commands: &mut Vec<ReleasedOrder>,
    ) -> Vec<OrderTag> {
        let next = world.tick + 1;
        let mut expired = Vec::new();
        for line in &mut self.seats {
            while let Some(DueOrder { due, order: held }) = line.orders.release(next) {
                let cmd = held.cmd;
                if due < next {
                    expired.push(OrderTag {
                        giver: line.slot,
                        seq: cmd.seq,
                        label: cmd.order.label(),
                    });
                    refused.push(RefusedOrder {
                        slot: line.slot,
                        seq: cmd.seq,
                        reason: RejectReason::NotReady,
                    });
                    continue;
                }
                line.settled = Some(dotaoss_proto::OrderSettlement {
                    connection: held.connection,
                    sequence: cmd.seq,
                    seen: held.seen.map(dotaoss_proto::Tick::new),
                    tick: dotaoss_proto::Tick::new(next),
                });
                let valid = world
                    .check_ability_stamp(&cmd.order, held.ability)
                    .and_then(|()| {
                        world.check_craft_view(&cmd, held.seen.unwrap_or(held.admitted_at))
                    })
                    .and_then(|()| world.check_incoming_order(&cmd, true));
                match valid {
                    Ok(()) => {
                        let recorded = if held.admitted_at < world.tick {
                            world
                                .view_order_slots(cmd.slot, cmd.unit, cmd.order.clone())
                                .and_then(|order| order.try_into_recorded(cmd.unit, cmd.queue))
                                .unwrap_or(held.recorded)
                        } else {
                            held.recorded
                        };
                        commands.push(ReleasedOrder {
                            cmd,
                            recorded: Some(recorded),
                            ability: held.ability,
                        });
                        if let Some(seen) = held.seen.filter(|&seen| seen < next) {
                            line.measured = Some(next - 1 - seen);
                        }
                    }
                    Err(reason) => refused.push(RefusedOrder {
                        slot: line.slot,
                        seq: cmd.seq,
                        reason,
                    }),
                }
            }
        }
        expired
    }

    /// The measured delays a view through `viewer` carries: every seat of
    /// that side, or of every side when absent, in slot order. A seat appears
    /// after its first applied order with a stamped view; its latest released
    /// command's settlement is carried alongside that measurement thereafter.
    #[cfg(any(
        test,
        feature = "testing",
        feature = "unstable",
        feature = "test-support"
    ))]
    pub fn views(&self, viewer: Option<Team>) -> Vec<OrderDelayView> {
        self.delay_views(viewer).collect()
    }

    pub fn delay_views(&self, viewer: Option<Team>) -> impl Iterator<Item = OrderDelayView> {
        self.seats
            .iter()
            .filter(move |line| viewer.is_none_or(|team| team == line.team))
            .filter_map(|line| {
                line.measured.map(|ticks| OrderDelayView {
                    slot: line.slot,
                    ticks: dotaoss_proto::Ticks::new(ticks),
                    settled: line.settled,
                })
            })
    }
}

impl SeatLine {
    /// Computes the due tick for an order given while the world stands on
    /// `tick` and the resulting RNG stream without mutating `self`, so a
    /// rejected order never advances the jitter stream or burst state.
    fn peek_due(&self, tick: u32) -> (u32, Stream) {
        if let Some(due) = self.orders.burst_due(tick) {
            return (due, self.stream.clone());
        }
        let mut stream = self.stream.clone();
        let jitter = match self.delay.jitter {
            0 => 0,
            jitter => stream.below(jitter + 1),
        };
        let due = self.orders.due_after(tick, self.delay.base + jitter);
        (due, stream)
    }
}

//! Typed read-only views and bot-safe orders over filtered client sessions.
//!
//! [`SeatView`] and [`TeamView`] are constructed only from a seated [`BotSession`], never from a
//! spectator session or a raw [`WorldView`]:
//!
//! ```compile_fail,E0308
//! use dotaoss_bot_sdk::{SeatView, SpectatorSession};
//!
//! fn leak(spectator: &SpectatorSession) {
//!     let _ = SeatView::from_session(spectator);
//! }
//! ```
//!
//! ```compile_fail,E0277
//! use dotaoss_bot_sdk::{SeatView, SpectatorView};
//!
//! fn leak(spectator: SpectatorView<'_>) -> SeatView<'_> {
//!     SeatView::from(spectator)
//! }
//! ```
//!
//! ```compile_fail,E0277
//! use dotaoss_bot_sdk::SeatView;
//! use dotaoss_proto::WorldView;
//!
//! fn leak(view: &WorldView) -> SeatView<'_> {
//!     SeatView::from(view)
//! }
//! ```
//!
//! [`OmniscientView`] wraps a full-map spectator view without converting into [`WorldView`] or
//! [`SeatView`]:
//!
//! ```compile_fail,E0277
//! use dotaoss_bot_sdk::OmniscientView;
//! use dotaoss_proto::WorldView;
//!
//! fn leak(view: OmniscientView<'_>) -> WorldView {
//!     WorldView::from(view)
//! }
//! ```
//!
//! ```compile_fail,E0308
//! use dotaoss_bot_sdk::OmniscientView;
//! use dotaoss_proto::WorldView;
//!
//! fn leak<'a>(view: &'a OmniscientView<'a>) -> &'a WorldView {
//!     view
//! }
//! ```
//!
//! [`BotOrder`] excludes cheats at the type level:
//!
//! ```compile_fail,E0277
//! use dotaoss_bot_sdk::BotOrder;
//! use dotaoss_proto::Cheat;
//!
//! fn cheat() -> BotOrder {
//!     BotOrder::from(Cheat::StartGame)
//! }
//! ```

use std::borrow::Cow;
use std::sync::Arc;

use dotaoss_client_sdk::{
    Buyer, ClientSession, IngestError, Ingested, IssuedOrder, MatchStatic, Observer, Quote,
    SessionOptions, unit_definition,
};
use dotaoss_core::admission::{
    Facts, Verdict, ability_readiness, item_in_with_neutral, item_readiness, neutral_as_item,
};
use dotaoss_core::{fountain_pos, kind_def, rules};
use dotaoss_proto::{
    AbilityView, ActionPhase, AttackTarget, EffectId, EntityId, EventKind, Fixed, ItemId, ItemSlot,
    LairView, LootView, NavTarget, Order, PauseView, PlantedTreeView, PlayerView, PoolView,
    ProjectileView, QueueMode, RejectReason, RuneView, ScanView, SeatOrder, ServerMsg, SlotId,
    StockView, TalentView, Team, TeleportView, Tick, Ticks, UnitKind, UnitView, Vec2, WorldView,
};

use crate::lasthit::{HitRange, next_hit_raised};
use crate::orders::carried_out;
use crate::session::{BotSession, Refusal};

/// What a bot may order. Cheats are not among its variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BotOrder {
    Unit {
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    },
    Seat(SeatOrder),
}

impl BotOrder {
    /// An unqueued order for the seat's own hero.
    #[must_use]
    pub const fn hero(order: Order) -> Self {
        Self::Unit {
            unit: None,
            order,
            queue: QueueMode::Now,
        }
    }

    /// An unqueued order for an explicit unit selector (`None` for the seat's own hero).
    #[must_use]
    pub const fn unit(unit: Option<EntityId>, order: Order) -> Self {
        Self::Unit {
            unit,
            order,
            queue: QueueMode::Now,
        }
    }

    /// An unqueued order for the seat's courier.
    #[must_use]
    pub const fn courier(id: EntityId, order: Order) -> Self {
        Self::Unit {
            unit: Some(id),
            order,
            queue: QueueMode::Now,
        }
    }

    /// A seat-level order (Glyph, Buyback, Scan, or EjectFromStash).
    #[must_use]
    pub const fn seat(order: SeatOrder) -> Self {
        Self::Seat(order)
    }

    /// Queues this order behind what the unit does and has queued.
    #[must_use]
    pub const fn queued(self) -> Self {
        match self {
            Self::Unit { unit, order, .. } => Self::Unit {
                unit,
                order,
                queue: QueueMode::Append,
            },
            other => other,
        }
    }

    /// Keeps the unit's current action running and replaces its pending queue.
    #[must_use]
    pub const fn replace_queued(self) -> Self {
        match self {
            Self::Unit { unit, order, .. } => Self::Unit {
                unit,
                order,
                queue: QueueMode::ReplaceQueued,
            },
            other => other,
        }
    }

    /// Explicit unit target of a unit order, or `None` for the hero or a seat order.
    #[must_use]
    pub const fn unit_selector(self) -> Option<EntityId> {
        match self {
            Self::Unit { unit, .. } => unit,
            Self::Seat(_) => None,
        }
    }

    /// Decomposes a unit order into its selector, order payload, and queue mode.
    #[must_use]
    pub const fn as_unit(self) -> Option<(Option<EntityId>, Order, QueueMode)> {
        match self {
            Self::Unit { unit, order, queue } => Some((unit, order, queue)),
            Self::Seat(_) => None,
        }
    }
}

/// Shorthand for an unqueued hero attack order.
#[must_use]
pub const fn attack(target: AttackTarget) -> BotOrder {
    BotOrder::hero(Order::Attack { target })
}

/// Shorthand for an unqueued hero move order.
#[must_use]
pub const fn move_to(target: NavTarget) -> BotOrder {
    BotOrder::hero(Order::Move { target })
}

impl From<BotOrder> for IssuedOrder {
    fn from(order: BotOrder) -> Self {
        match order {
            BotOrder::Unit { unit, order, queue } => Self::Unit { unit, order, queue },
            BotOrder::Seat(order) => Self::Seat(order),
        }
    }
}

impl TryFrom<&IssuedOrder> for BotOrder {
    type Error = ();

    fn try_from(order: &IssuedOrder) -> Result<Self, Self::Error> {
        match *order {
            IssuedOrder::Unit { unit, order, queue } => Ok(Self::Unit { unit, order, queue }),
            IssuedOrder::Seat(order) => Ok(Self::Seat(order)),
            IssuedOrder::Cheat { .. } => Err(()),
        }
    }
}

impl TryFrom<IssuedOrder> for BotOrder {
    type Error = IssuedOrder;

    fn try_from(order: IssuedOrder) -> Result<Self, Self::Error> {
        match order {
            IssuedOrder::Unit { unit, order, queue } => Ok(Self::Unit { unit, order, queue }),
            IssuedOrder::Seat(order) => Ok(Self::Seat(order)),
            cheat @ IssuedOrder::Cheat { .. } => Err(cheat),
        }
    }
}

/// An incoming plain attack (in-flight projectile or active swing) headed for a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blow {
    pub from: Option<EntityId>,
    pub damage: HitRange,
    pub lands_in: Ticks,
}

/// Unit-set delta between the previous and current side views.
#[derive(Clone, Copy)]
pub struct Changes<'a> {
    previous: Option<&'a [UnitView]>,
    current: &'a [UnitView],
}

impl<'a> Changes<'a> {
    pub(crate) fn new(previous: Option<&'a WorldView>, current: &'a WorldView) -> Self {
        Self {
            previous: previous.map(|view| view.units.as_slice()),
            current: current.units.as_slice(),
        }
    }

    /// Visible units present in the current view that were absent in the previous view.
    pub fn appeared(self) -> impl Iterator<Item = &'a UnitView> + use<'a> {
        self.current.iter().filter(move |unit| {
            self.previous.is_none_or(|prev| {
                prev.binary_search_by_key(&unit.id, |other| other.id)
                    .is_err()
            })
        })
    }

    /// Visible units present in both views whose observed row changed.
    pub fn changed(self) -> impl Iterator<Item = &'a UnitView> + use<'a> {
        self.current.iter().filter(move |unit| {
            self.previous.is_some_and(|prev| {
                prev.binary_search_by_key(&unit.id, |other| other.id)
                    .ok()
                    .and_then(|idx| prev.get(idx))
                    .is_some_and(|before| *before != **unit)
            })
        })
    }

    /// Handles present in the previous view that are no longer visible in the current view.
    pub fn gone(self) -> impl Iterator<Item = EntityId> + use<'a> {
        self.previous
            .into_iter()
            .flat_map(|prev| prev.iter())
            .filter(move |unit| {
                self.current
                    .binary_search_by_key(&unit.id, |other| other.id)
                    .is_err()
            })
            .map(|unit| unit.id)
    }
}

/// One side's shared view on one tick across the seats controlled by a bot.
#[derive(Clone, Copy)]
pub struct TeamView<'a> {
    tick: Tick,
    team: Team,
    statics: &'a MatchStatic,
    sessions: &'a [&'a BotSession],
    view: &'a WorldView,
    previous: Option<&'a WorldView>,
    events: &'a [EventKind],
}

impl<'a> TeamView<'a> {
    /// Builds a team view over a non-empty slice of seated sessions on the same team and tick.
    ///
    /// Returns `None` if the slice is empty, any session is a spectator or lacks a snapshot on
    /// the shared tick, or the sessions disagree on team or static match terms.
    #[must_use]
    pub fn from_sessions(sessions: &'a [&'a BotSession]) -> Option<Self> {
        let first = *sessions.first()?;
        let team = first.team();
        if !matches!(team, Team::Radiant | Team::Dire) {
            return None;
        }
        let view = first.current()?;
        if view.viewer != Some(team) {
            return None;
        }
        let tick = view.tick;
        for session in sessions {
            let slot = session.slot()?;
            if session.team() != team || session.statics() != first.statics() {
                return None;
            }
            let current = session.current()?;
            if current.tick != tick
                || current.viewer != Some(team)
                || current.player(slot).is_none()
            {
                return None;
            }
        }
        Some(Self {
            tick,
            team,
            statics: first.statics().as_ref(),
            sessions,
            view,
            previous: first.previous(),
            events: first.current_events(),
        })
    }

    #[must_use]
    pub const fn tick(self) -> Tick {
        self.tick
    }

    #[must_use]
    pub const fn team(self) -> Team {
        self.team
    }

    #[must_use]
    pub const fn statics(self) -> &'a MatchStatic {
        self.statics
    }

    #[must_use]
    pub fn map(self) -> &'static dotaoss_core::MapDef {
        dotaoss_core::map_of(self.statics().metadata().map)
    }

    /// Read-only view for each seat controlled by this bot, in roster order.
    pub fn seats(self) -> impl Iterator<Item = SeatView<'a>> + use<'a> {
        self.sessions
            .iter()
            .filter_map(|session| SeatView::from_session(session))
    }

    /// Read-only view for one controlled seat.
    #[must_use]
    pub fn seat(self, slot: SlotId) -> Option<SeatView<'a>> {
        self.seats().find(|seat| seat.slot() == slot)
    }

    /// Events carried by the latest tick record for this side.
    #[must_use]
    pub const fn events(self) -> &'a [EventKind] {
        self.events
    }

    /// Refused orders across all controlled seats.
    pub fn refusals(self) -> impl Iterator<Item = Refusal> + use<'a> {
        self.sessions
            .iter()
            .flat_map(|session| session.order_refusals().iter().copied())
    }

    /// Units that appeared, changed, or left sight since the preceding tick.
    #[must_use]
    pub fn changed(self) -> Changes<'a> {
        Changes::new(self.previous, self.view)
    }
}

/// What one seated player may know and check on the current tick.
#[derive(Clone, Copy)]
pub struct SeatView<'a> {
    session: &'a BotSession,
    slot: SlotId,
    team: Team,
    view: &'a WorldView,
    player: &'a PlayerView,
}

impl<'a> SeatView<'a> {
    /// Constructs a [`SeatView`] from a seated [`BotSession`] with a folded current tick.
    ///
    /// Returns `None` if `session` is a spectator, has no snapshot yet, or its snapshot viewer
    /// does not match the seat's own side.
    #[must_use]
    pub fn from_session(session: &'a BotSession) -> Option<Self> {
        let slot = session.slot()?;
        let team = session.team();
        if !matches!(team, Team::Radiant | Team::Dire) {
            return None;
        }
        let view = session.current()?;
        if view.viewer != Some(team) {
            return None;
        }
        let player = view.player(slot)?;
        Some(Self {
            session,
            slot,
            team,
            view,
            player,
        })
    }

    #[must_use]
    pub const fn slot(self) -> SlotId {
        self.slot
    }

    #[must_use]
    pub const fn team(self) -> Team {
        self.team
    }

    #[must_use]
    pub const fn tick(self) -> Tick {
        self.view.tick
    }

    #[must_use]
    pub fn statics(self) -> &'a MatchStatic {
        self.session.statics()
    }

    #[must_use]
    pub fn map(self) -> &'static dotaoss_core::MapDef {
        self.session.map()
    }

    #[must_use]
    pub const fn player(self) -> &'a PlayerView {
        self.player
    }

    /// This seat's live hero unit, if standing in view.
    #[must_use]
    pub fn hero(self) -> Option<&'a UnitView> {
        let id = self.player.unit?;
        self.view.unit(id)
    }

    /// This seat's own visible courier, if standing in view.
    #[must_use]
    pub fn courier(self) -> Option<&'a UnitView> {
        self.session.own_courier()
    }

    /// Position of the opposing team's fountain on this map.
    #[must_use]
    pub fn enemy_fountain(self) -> Vec2 {
        fountain_pos(self.map(), self.team.enemy())
    }

    /// Position of this team's fountain on this map.
    #[must_use]
    pub fn own_fountain(self) -> Vec2 {
        fountain_pos(self.map(), self.team)
    }

    /// Every living visible body this seat may order according to [`Facts::controls`].
    pub fn bodies(self) -> impl Iterator<Item = &'a UnitView> + use<'a> {
        let facts = self.facts();
        self.view
            .units
            .iter()
            .filter(move |unit| unit.hp > 0 && facts.controls(unit))
    }

    /// Zero-copy query builder over living visible units in this seat's current view.
    #[must_use]
    pub fn units(self) -> Units<'a> {
        Units::new(self.view.units.as_slice(), self.team)
    }

    /// Unseen units still remembered in this side's memory, paired with their age in ticks.
    pub fn remembered(self) -> impl Iterator<Item = (&'a UnitView, Ticks)> + use<'a> {
        let now = self.view.tick.index();
        self.session
            .entities()
            .iter()
            .filter(|track| !track.visible)
            .map(move |track| {
                (
                    &track.unit,
                    Ticks::new(now.saturating_sub(track.last_seen_tick)),
                )
            })
    }

    /// Core order-admission facts over this seat's validated view and pending orders.
    #[must_use]
    pub fn facts(self) -> Facts<'a> {
        let meta = self.session.statics().metadata();
        Facts::new(
            self.view,
            self.player,
            self.map(),
            meta.rules,
            self.session.statics().catalogue(),
            meta.cheats,
        )
        .with_pending(self.session.pending_orders())
        .with_neutral_items(meta.neutral_items)
    }

    /// Evaluates core admission legality for `order` against this seat's current view and
    /// in-flight pending orders.
    pub fn admit(self, order: BotOrder) -> Verdict {
        let facts = self.facts();
        match order {
            BotOrder::Unit { unit, order, queue } => facts.admit(unit, order, queue),
            BotOrder::Seat(order) => facts.admit_seat(order),
        }
    }

    /// Whether `ability` on this seat's hero is ready to cast before choosing a target.
    pub fn can_cast(self, ability: &AbilityView) -> Verdict {
        let Some(hero) = self.hero() else {
            return Verdict::Illegal(RejectReason::HeroDead);
        };
        ability_readiness(hero, ability)
    }

    /// Whether the item in `slot` of this seat's hero is ready to use before choosing a target.
    pub fn can_use(self, slot: ItemSlot) -> Verdict {
        let Some(hero) = self.hero() else {
            return Verdict::Illegal(RejectReason::HeroDead);
        };
        let neutral = hero.neutral.and_then(|eq| neutral_as_item(eq, self.slot));
        let Some(item) = item_in_with_neutral(hero, slot, neutral.as_ref()) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        item_readiness(hero, slot, item)
    }

    /// Remaining price, missing components, shop access, and purchase availability for `item`.
    #[must_use]
    pub fn quote(self, item: ItemId) -> Option<Quote> {
        Buyer::of(self.session.session())?.quote(item)
    }

    /// Incoming plain-attack blows headed for `target`: homing attack projectiles in flight and
    /// visible active attack swings aimed at `target`, each with damage range and ticks to land.
    pub fn blows(self, target: EntityId) -> impl Iterator<Item = Blow> + use<'a> {
        let victim = self.view.unit(target).filter(|unit| unit.hp > 0);
        let rate = u32::from(self.statics().metadata().tick_rate).max(1);
        let map = self.map();
        let view = self.view;
        let session = self.session;

        let projectiles = victim.into_iter().flat_map(move |victim| {
            view.projectiles
                .iter()
                .filter(move |proj| {
                    proj.homing && proj.target == Some(target) && proj.inflictor.is_none()
                })
                .map(move |proj| {
                    let attacker = proj
                        .source
                        .and_then(|id| session.known(id).map(|(unit, _)| unit));
                    let damage = attacker.map_or(
                        HitRange {
                            least: 0,
                            mid: 0,
                            most: 0,
                        },
                        |src| next_hit_raised(src, victim, victim.armor, 0),
                    );
                    let speed = projectile_speed_ups(map, attacker);
                    let lands_in = flight_ticks(proj.pos, victim.pos, speed, rate);
                    Blow {
                        from: proj.source,
                        damage,
                        lands_in,
                    }
                })
        });

        let swings = victim.into_iter().flat_map(move |victim| {
            view.aggro
                .iter()
                .filter(move |row| {
                    row.swing
                        .map_or(row.target == Some(target), |swing| swing.target == target)
                })
                .filter_map(move |row| {
                    let attacker = view.unit(row.unit).filter(|unit| unit.hp > 0)?;
                    let windup_ticks =
                        swing_windup_left_ticks(attacker, row.swing, view.tick, rate)?;
                    let speed = attacker_projectile_speed_ups(map, attacker);
                    let flight = if speed > 0 {
                        flight_ticks(attacker.pos, victim.pos, speed, rate).count()
                    } else {
                        0
                    };
                    Some(Blow {
                        from: Some(attacker.id),
                        damage: next_hit_raised(attacker, victim, victim.armor, 0),
                        lands_in: Ticks::new(windup_ticks.saturating_add(flight)),
                    })
                })
        });

        projectiles.chain(swings)
    }

    /// Standing order that `body` is still visibly carrying out, if any.
    #[must_use]
    pub fn doing(self, body: EntityId) -> Option<Order> {
        let (_, issued) = self.session.ledger().standing(Some(body))?;
        if !carried_out(self.session, &issued) {
            return None;
        }
        match issued {
            IssuedOrder::Unit { order, .. } => Some(order),
            IssuedOrder::Seat(_) | IssuedOrder::Cheat { .. } => None,
        }
    }

    /// Recent refused orders recorded for this seat.
    #[must_use]
    pub fn refusals(self) -> &'a [Refusal] {
        self.session.order_refusals()
    }

    /// Underlying [`BotSession`] for callers still migrating from legacy reads.
    #[must_use]
    pub const fn session(self) -> &'a BotSession {
        self.session
    }
}

fn attacker_projectile_speed_ups(map: &dotaoss_core::MapDef, unit: &UnitView) -> u32 {
    unit_definition(map, unit)
        .and_then(|def| def.projectile_speed)
        .map_or(0, |speed| speed.max(0) as u32)
}

fn projectile_speed_ups(map: &dotaoss_core::MapDef, attacker: Option<&UnitView>) -> u32 {
    attacker
        .map(|unit| attacker_projectile_speed_ups(map, unit))
        .filter(|&speed| speed > 0)
        .unwrap_or(900)
}

fn flight_ticks(from: Vec2, to: Vec2, speed_ups: u32, tick_rate: u32) -> Ticks {
    let dist_raw = from.distance_squared(to).isqrt();
    let dist_units = u128::from((dist_raw >> 16).unsigned_abs());
    let speed = u128::from(speed_ups.max(1));
    let ticks = dist_units
        .saturating_mul(u128::from(tick_rate))
        .saturating_add(speed.saturating_sub(1))
        / speed;
    Ticks::new(u32::try_from(ticks).unwrap_or(u32::MAX))
}

fn swing_windup_left_ticks(
    attacker: &UnitView,
    swing: Option<dotaoss_proto::SwingView>,
    now: Tick,
    tick_rate: u32,
) -> Option<u32> {
    if let Some(swing) = swing {
        return Some(swing.strike_in.count());
    }
    let action = attacker
        .action
        .filter(|action| action.phase == ActionPhase::AttackWindup)?;
    let elapsed = now.index().saturating_sub(action.began.index());
    let point_ms = u64::from(attacker.attack_point.millis());
    let rate_bp = u64::from(attacker.activity.rate_bp.max(1));
    let effective_ms =
        point_ms.saturating_mul(u64::from(dotaoss_proto::ActivityView::NOMINAL_RATE_BP)) / rate_bp;
    let total_ticks = effective_ms
        .saturating_mul(u64::from(tick_rate))
        .saturating_add(999)
        / 1_000;
    let total = u32::try_from(total_ticks).unwrap_or(u32::MAX);
    Some(total.saturating_sub(elapsed).max(1))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SideFilter {
    Any,
    Enemies,
    Opposing,
    Allies,
    Neutrals,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KindFilter {
    Any,
    Heroes,
    Creeps,
    LaneCreeps,
    Buildings,
    Towers,
}

/// Zero-copy filterable view over living visible units in a seat's current snapshot.
#[derive(Clone, Copy)]
pub struct Units<'a> {
    units: &'a [UnitView],
    team: Team,
    side: SideFilter,
    kind: KindFilter,
    non_illusions: bool,
    origin: Option<(Vec2, Fixed)>,
}

impl<'a> Units<'a> {
    fn new(units: &'a [UnitView], team: Team) -> Self {
        Self {
            units,
            team,
            side: SideFilter::Any,
            kind: KindFilter::Any,
            non_illusions: false,
            origin: None,
        }
    }

    /// Units not on the viewer's own team (opposing side and neutrals).
    #[must_use]
    pub const fn enemies(mut self) -> Self {
        self.side = SideFilter::Enemies;
        self
    }

    /// Units strictly on the opposing playable team (excluding neutrals).
    #[must_use]
    pub const fn opposing(mut self) -> Self {
        self.side = SideFilter::Opposing;
        self
    }

    /// Units on the viewer's own team.
    #[must_use]
    pub const fn allies(mut self) -> Self {
        self.side = SideFilter::Allies;
        self
    }

    /// Neutral units only.
    #[must_use]
    pub const fn neutrals(mut self) -> Self {
        self.side = SideFilter::Neutrals;
        self
    }

    /// Heroes only (including visible illusions unless [`Self::non_illusions`] is also set).
    #[must_use]
    pub const fn heroes(mut self) -> Self {
        self.kind = KindFilter::Heroes;
        self
    }

    /// Excludes units marked as illusions.
    #[must_use]
    pub const fn non_illusions(mut self) -> Self {
        self.non_illusions = true;
        self
    }

    /// Lane and neutral creeps.
    #[must_use]
    pub const fn creeps(mut self) -> Self {
        self.kind = KindFilter::Creeps;
        self
    }

    /// Lane creeps only.
    #[must_use]
    pub const fn lane_creeps(mut self) -> Self {
        self.kind = KindFilter::LaneCreeps;
        self
    }

    /// Structures (towers, barracks, ancient, fillers).
    #[must_use]
    pub const fn buildings(mut self) -> Self {
        self.kind = KindFilter::Buildings;
        self
    }

    /// Towers only.
    #[must_use]
    pub const fn towers(mut self) -> Self {
        self.kind = KindFilter::Towers;
        self
    }

    /// Units within `radius` whole world units of `at`.
    #[must_use]
    pub fn within(self, at: Vec2, radius: i32) -> Self {
        self.within_fixed(at, Fixed::from_int(radius.max(0)))
    }

    /// Units within fixed-point `radius` world units of `at`.
    #[must_use]
    pub const fn within_fixed(mut self, at: Vec2, radius: Fixed) -> Self {
        self.origin = Some((at, radius));
        self
    }

    /// Nearest matching unit to `at`, breaking ties deterministically by entity handle.
    #[must_use]
    pub fn nearest(self, at: Vec2) -> Option<&'a UnitView> {
        self.into_iter()
            .min_by_key(|unit| (unit.pos.distance_squared(at), unit.id))
    }

    /// Number of matching units.
    #[must_use]
    pub fn count(self) -> usize {
        self.into_iter().count()
    }

    fn matches(&self, unit: &UnitView) -> bool {
        if unit.hp <= 0 {
            return false;
        }
        let side_ok = match self.side {
            SideFilter::Any => true,
            SideFilter::Enemies => unit.team != self.team,
            SideFilter::Opposing => unit.team == self.team.enemy(),
            SideFilter::Allies => unit.team == self.team,
            SideFilter::Neutrals => unit.team == Team::Neutral,
        };
        if !side_ok {
            return false;
        }
        let kind_ok = match self.kind {
            KindFilter::Any => true,
            KindFilter::Heroes => unit.kind == UnitKind::Hero,
            KindFilter::Creeps => kind_def(unit.kind).creep,
            KindFilter::LaneCreeps => kind_def(unit.kind).lane_creep,
            KindFilter::Buildings => kind_def(unit.kind).structure,
            KindFilter::Towers => unit.kind == UnitKind::Tower,
        };
        if !kind_ok {
            return false;
        }
        if self.non_illusions
            && (unit.is_illusion
                || unit
                    .effects
                    .iter()
                    .take(rules::MAX_MODIFIERS_PER_UNIT)
                    .any(|effect| effect.id == EffectId::ILLUSION))
        {
            return false;
        }
        if let Some((at, radius)) = self.origin
            && !at.within(unit.pos, radius)
        {
            return false;
        }
        true
    }
}

/// Iterator produced by [`Units`].
pub struct UnitsIter<'a> {
    query: Units<'a>,
    index: usize,
}

impl<'a> Iterator for UnitsIter<'a> {
    type Item = &'a UnitView;

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(unit) = self.query.units.get(self.index) {
            self.index += 1;
            if self.query.matches(unit) {
                return Some(unit);
            }
        }
        None
    }
}

impl<'a> IntoIterator for Units<'a> {
    type Item = &'a UnitView;
    type IntoIter = UnitsIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        UnitsIter {
            query: self,
            index: 0,
        }
    }
}

/// A typed spectator session that can never produce a [`SeatView`].
#[derive(Clone, Debug, PartialEq)]
pub struct SpectatorSession {
    session: BotSession,
}

impl SpectatorSession {
    /// Creates a new spectator session over `statics`.
    #[must_use]
    pub fn new(statics: Arc<MatchStatic>, options: SessionOptions) -> Self {
        Self {
            session: BotSession::spectator(statics, options),
        }
    }

    /// Folds one server message into this spectator session.
    pub fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.session.ingest(msg, obs)
    }

    /// Latest read-only spectator view, if a snapshot has been folded.
    #[must_use]
    pub fn view(&self) -> Option<SpectatorView<'_>> {
        Some(SpectatorView {
            session: self.session.session(),
            view: self.session.current()?,
        })
    }

    /// Full-map omniscient view when the spectator sees both sides (`viewer == None`).
    #[must_use]
    pub fn omniscient(&self) -> Option<OmniscientView<'_>> {
        let view = self.session.current()?;
        OmniscientView::from_borrowed(view)
    }
}

/// Read-only view of a spectator stream. Never converts into a [`SeatView`].
#[derive(Clone, Copy)]
pub struct SpectatorView<'a> {
    session: &'a ClientSession,
    view: &'a WorldView,
}

impl<'a> SpectatorView<'a> {
    #[must_use]
    pub const fn tick(self) -> Tick {
        self.view.tick
    }

    #[must_use]
    pub const fn viewer(self) -> Option<Team> {
        self.view.viewer
    }

    #[must_use]
    pub fn statics(self) -> &'a MatchStatic {
        self.session.statics()
    }

    #[must_use]
    pub fn units(self) -> &'a [UnitView] {
        &self.view.units
    }

    #[must_use]
    pub fn players(self) -> &'a [PlayerView] {
        &self.view.players
    }

    #[must_use]
    pub fn unit(self, id: EntityId) -> Option<&'a UnitView> {
        self.view.unit(id)
    }

    #[must_use]
    pub fn player(self, slot: SlotId) -> Option<&'a PlayerView> {
        self.view.player(slot)
    }
}

/// Full-map omniscient view for critics and observers.
///
/// Intentionally does not implement `Deref<Target = WorldView>`, `AsRef<WorldView>`,
/// `Into<WorldView>`, or any conversion to [`SeatView`], preventing omniscient state from being
/// passed into an actor encoder that accepts [`WorldView`] or [`SeatView`].
#[derive(Clone, Debug)]
pub struct OmniscientView<'a> {
    view: Cow<'a, WorldView>,
}

impl<'a> OmniscientView<'a> {
    /// Wraps a borrowed full-map (`viewer == None`) view.
    #[must_use]
    pub fn from_borrowed(view: &'a WorldView) -> Option<Self> {
        view.viewer.is_none().then_some(Self {
            view: Cow::Borrowed(view),
        })
    }

    /// Wraps an owned full-map (`viewer == None`) view.
    #[must_use]
    pub fn from_owned(view: WorldView) -> Option<Self> {
        view.viewer.is_none().then_some(Self {
            view: Cow::Owned(view),
        })
    }

    #[must_use]
    pub fn tick(&self) -> Tick {
        self.view.tick
    }

    #[must_use]
    pub fn units(&self) -> &[UnitView] {
        &self.view.units
    }

    #[must_use]
    pub fn unit(&self, id: EntityId) -> Option<&UnitView> {
        self.view.unit(id)
    }

    #[must_use]
    pub fn players(&self) -> &[PlayerView] {
        &self.view.players
    }

    #[must_use]
    pub fn player(&self, slot: SlotId) -> Option<&PlayerView> {
        self.view.player(slot)
    }

    #[must_use]
    pub fn projectiles(&self) -> &[ProjectileView] {
        &self.view.projectiles
    }

    #[must_use]
    pub fn loot(&self) -> &[LootView] {
        &self.view.loot
    }

    #[must_use]
    pub fn runes(&self) -> &[RuneView] {
        &self.view.runes
    }

    #[must_use]
    pub fn pools(&self) -> &[PoolView] {
        &self.view.pools
    }

    #[must_use]
    pub fn lairs(&self) -> &[LairView] {
        &self.view.lairs
    }

    #[must_use]
    pub fn stock(&self) -> &[StockView] {
        &self.view.stock
    }

    #[must_use]
    pub fn scans(&self) -> &[ScanView] {
        &self.view.scans
    }

    #[must_use]
    pub fn felled_trees(&self) -> &[u32] {
        &self.view.felled_trees
    }

    #[must_use]
    pub fn planted_trees(&self) -> &[PlantedTreeView] {
        &self.view.planted_trees
    }

    #[must_use]
    pub fn talents(&self) -> &[TalentView] {
        &self.view.talents
    }

    #[must_use]
    pub fn teleports(&self) -> &[TeleportView] {
        &self.view.teleports
    }

    #[must_use]
    pub fn pause(&self) -> Option<PauseView> {
        self.view.pause
    }

    /// Evaluates core admission facts for `slot` from this omniscient view.
    #[must_use]
    pub fn facts_for<'s>(&'s self, slot: SlotId, statics: &'s MatchStatic) -> Option<Facts<'s>> {
        let player = self.view.player(slot)?;
        let meta = statics.metadata();
        Some(
            Facts::new(
                self.view.as_ref(),
                player,
                dotaoss_core::map_of(meta.map),
                meta.rules,
                statics.catalogue(),
                meta.cheats,
            )
            .with_neutral_items(meta.neutral_items),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
    use dotaoss_proto::{
        AbilityId, AbilitySlot, AbilityView, AggroView, Aim, Angle, HeroId, OwnAbilityView, Pick,
        SwingView, Target,
    };

    fn seeded_session() -> (Arc<MatchStatic>, BotSession, EntityId, EntityId) {
        let mut info = test_match_info();
        info.picks.push(Pick {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::LINA,
        });
        let statics = MatchStatic::new(&info).unwrap();
        let mut session = BotSession::seat(
            Arc::clone(&statics),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .unwrap();

        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.pos = Vec2::from_ints(5_000, 5_000);
        hero.mana = 300;
        hero.max_mana = 400;
        hero.abilities.push(AbilityView {
            id: AbilityId::RAZE_NEAR,
            level: Some(1),
            max_level: 4,
            aim: Aim::Own,
            passive: false,
            on: false,
            own: Some(OwnAbilityView {
                mana_cost: 75,
                range: Some(200),
                enabled: true,
                ..Default::default()
            }),
        });
        let hero_id = hero.id;

        let mut enemy = unit_row(2, UnitKind::Hero, 500);
        enemy.team = Team::Dire;
        enemy.owner = Some(SlotId::of::<1>());
        enemy.hero = Some(HeroId::LINA);
        enemy.pos = Vec2::from_ints(5_600, 5_000);
        enemy.attack_damage = 60;
        enemy.attack_damage_min = 55;
        enemy.attack_damage_max = 65;
        enemy.own = None;
        let enemy_id = enemy.id;

        let mut uncontrollable = unit_row(3, UnitKind::Summon, 200);
        uncontrollable.owner = Some(SlotId::of::<0>());
        uncontrollable.pos = Vec2::from_ints(5_100, 5_000);
        uncontrollable.set_controllable_by(Some(0));

        let mut view = view_at(10, vec![hero, enemy, uncontrollable]);
        view.players.push(PlayerView {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::LINA,
            unit: Some(enemy_id),
            level: 1,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            seen_at: Some(Tick::new(10)),
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: None,
        });
        view.projectiles.push(ProjectileView {
            id: EntityId::new(90, 1),
            pos: Vec2::from_ints(5_300, 5_000),
            facing: Angle { brads: 0 },
            team: Team::Dire,
            source: Some(enemy_id),
            target: Some(hero_id),
            inflictor: None,
            seen_by: None,
            model: None,
            disjointable: true,
            homing: true,
        });
        view.aggro.push(AggroView {
            unit: enemy_id,
            target: Some(hero_id),
            swing: Some(SwingView {
                target: hero_id,
                strike_in: Ticks::new(4),
            }),
            returning: false,
            held_for: None,
            draw_wait: None,
            engaged: true,
            aggressive: true,
            chasing: false,
        });

        session.ingest_tick(side_record(view), &mut ()).unwrap();
        (statics, session, hero_id, enemy_id)
    }

    #[test]
    fn seat_view_queries_units_bodies_legality_blows_and_remembered() {
        let (_statics, mut session, hero_id, enemy_id) = seeded_session();
        let seat = SeatView::from_session(&session).expect("seated view");

        assert_eq!(seat.slot(), SlotId::of::<0>());
        assert_eq!(seat.hero().map(|u| u.id), Some(hero_id));
        // Uncontrollable summon must not appear in bodies().
        let body_ids: Vec<_> = seat.bodies().map(|u| u.id).collect();
        assert_eq!(body_ids, vec![hero_id]);

        let nearest = seat
            .units()
            .enemies()
            .heroes()
            .within(Vec2::from_ints(5_000, 5_000), 1_000)
            .nearest(Vec2::from_ints(5_000, 5_000));
        assert_eq!(nearest.map(|u| u.id), Some(enemy_id));
        assert_eq!(seat.units().allies().heroes().count(), 1);

        let raze = &seat.hero().unwrap().abilities[0];
        assert!(seat.can_cast(raze).is_legal());
        assert_eq!(
            seat.can_use(ItemSlot::of::<0>()),
            Verdict::Illegal(RejectReason::EmptySlot)
        );
        assert!(
            seat.admit(BotOrder::hero(Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::None,
            }))
            .is_legal()
        );
        assert!(seat.quote(ItemId::IRON_BRANCH).is_some());

        let blows: Vec<_> = seat.blows(hero_id).collect();
        assert_eq!(blows.len(), 2, "one projectile and one active swing");
        assert!(
            blows
                .iter()
                .all(|b| b.from == Some(enemy_id) && b.damage.mid > 0)
        );
        assert!(blows[0].lands_in.count() > 0);
        assert!(blows[1].lands_in.count() >= 4);

        // Next tick: enemy steps into fog -> appears in remembered() with age 1 and in changed().gone().
        let hero = seat.hero().unwrap().clone();
        let mut next = view_at(11, vec![hero]);
        next.players.push(PlayerView {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::LINA,
            unit: None,
            level: 1,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            seen_at: Some(Tick::new(10)),
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: None,
        });
        session.ingest_tick(side_record(next), &mut ()).unwrap();

        let seat2 = SeatView::from_session(&session).expect("seated view");
        assert!(
            seat2
                .units()
                .enemies()
                .nearest(Vec2::from_ints(5_000, 5_000))
                .is_none()
        );
        let remembered: Vec<_> = seat2.remembered().map(|(u, age)| (u.id, age)).collect();
        assert!(remembered.contains(&(enemy_id, Ticks::new(1))));

        let sessions = [&session];
        let team = TeamView::from_sessions(&sessions).expect("team view");
        let gone: Vec<_> = team.changed().gone().collect();
        assert!(gone.contains(&enemy_id));
    }

    #[test]
    fn spectator_bot_session_never_yields_a_seat_view() {
        let info = test_match_info();
        let statics = MatchStatic::new(&info).unwrap();
        let mut spec = BotSession::spectator(statics.clone(), SessionOptions::default());
        let mut view = view_at(1, vec![unit_row(1, UnitKind::Hero, 600)]);
        view.viewer = None;
        let tick = view.tick;
        spec.ingest(
            ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord {
                tick,
                view: view.clone(),
                events: Vec::new(),
            })),
            &mut (),
        )
        .unwrap();
        assert!(SeatView::from_session(&spec).is_none());
        assert!(TeamView::from_sessions(&[&spec]).is_none());

        let mut typed_spec = SpectatorSession::new(statics, SessionOptions::default());
        typed_spec
            .ingest(
                ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord {
                    tick,
                    view,
                    events: Vec::new(),
                })),
                &mut (),
            )
            .unwrap();
        assert!(typed_spec.view().is_some());
        assert!(typed_spec.omniscient().is_some());
    }

    #[test]
    fn bot_trait_composes_through_box_and_mutable_reference() {
        use crate::{Bot, BotError, BotRng, Commands, LobbyView, Picks, Turn};
        use std::num::NonZeroUsize;

        struct Probe {
            seats: [SlotId; 1],
            unsent_calls: u32,
            stack_set: usize,
            thought: u32,
        }

        impl Bot for Probe {
            fn seats(&self) -> &[SlotId] {
                &self.seats
            }

            fn draft(&mut self, _lobby: LobbyView<'_>, out: &mut Picks) -> Result<(), BotError> {
                out.pick(self.seats[0], HeroId::SHADOW_FIEND);
                Ok(())
            }

            fn unsent(&mut self) {
                self.unsent_calls += 1;
            }

            fn stack_size(&self) -> Option<NonZeroUsize> {
                NonZeroUsize::new(8 << 20)
            }

            fn set_stack_bytes(&mut self, bytes: usize) {
                self.stack_set = bytes;
            }

            fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
                self.thought += 1;
                for seat in turn.seats() {
                    if let Some(hero) = seat.hero() {
                        let order = attack(AttackTarget::Pos(hero.pos));
                        out.push(seat.slot(), order).map_err(BotError::new)?;
                    }
                }
                Ok(())
            }
        }

        fn drive_generic<B: Bot>(bot: &mut B, session: &BotSession) {
            let mut rng = BotRng::new(1);
            let mut out = Commands::for_seats(bot.seats()).unwrap();
            bot.set_stack_bytes(16 << 20);
            assert_eq!(bot.stack_size(), NonZeroUsize::new(8 << 20));
            let mut picks = Picks::new();
            let lobby = dotaoss_client_sdk::Lobby::default();
            bot.draft(
                LobbyView {
                    tick: Tick::ZERO,
                    lobby: &lobby,
                },
                &mut picks,
            )
            .unwrap();
            assert_eq!(picks.heroes(), &[(SlotId::of::<0>(), HeroId::SHADOW_FIEND)]);
            bot.think(
                Turn {
                    tick: session.tick().unwrap(),
                    sessions: &[session],
                    rng: &mut rng,
                },
                &mut out,
            )
            .unwrap();
            assert_eq!(out.iter().count(), 1);
            bot.unsent();
        }

        let (_statics, session, _, _) = seeded_session();
        let mut raw = Probe {
            seats: [SlotId::of::<0>()],
            unsent_calls: 0,
            stack_set: 0,
            thought: 0,
        };
        let mut borrowed: &mut Probe = &mut raw;
        drive_generic(&mut borrowed, &session);
        assert_eq!(
            (raw.thought, raw.unsent_calls, raw.stack_set),
            (1, 1, 16 << 20)
        );

        let mut boxed: Box<dyn Bot> = Box::new(raw);
        drive_generic(&mut boxed, &session);
        let mut dyn_ref: &mut dyn Bot = boxed.as_mut();
        drive_generic(&mut dyn_ref, &session);
    }

    #[test]
    fn seat_view_doing_tracks_active_standing_order() {
        let (_statics, mut session, hero_id, _) = seeded_session();
        let target = Vec2::from_ints(6_000, 5_000);
        let move_order = Order::Move {
            target: NavTarget::Pos(target),
        };
        {
            let mut ready = session.seated().unwrap();
            let seen = ready.latest();
            ready
                .issue_unchecked(IssuedOrder::hero(move_order), seen, |_| Ok::<(), ()>(()))
                .unwrap();
        }
        // Tick 11: hero moves closer to target -> doing() reports the active move order.
        let mut hero_next = session.own_hero().unwrap().clone();
        hero_next.pos = Vec2::from_ints(5_100, 5_000);
        let mut next = view_at(11, vec![hero_next.clone()]);
        next.players
            .push(session.current().unwrap().players[1].clone());
        session.ingest_tick(side_record(next), &mut ()).unwrap();
        let seat = SeatView::from_session(&session).unwrap();
        assert_eq!(seat.doing(hero_id), Some(move_order));

        // Tick 12: hero stands still away from target -> doing() reports None.
        let mut stalled = view_at(12, vec![hero_next]);
        stalled
            .players
            .push(session.current().unwrap().players[1].clone());
        session.ingest_tick(side_record(stalled), &mut ()).unwrap();
        let seat2 = SeatView::from_session(&session).unwrap();
        assert_eq!(seat2.doing(hero_id), None);
    }
}

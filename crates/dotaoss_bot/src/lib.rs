//! Built-in deterministic default bot (`StockBot`) and mode/auxiliary fallback policies.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

mod auxiliary;
pub mod courier;
pub mod economy;
mod items;
pub mod laning;
mod workshop;
const COMMAND_RETRY_TICKS: u32 = dotaoss_core::rules::TICKS_PER_SECOND;
pub(crate) const BLOCKED_STATUS: u32 =
    StatusFlags::STUNNED | StatusFlags::FEARED | StatusFlags::CHANNELLING;

pub use auxiliary::{AuxiliaryHook, auxiliary};
use dotaoss_bot_sdk::{
    Bot, BotError, Commands, Turn,
    geometry::distance_squared as distance,
    memory::{KnownUnit, Memory, MemoryError, PendingOnce, Player, Snapshot},
    orders::Controllers,
    shop::{Buyer, Plan, Purchase},
};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{
    AbilityView, EntityId, Fixed, ItemId, ItemSlot, ItemView, Order, SlotId, StatusFlags, Team,
    UnitKind, UnitView, Vec2,
};
pub use workshop::baseline_lane_desires;

const MAX_ORDERS: usize = dotaoss_proto::limits::MAX_ORDERS_PER_TICK;
pub const MODE_INTERVAL: u32 = 9;

pub const BOT_MODES: &[&str] = &[
    "laning",
    "attack",
    "roam",
    "retreat",
    "secret_shop",
    "side_shop",
    "push_tower_top",
    "push_tower_mid",
    "push_tower_bot",
    "defend_tower_top",
    "defend_tower_mid",
    "defend_tower_bot",
    "assemble",
    "team_roam",
    "farm",
    "defend_ally",
    "evasive_maneuvers",
    "roshan",
    "item",
    "ward",
    "rune",
    "outpost",
    "assemble_with_humans",
    "watcher",
    "wisdom_shrine",
    "lotus_pool",
];

/// Whether a pack without a file for `mode` of [`BOT_MODES`], counted from one, leaves it to the
/// built-in bot. The map objectives from `watcher` on run from a pack's own file alone.
pub const fn falls_back_to_stock(mode: u8) -> bool {
    mode < 24
}

/// Ticks until a seat weighs its modes again: every [`MODE_INTERVAL`] ticks, but after its first
/// arbitration each seat but the first waits less, so that the team's seats weigh their modes on
/// ticks spread over the interval instead of all on one tick, which would spend the tick's fuel.
pub fn arbitration_wait(seat: usize, seats: usize, next: Option<u32>) -> u32 {
    if next.is_some() || seats <= 1 {
        return MODE_INTERVAL;
    }
    let offset = (seat * MODE_INTERVAL as usize / seats) as u32;
    assert!(offset < MODE_INTERVAL);
    MODE_INTERVAL - offset
}

#[derive(Default)]
pub struct BotState {
    pub target: Option<EntityId>,
    /// Whether `target` was populated by delegated default `BOT_MODE_ATTACK` (cleared on mode exit).
    pub default_target: bool,
    pub next_purchase: i32,
    pub mode: u8,
    pub desire: f64,
    pub continuations: HostCheckpoint,
}

impl std::ops::Deref for BotState {
    type Target = HostCheckpoint;
    fn deref(&self) -> &Self::Target {
        &self.continuations
    }
}

impl std::ops::DerefMut for BotState {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.continuations
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NativeCourierCommand {
    pub unit: EntityId,
    pub ability: dotaoss_proto::AbilityId,
    pub issued_at: u32,
}

/// Only a discarded native reply rewinds host continuations; Lua-visible state does not.
#[derive(Clone, Default)]
pub struct HostCheckpoint {
    pub last_chat: Option<u32>,
    pub pending_once: Option<PendingOnce>,
    pub native_courier: Option<NativeCourierCommand>,
    pub courier_command: Option<(u8, u32)>,
    pub native_laning: Option<laning::Movement>,
    pub actions: Controllers,
}

impl BotState {
    pub fn checkpoint(&self) -> HostCheckpoint {
        self.continuations.clone()
    }
    pub fn restore(&mut self, checkpoint: HostCheckpoint) {
        self.continuations = checkpoint;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Top,
    Mid,
    Bot,
}
impl Lane {
    pub fn from_core(lane: u8) -> Option<Self> {
        match lane {
            dotaoss_core::rules::LANE_MID => Some(Self::Mid),
            dotaoss_core::rules::LANE_TOP => Some(Self::Top),
            dotaoss_core::rules::LANE_BOT => Some(Self::Bot),
            _ => None,
        }
    }
    pub fn from_engine(lane: i32) -> Option<Self> {
        Self::from_core(match lane {
            1 => dotaoss_core::rules::LANE_TOP,
            2 => dotaoss_core::rules::LANE_MID,
            3 => dotaoss_core::rules::LANE_BOT,
            _ => return None,
        })
    }
}

/// The decoder supplies engine TOP, MID, BOT order; consumers use a physical lane, never an index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneDesires([f64; 3]);
impl LaneDesires {
    pub fn from_engine_order(values: [f64; 3]) -> Self {
        Self(values)
    }
    pub fn get(self, lane: Lane) -> f64 {
        match lane {
            Lane::Top => self.0[0],
            Lane::Mid => self.0[1],
            Lane::Bot => self.0[2],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeamDesires {
    pub push: Option<LaneDesires>,
    pub defend: Option<LaneDesires>,
    pub baseline_push: Option<LaneDesires>,
    pub baseline_defend: Option<LaneDesires>,
    pub farm: Option<LaneDesires>,
    pub baseline_farm: Option<LaneDesires>,
    pub roam: f64,
    pub roam_target: Option<EntityId>,
    pub roshan: f64,
}

/// Work is charged before a policy scans or expands a collection. Lua supplies its VM counter.
pub trait Budget {
    type Error;
    fn charge(&mut self, work: u64) -> Result<(), Self::Error>;
    fn error(&mut self, message: &'static str) -> Self::Error;
}

/// All inputs to one seat's stock policy, including commands already staged this turn.
pub struct Seat<'a> {
    pub snapshot: Option<&'a Snapshot>,
    pub bot: &'a mut BotState,
    pub current_slot: Option<SlotId>,
    pub team: Team,
    pub workshop_layout: bool,
    pub orders: &'a mut Vec<IssuedOrder>,
    pub team_desires: TeamDesires,
    pub assigned_lanes: [u8; 5],
}

impl BotState {
    pub fn reset_body_continuations(&mut self, body: usize, clear_hero: bool) {
        match body {
            0 if clear_hero => {
                self.pending_once = None;
                self.native_laning = None;
            }
            1 => self.native_courier = None,
            _ => {}
        }
    }
}

impl Seat<'_> {
    fn own_id(&self) -> Option<EntityId> {
        let slot = self.current_slot?;
        self.snapshot?
            .players
            .iter()
            .find(|player| player.slot == slot)?
            .unit
    }
    fn unit(&self, id: EntityId) -> Option<&UnitView> {
        self.snapshot?.unit(id)
    }
    fn player(&self, id: EntityId) -> Option<&Player> {
        self.snapshot?.player(id)
    }
    fn ability_book(&self, id: EntityId) -> Option<&[AbilityView]> {
        self.snapshot?.ability_book(id)
    }
    fn item(&self, id: EntityId, slot: ItemSlot) -> Option<ItemView> {
        self.snapshot?.item(id, slot.index(), self.workshop_layout)
    }
    fn controller_body(&self, id: EntityId) -> Option<usize> {
        self.bot
            .actions
            .body(self.snapshot?, self.current_slot?, id)
    }
    pub fn complete_once(&mut self) -> Option<PendingOnce> {
        let mut pending = self.bot.pending_once?;
        if self
            .player(pending.source)
            .is_none_or(|player| player.respawn_left > 0)
        {
            self.bot.pending_once = None;
            return None;
        }
        let snapshot = self.snapshot?;
        pending.launched |= snapshot.attacks.iter().any(|fact| {
            fact.tick > pending.tick
                && fact.source == pending.source
                && fact.target.is_none_or(|target| target == pending.target)
        });
        if !pending.launched
            && pending
                .expires_at
                .is_some_and(|deadline| snapshot.tick >= deadline)
        {
            self.bot.pending_once = None;
            return None;
        }
        self.bot.pending_once = Some(pending);
        if pending.launched {
            assert!(
                self.orders.is_empty(),
                "the completion pass precedes this bot's hooks"
            );
            self.bot.actions[0].clear(false);
            self.orders
                .push(IssuedOrder::hero(dotaoss_proto::Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                }));
        }
        Some(pending)
    }

    fn order<B: Budget>(&mut self, meter: &mut B, order: IssuedOrder) -> Result<(), B::Error> {
        self.issue(order).map_err(|message| meter.error(message))
    }

    pub fn issue(&mut self, order: IssuedOrder) -> Result<(), &'static str> {
        if self.orders.len() + self.bot.actions.pending(None) >= MAX_ORDERS {
            return Err("order limit exceeded");
        }
        if let IssuedOrder::Unit {
            unit,
            order: ref unit_order,
            queue,
        } = order
        {
            let source = unit.or_else(|| self.own_id());
            let replaces_action =
                queue == dotaoss_proto::QueueMode::Now && self.breaks_once(source, *unit_order);
            let body = unit.map_or(Some(0), |u| self.controller_body(u));
            if queue != dotaoss_proto::QueueMode::Now
                && let Some(body) = body
                && self.bot.actions[body].needs_start()
            {
                self.flush_body_action(body, source);
            } else if replaces_action && let Some(body) = body {
                self.bot.reset_body_continuations(body, true);
                let action = source.and_then(|source| self.unit(source)).and_then(|u| {
                    dotaoss_bot_sdk::bot_actions::BotAction::ordinary(*unit_order, u)
                });
                let tick = self.snapshot.map_or(0, |snapshot| snapshot.tick);
                let controller = &mut self.bot.actions[body];
                controller.bind(source);
                if let Some(action) = action {
                    controller.adopt(action, tick);
                } else {
                    controller.clear(false);
                }
            }
        }
        self.orders.push(order);
        Ok(())
    }

    /// Reserve gold, stock and inventory space only after the command has been staged.
    pub fn buy(
        &mut self,
        purchases: &mut Option<Plan>,
        unit: EntityId,
        item: ItemId,
        buyer: Buyer,
    ) -> Result<Purchase, &'static str> {
        let slot = self.current_slot.ok_or("action requires the active bot")?;
        let snapshot = self.snapshot.ok_or("a current view is required")?;
        let bag = purchases.get_or_insert_with(|| Plan::observed(snapshot));
        let order = match buyer {
            Buyer::Courier => IssuedOrder::courier(unit, Order::Buy { item }),
            Buyer::Hero | Buyer::DeadCourier => IssuedOrder::hero(Order::Buy { item }),
        };
        bag.buy(snapshot, slot, item, buyer, || self.issue(order))
    }

    fn flush_body_action(&mut self, body: usize, source: Option<EntityId>) {
        let Some(snapshot) = self.snapshot else {
            return;
        };
        let controller = &mut self.bot.actions[body];
        controller.bind(source);
        if let Some(order) = controller.start_ready(snapshot) {
            assert!(
                self.orders.len() < MAX_ORDERS,
                "controller publication reserved at request time"
            );
            self.orders.push(IssuedOrder::Unit {
                unit: if body == 0 { None } else { source },
                order,
                queue: controller
                    .running()
                    .map_or(dotaoss_proto::QueueMode::Now, |running| running.queue),
            });
        }
    }

    fn breaks_once(&self, source: Option<EntityId>, order: dotaoss_proto::Order) -> bool {
        use dotaoss_proto::Order;
        match order {
            Order::Move { .. }
            | Order::MoveDirection { .. }
            | Order::Attack { .. }
            | Order::Take { .. }
            | Order::Put { .. } => true,
            Order::Cast { slot, .. } => source
                .and_then(|id| self.ability_book(id)?.get(usize::from(slot.index())))
                .and_then(|ability| dotaoss_core::ability_def(ability.id))
                .is_none_or(|ability| !ability.immediate()),
            Order::Use { slot, .. } => source
                .and_then(|id| self.item(id, slot))
                .and_then(|item| dotaoss_core::item_def(item.id))
                .is_none_or(|item| !item.immediate),
            _ => false,
        }
    }
}

pub(crate) fn workshop_full_map(state: &Seat<'_>) -> bool {
    state.workshop_layout
        && state.snapshot.is_some_and(|view| {
            view.map.id == dotaoss_core::DOTA_ID && view.rules().preset.is_standard_dota()
        })
}

pub(crate) fn hero_context<'a>(
    state: &'a Seat<'_>,
    allow_workshop: bool,
) -> Option<(&'a Snapshot, &'a UnitView)> {
    let snapshot = state.snapshot?;
    let workshop = allow_workshop && workshop_full_map(state);
    if !workshop && !supported(snapshot) {
        return None;
    }
    let slot = state.current_slot?;
    let own = state.unit(state.own_id()?)?;
    (own.hp > 0
        && own.max_hp > 0
        && own.kind == UnitKind::Hero
        && own.team == state.team
        && own.owner == Some(slot)
        && state.player(own.id)?.respawn_left == 0)
        .then_some((snapshot, own))
}

pub(crate) fn is_blocked(unit: &UnitView) -> bool {
    unit.statuses.bits & BLOCKED_STATUS != 0
        || unit.action.is_some_and(|action| {
            matches!(
                action.phase,
                dotaoss_proto::ActionPhase::CastPoint | dotaoss_proto::ActionPhase::Channel
            )
        })
}

pub(crate) fn pending_cast_or_use(state: &Seat<'_>) -> bool {
    state.orders.iter().any(|order| {
        matches!(
            order,
            IssuedOrder::Unit {
                unit: None,
                order: Order::Cast { .. } | Order::Use { .. },
                ..
            }
        )
    })
}

pub(crate) fn busy(state: &Seat<'_>, own: &UnitView) -> bool {
    !state.orders.is_empty() || !own.queue().is_empty() || is_blocked(own)
}

pub(crate) fn is_allied_lane_creep(known: &KnownUnit, team: Team) -> bool {
    known.visible
        && known.unit.team == team
        && known.unit.hp > 0
        && dotaoss_core::kind_def(known.unit.kind).lane_creep
}

fn supported(snapshot: &Snapshot) -> bool {
    snapshot.map.id == dotaoss_core::DOTA_ID
        && snapshot.rules().preset == dotaoss_proto::RulePreset::SoloMid
        && snapshot.players.len() == 2
        && snapshot
            .players
            .iter()
            .filter(|player| player.team == Team::Radiant)
            .count()
            == 1
        && snapshot
            .players
            .iter()
            .filter(|player| player.team == Team::Dire)
            .count()
            == 1
}

pub fn mode<B: Budget>(
    meter: &mut B,
    state: &mut Seat<'_>,
    mode: &str,
    thinking: bool,
) -> Result<Option<f64>, B::Error> {
    if workshop_full_map(state) {
        return workshop::callback(meter, state, mode, thinking);
    }
    if !matches!(mode, "laning" | "attack" | "retreat" | "farm") {
        return Ok(Some(0.0));
    }
    let Some((snapshot, own)) = hero_context(state, false) else {
        if thinking && mode == "attack" && state.bot.default_target {
            state.bot.target = None;
            state.bot.default_target = false;
        }
        return Ok(Some(0.0));
    };
    let pregame = thinking && mode == "laning" && snapshot.game_tick < snapshot.horn;
    meter.charge(4 + snapshot.units.len() as u64 * if thinking { 3 } else { 2 })?;
    if !thinking {
        return Ok(Some(desire(state, snapshot, own, mode)));
    }
    let attack_target =
        (mode == "attack").then(|| enemy(snapshot, own, UnitKind::Hero).map(|unit| unit.id));
    if busy(state, own) {
        if let Some(target) = attack_target {
            state.bot.target = target;
            state.bot.default_target = target.is_some();
        }
        return Ok(None);
    }
    if pregame && let Some(target) = laning::pregame_target(meter, snapshot, own)? {
        let source = own.id;
        let previous = state
            .bot
            .native_laning
            .filter(|action| action.source == source);
        let action = laning::movement(previous, source, own.pos, target, snapshot.tick);
        return laning::publish(meter, state, action);
    }
    let pending = state.bot.pending_once;
    if mode != "retreat"
        && pending.is_some_and(|shot| {
            !shot.launched
                && snapshot
                    .units
                    .iter()
                    .any(|known| known.unit.id == shot.target && known.visible && known.unit.hp > 0)
        })
    {
        if let Some(target) = attack_target {
            state.bot.target = target;
            state.bot.default_target = target.is_some();
        }
        return Ok(None);
    }
    let (order, once) = decision(snapshot, own, mode).map_err(|error| meter.error(error))?;
    let source = own.id;
    let tick = snapshot.tick;
    let expires_at = native_once_deadline(tick, own.attack_point.millis());
    if let Some(target) = attack_target {
        state.bot.target = target;
        state.bot.default_target = target.is_some();
    }
    let once_target = if once
        && let Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(target),
        } = order
    {
        Some(target)
    } else {
        None
    };
    state.order(meter, IssuedOrder::hero(order))?;
    if let Some(target) = once_target {
        state.bot.pending_once = Some(PendingOnce {
            source,
            target,
            tick,
            launched: false,
            expires_at: Some(expires_at),
        });
    }
    Ok(None)
}

fn native_once_deadline(tick: u32, windup: u32) -> u32 {
    let second = u64::from(dotaoss_core::rules::TICKS_PER_SECOND);
    let windup_ticks = (u64::from(windup) * second).div_ceil(1000);
    let lease = (windup_ticks + second).clamp(second, 10 * second) as u32;
    tick.saturating_add(lease)
}

fn enemy<'a>(snapshot: &'a Snapshot, own: &UnitView, kind: UnitKind) -> Option<&'a UnitView> {
    snapshot
        .units
        .iter()
        .filter(|known| {
            known.visible
                && known.unit.team != own.team
                && known.unit.hp > 0
                && known.unit.kind == kind
                && known.unit.statuses.bits & StatusFlags::INVULNERABLE == 0
        })
        .map(|known| &known.unit)
        .min_by_key(|unit| distance(own.pos, unit.pos))
}

fn desire(state: &Seat<'_>, snapshot: &Snapshot, own: &UnitView, mode: &str) -> f64 {
    match mode {
        "laning" => 0.3,
        "retreat"
            if i64::from(own.hp) * 100 < i64::from(own.max_hp) * 35
                || (mode_is(state, "retreat")
                    && i64::from(own.hp) * 100 < i64::from(own.max_hp) * 90) =>
        {
            0.95
        }
        "attack"
            if enemy(snapshot, own, UnitKind::Hero).is_some_and(|target| {
                own.pos.within(target.pos, Fixed::from_int(900))
                    && i64::from(own.hp) * i64::from(target.max_hp)
                        >= i64::from(target.hp) * i64::from(own.max_hp)
            }) =>
        {
            0.6
        }
        "farm"
            if enemy(snapshot, own, UnitKind::CreepNeutral)
                .is_some_and(|target| own.pos.within(target.pos, Fixed::from_int(900))) =>
        {
            0.4
        }
        _ => 0.0,
    }
}

fn decision(
    snapshot: &Snapshot,
    own: &UnitView,
    mode: &str,
) -> Result<(Order, bool), &'static str> {
    if mode == "retreat" {
        return Ok((
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(dotaoss_core::fountain_pos(
                    snapshot.map,
                    own.team,
                )),
            },
            false,
        ));
    }
    let target = match mode {
        "attack" => enemy(snapshot, own, UnitKind::Hero).map(|target| (target, false)),
        "farm" => enemy(snapshot, own, UnitKind::CreepNeutral).map(|target| (target, false)),
        _ => dotaoss_bot_sdk::lasthit::target(snapshot, own)?.map(|target| (target, true)),
    };
    if let Some((target, once)) = target {
        return Ok((
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(target.id),
            },
            once,
        ));
    }
    Ok((
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Pos(lane_goal(snapshot, own)),
        },
        false,
    ))
}

fn lane_goal(snapshot: &Snapshot, own: &UnitView) -> Vec2 {
    let mid = dotaoss_core::rules::MAP_SIZE / 2;
    let middle = Vec2::from_ints(mid, mid);
    let enemy_base = dotaoss_core::fountain_pos(snapshot.map, own.team.enemy());
    let front = snapshot
        .units
        .iter()
        .filter(|known| is_allied_lane_creep(known, own.team))
        .map(|known| dotaoss_core::clamp_to_map(known.unit.pos))
        .min_by_key(|point| distance(*point, enemy_base));
    let Some(front) =
        front.filter(|front| distance(*front, enemy_base) < distance(middle, enemy_base))
    else {
        return middle;
    };
    let home = dotaoss_core::fountain_pos(snapshot.map, own.team);
    let behind = dotaoss_core::point_along(front, home, Fixed::from_int(200));
    // Stable waypoints avoid replacing a standing attack for every small movement of the wave.
    let cell = 256 * i64::from(Fixed::ONE.raw);
    let snap = |value: Fixed, from: Fixed, towards: Fixed| {
        let raw = i64::from(value.raw);
        let rounded = if towards >= from {
            (raw + cell - 1).div_euclid(cell) * cell
        } else {
            raw.div_euclid(cell) * cell
        };
        Fixed {
            raw: rounded.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        }
    };
    dotaoss_core::clamp_to_map(Vec2 {
        x: snap(behind.x, front.x, home.x),
        y: snap(behind.y, front.y, home.y),
    })
}

fn mode_is(state: &Seat<'_>, name: &str) -> bool {
    state
        .bot
        .mode
        .checked_sub(1)
        .and_then(|index| BOT_MODES.get(usize::from(index)))
        .is_some_and(|mode| *mode == name)
}

/// The same default modes and auxiliary actions used by packs with no overrides.
pub struct StockBot {
    slots: Vec<SlotId>,
    bots: Vec<BotState>,
    next_arbitration: Vec<Option<u32>>,
    memory: Memory,
}

struct Native;
impl Budget for Native {
    type Error = BotError;
    fn charge(&mut self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn error(&mut self, message: &'static str) -> Self::Error {
        BotError::new(MemoryError(message))
    }
}

/// Orders and tactical chat lines staged by one single-seat [`StockBot::think_seat`] turn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeatTurn {
    pub orders: Vec<IssuedOrder>,
    pub lines: Vec<dotaoss_proto::Line>,
}

impl StockBot {
    pub fn new(slots: Vec<SlotId>) -> Result<Self, BotError> {
        Commands::for_seats(&slots).map_err(BotError::new)?;
        laning::prepare();
        Ok(Self {
            bots: slots.iter().map(|_| BotState::default()).collect(),
            next_arbitration: vec![None; slots.len()],
            memory: Memory::new(),
            slots,
        })
    }

    /// Creates a boxed built-in bot for the seats of `roster`.
    pub fn sit(roster: dotaoss_bot_sdk::Roster<'_>) -> Result<Box<dyn Bot>, BotError> {
        let slots = roster.seats.iter().map(|seat| seat.slot).collect();
        Ok(Box::new(Self::new(slots)?))
    }

    /// Run one single-seat turn and return all staged orders and tactical chat lines.
    pub fn think_seat(
        &mut self,
        session: &dotaoss_bot_sdk::BotSession,
        rng: &mut dotaoss_bot_sdk::BotRng,
    ) -> Result<SeatTurn, BotError> {
        let tick = session
            .current()
            .ok_or_else(|| BotError::new(MemoryError("a current view is required")))?
            .tick;
        let mut out = Commands::for_seats(&self.slots).map_err(BotError::new)?;
        self.think(
            Turn {
                tick,
                sessions: &[session],
                rng,
            },
            &mut out,
        )?;
        Ok(SeatTurn {
            orders: out.iter().map(|(_, order)| order.clone()).collect(),
            lines: out.lines().map(|(_, line)| line.clone()).collect(),
        })
    }
}

impl Bot for StockBot {
    fn seats(&self) -> &[SlotId] {
        &self.slots
    }

    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        let session = turn.validate(&self.slots, out)?;
        let snapshot = self
            .memory
            .observe_team(turn.sessions)
            .map_err(BotError::new)?;
        let mut purchases = None;
        let mut orders = Vec::new();
        for (index, &slot) in self.slots.iter().enumerate() {
            orders.clear();
            let mut seat = Seat {
                snapshot: Some(snapshot),
                current_slot: Some(slot),
                team: session.team(),
                assigned_lanes: [0; 5],
                workshop_layout: true,
                bot: &mut self.bots[index],
                orders: &mut orders,
                team_desires: TeamDesires::default(),
            };
            seat.complete_once();
            seat.bot.actions.flush(snapshot, slot, true, seat.orders);
            let next = &mut self.next_arbitration[index];
            if next.is_none_or(|at| snapshot.tick >= at) {
                let mut best = (0, 0.0);
                for (at, name) in BOT_MODES.iter().enumerate() {
                    let desire = mode(&mut Native, &mut seat, name, false)?.unwrap_or_default();
                    if desire > best.1 {
                        best = (at as u8 + 1, desire);
                    }
                }
                (seat.bot.mode, seat.bot.desire) = best;
                let wait = arbitration_wait(index, self.slots.len(), *next);
                *next = Some(snapshot.tick.saturating_add(wait));
            }
            if let Some(active) = seat.bot.mode.checked_sub(1) {
                mode(&mut Native, &mut seat, BOT_MODES[usize::from(active)], true)?;
            }
            for hook in [
                AuxiliaryHook::Ability,
                AuxiliaryHook::Courier,
                AuxiliaryHook::Level,
                AuxiliaryHook::Item,
            ] {
                auxiliary(&mut Native, &mut seat, hook)?;
            }
            if let Some((unit, item)) = economy::purchase(&mut Native, &seat)? {
                seat.buy(&mut purchases, unit, item, Buyer::Hero)
                    .map_err(|error| Native.error(error))?;
            }
            if seat
                .bot
                .pending_once
                .is_some_and(|request| request.launched)
            {
                seat.bot.pending_once = None;
            }
            for order in orders.iter() {
                out.push(slot, order.clone()).map_err(BotError::new)?;
            }
        }
        Ok(())
    }
}

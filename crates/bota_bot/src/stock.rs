//! SF Solo Mid defaults. native_laning.md describes pregame movement and its coverage;
//! the other policy thresholds remain explicit reconstruction assumptions.

mod auxiliary;
pub mod courier;
pub mod economy;
mod items;
pub mod laning;
mod workshop;
const COMMAND_RETRY_TICKS: u32 = bota_core::rules::TICKS_PER_SECOND;
pub(super) const BLOCKED_STATUS: u32 =
    StatusFlags::STUNNED | StatusFlags::FEARED | StatusFlags::CASTING | StatusFlags::CHANNELLING;

pub use workshop::baseline_lane_desires;
pub use auxiliary::{AuxiliaryHook, auxiliary};
use crate::{memory::{KnownUnit, Snapshot, PendingOnce, Player}, orders::Controllers};
use bota_client_core::IssuedOrder;
use bota_proto::{Fixed, Order, StatusFlags, Target, Team, UnitKind, UnitView, Vec2, EntityId, SlotId, AbilityView, ItemSlot, ItemView};

const MAX_ORDERS: usize = bota_proto::limits::MAX_ORDERS_PER_TICK;
pub const NEUTRAL_ENCHANTMENT_SLOT: ItemSlot = ItemSlot(17);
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
];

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
    pub ability: bota_proto::AbilityId,
    pub issued_at: u32,
}

/// Only a discarded native reply rewinds host continuations; Lua-visible state does not.
#[derive(Clone, Copy, Default)]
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
        self.continuations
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
            bota_core::rules::LANE_MID => Some(Self::Mid),
            bota_core::rules::LANE_TOP => Some(Self::Top),
            bota_core::rules::LANE_BOT => Some(Self::Bot),
            _ => None,
        }
    }
    pub fn from_engine(lane: i32) -> Option<Self> {
        Self::from_core(match lane {
            1 => bota_core::rules::LANE_TOP,
            2 => bota_core::rules::LANE_MID,
            3 => bota_core::rules::LANE_BOT,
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

impl Snapshot {
    pub fn player(&self, id: EntityId) -> Option<&Player> {
        self.players.iter().find(|player| player.unit == Some(id))
    }
    pub fn unit(&self, id: EntityId) -> Option<&UnitView> {
        Some(&self.known_unit(id)?.unit)
    }
    pub fn ability_book(&self, id: EntityId) -> Option<&[AbilityView]> {
        self.player(id)
            .and_then(|player| player.kit.as_ref())
            .map(|kit| kit.abilities.as_slice())
            .or_else(|| self.unit(id).map(|unit| unit.abilities.as_slice()))
    }

    pub fn item(&self, id: EntityId, slot: ItemSlot, workshop: bool) -> Option<ItemView> {
        Self::item_on(self.player(id), self.unit(id), slot, workshop)
    }

    pub fn item_on(
        player: Option<&Player>,
        unit: Option<&UnitView>,
        slot: ItemSlot,
        workshop: bool,
    ) -> Option<ItemView> {
        let kit = player.and_then(|player| player.kit.as_ref());
        match usize::from(slot.0) {
            index @ 0..=8 => kit
                .map(|kit| kit.items.as_slice())
                .or_else(|| unit.map(|unit| unit.items.as_slice()))?
                .get(index)
                .copied()
                .flatten(),
            index @ 9..=14 => player?.stash.as_ref()?.get(index - 9).copied().flatten(),
            index if index == usize::from(ItemSlot::TOWN_PORTAL.0) => kit
                .map(|kit| &kit.town_portal)
                .or_else(|| unit.map(|unit| &unit.town_portal))?
                .to_owned(),
            _ if slot == ItemSlot::NEUTRAL || workshop && slot == NEUTRAL_ENCHANTMENT_SLOT => {
                let owner = player.map(|player| player.slot).or_else(|| unit?.owner)?;
                let equipment = kit.and_then(|kit| kit.neutral).or_else(|| unit?.neutral)?;
                if !workshop {
                    equipment.mana_cost?;
                }
                if slot == ItemSlot::NEUTRAL {
                    return bota_client_core::neutral_as_item(equipment, owner);
                }
                let enchantment = equipment.enchantment?;
                let passive = bota_proto::NeutralEquipmentView {
                    artifact: enchantment.item,
                    enchantment: None,
                    cooldown_left: 0,
                    mana_cost: Some(0),
                    active: false,
                };
                let item = bota_client_core::neutral_as_item(passive, owner)?;
                Some(ItemView {
                    level: enchantment.level,
                    ..item
                })
            }
            _ => None,
        }
    }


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
        self.snapshot?.players.iter().find(|player| player.slot == slot)?.unit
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
        self.snapshot?.item(id, slot, self.workshop_layout)
    }
    fn controller_body(&self, id: EntityId) -> Option<usize> {
        self.bot.actions.body(self.snapshot?, self.current_slot?, id)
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
            self
                .orders
                .push(IssuedOrder::hero(bota_proto::Order::Move {
                    target: bota_proto::Target::None,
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
        let source = order.unit.or_else(|| self.own_id());
        let replaces_action = !order.queue && self.breaks_once(source, order.order);
        let body = order
            .unit
            .map_or(Some(0), |unit| self.controller_body(unit));
        if order.queue
            && let Some(body) = body
            && self.bot.actions[body].needs_start()
        {
            self.flush_body_action( body, source);
        } else if replaces_action && let Some(body) = body {
            self.bot.reset_body_continuations( body, true);
            let action = source
                .and_then(|source| self.unit(source))
                .and_then(|unit| {
                    bota_client_core::bot_actions::BotAction::ordinary(order.order, unit)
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
        self.orders.push(order);
        Ok(())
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
            self.orders.push(IssuedOrder {
                unit: if body == 0 { None } else { source },
                order,
                queue: controller
                    .running()
                    .is_some_and(|running| running.behind_cast),
            });
        }
    }

    fn breaks_once(&self, source: Option<EntityId>, order: bota_proto::Order) -> bool {
        use bota_proto::Order;
        match order {
            Order::Move { .. }
            | Order::MoveDirection { .. }
            | Order::Attack { .. }
            | Order::Take { .. }
            | Order::Put { .. } => true,
            Order::Cast { slot, .. } => source
                .and_then(|id| self.ability_book(id)?.get(usize::from(slot.0)))
                .and_then(|ability| bota_core::ability_def(ability.id))
                .is_none_or(|ability| !ability.immediate()),
            Order::Use { slot, .. } => source
                .and_then(|id| self.item(id, slot))
                .and_then(|item| bota_core::item_def(item.id))
                .is_none_or(|item| !item.immediate),
            _ => false,
        }
    }
}

pub(super) fn workshop_full_map(state: &Seat<'_>) -> bool {
    state.workshop_layout
        && state.snapshot.is_some_and(|view| {
            view.map.id == bota_core::DOTA_ID && view.rules().preset.is_standard_dota()
        })
}

pub(super) fn hero_context<'a>(state: &'a Seat<'_>, allow_workshop: bool) -> Option<(&'a Snapshot, &'a UnitView)> {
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

pub(super) fn is_blocked(unit: &UnitView) -> bool {
    unit.statuses.bits & BLOCKED_STATUS != 0
}

pub(super) fn pending_cast_or_use(state: &Seat<'_>) -> bool {
    state.orders.iter().any(|order| {
        order.unit.is_none() && matches!(order.order, Order::Cast { .. } | Order::Use { .. })
    })
}

pub(super) fn busy(state: &Seat<'_>, own: &UnitView) -> bool {
    !state.orders.is_empty() || !own.queue.is_empty() || is_blocked(own)
}

pub(super) fn is_allied_lane_creep(known: &KnownUnit, team: Team) -> bool {
    known.visible
        && known.unit.team == team
        && known.unit.hp > 0
        && bota_core::kind_def(known.unit.kind).lane_creep
}

fn supported(snapshot: &Snapshot) -> bool {
    snapshot.map.id == bota_core::DOTA_ID
        && snapshot.rules().preset == bota_proto::RulePreset::SoloMid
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

pub fn mode<B: Budget>(meter: &mut B, state: &mut Seat<'_>, mode: &str, thinking: bool) -> Result<Option<f64>, B::Error> {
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
        let previous = state.bot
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
    let (order, once) = decision(snapshot, own, mode)
        .map_err(|()| meter.error("received attack statistics exceed projection range"))?;
    let source = own.id;
    let tick = snapshot.tick;
    let expires_at = native_once_deadline(tick, own.attack_point);
    if let Some(target) = attack_target {
        state.bot.target = target;
        state.bot.default_target = target.is_some();
    }
    state.order(meter, IssuedOrder::hero(order))?;
    if once
        && let Order::Attack {
            target: Target::Unit(target),
        } = order
    {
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
    let second = u64::from(bota_core::rules::TICKS_PER_SECOND);
    let windup_ticks = (u64::from(windup) * second).div_ceil(1000);
    let lease = (windup_ticks + second).clamp(second, 10 * second) as u32;
    tick.saturating_add(lease)
}

fn distance(a: Vec2, b: Vec2) -> i128 {
    let x = i128::from(a.x.raw) - i128::from(b.x.raw);
    let y = i128::from(a.y.raw) - i128::from(b.y.raw);
    x * x + y * y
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

fn projected_hit(own: &UnitView, target: &UnitView) -> Result<i32, ()> {
    let class = bota_core::attack_class_pct(own.kind, target.kind);
    let amount = (i64::from(own.attack_damage_min.max(0)) * i64::from(class) / 100)
        .clamp(0, i64::from(i32::MAX)) as i32;
    bota_client_core::observed_physical_damage(amount, target.armor).ok_or(())
}

fn last_hit<'a>(snapshot: &'a Snapshot, own: &UnitView) -> Result<Option<&'a UnitView>, ()> {
    let mut best: Option<&UnitView> = None;
    for known in &snapshot.units {
        let target = &known.unit;
        if !known.visible
            || target.hp <= 0
            || target.statuses.bits & StatusFlags::INVULNERABLE != 0
            || !bota_core::kind_def(target.kind).lane_creep
        {
            continue;
        }
        let range = i128::from(own.attack_range.raw.max(0))
            + i128::from(own.bound.raw.max(0))
            + i128::from(target.bound.raw.max(0));
        if distance(own.pos, target.pos) > range * range {
            continue;
        }
        let hit = projected_hit(own, target)?;
        if target.hp > hit
            || (target.team == own.team
                && !bota_core::is_deniable(target.kind, target.hp, target.max_hp))
        {
            continue;
        }
        let rank = |unit: &UnitView| (unit.team == own.team, unit.hp, unit.id);
        if best.is_none_or(|previous| rank(target) < rank(previous)) {
            best = Some(target);
        }
    }
    Ok(best)
}

fn decision(snapshot: &Snapshot, own: &UnitView, mode: &str) -> Result<(Order, bool), ()> {
    if mode == "retreat" {
        return Ok((
            Order::Move {
                target: Target::Pos(bota_core::fountain_pos(snapshot.map, own.team)),
            },
            false,
        ));
    }
    let target = match mode {
        "attack" => enemy(snapshot, own, UnitKind::Hero).map(|target| (target, false)),
        "farm" => enemy(snapshot, own, UnitKind::CreepNeutral).map(|target| (target, false)),
        _ => last_hit(snapshot, own)?.map(|target| (target, true)),
    };
    if let Some((target, once)) = target {
        return Ok((
            Order::Attack {
                target: Target::Unit(target.id),
            },
            once,
        ));
    }
    Ok((
        Order::Attack {
            target: Target::Pos(lane_goal(snapshot, own)),
        },
        false,
    ))
}

fn lane_goal(snapshot: &Snapshot, own: &UnitView) -> Vec2 {
    let mid = bota_core::rules::MAP_SIZE / 2;
    let middle = Vec2::from_ints(mid, mid);
    let enemy_base = bota_core::fountain_pos(snapshot.map, own.team.enemy());
    let front = snapshot
        .units
        .iter()
        .filter(|known| is_allied_lane_creep(known, own.team))
        .map(|known| bota_core::clamp_to_map(known.unit.pos))
        .min_by_key(|point| distance(*point, enemy_base));
    let Some(front) =
        front.filter(|front| distance(*front, enemy_base) < distance(middle, enemy_base))
    else {
        return middle;
    };
    let home = bota_core::fountain_pos(snapshot.map, own.team);
    let behind = bota_core::point_along(front, home, Fixed::from_int(200));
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
    bota_core::clamp_to_map(Vec2 {
        x: snap(behind.x, front.x, home.x),
        y: snap(behind.y, front.y, home.y),
    })
}

fn mode_is(state: &Seat<'_>, name: &str) -> bool {
    state.bot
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
    memory: crate::memory::Memory,
}

struct Native;
impl Budget for Native {
    type Error = crate::BotError;
    fn charge(&mut self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn error(&mut self, message: &'static str) -> Self::Error {
        crate::BotError::new(crate::memory::MemoryError(message))
    }
}

impl StockBot {
    pub fn new(slots: Vec<SlotId>) -> Result<Self, crate::BotError> {
        crate::Commands::for_seats(&slots).map_err(crate::BotError::new)?;
        laning::prepare();
        Ok(Self {
            bots: slots.iter().map(|_| BotState::default()).collect(),
            next_arbitration: vec![None; slots.len()],
            memory: crate::memory::Memory::new(),
            slots,
        })
    }
}

impl crate::Bot for StockBot {
    fn seats(&self) -> &[SlotId] {
        &self.slots
    }

    fn think(&mut self, turn: crate::Turn<'_>, out: &mut crate::Commands) -> Result<(), crate::BotError> {
        use crate::shop::{Buyer, Projection};
        let session = turn.validate(&self.slots, out)?;
        let snapshot = self.memory.observe(session).map_err(crate::BotError::new)?;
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
            for hook in [AuxiliaryHook::Ability, AuxiliaryHook::Courier, AuxiliaryHook::Level, AuxiliaryHook::Item] {
                auxiliary(&mut Native, &mut seat, hook)?;
            }
            if let Some((_, item)) = economy::purchase(&mut Native, &seat)? {
                let bag = purchases.get_or_insert_with(|| Projection::observed(snapshot));
                if let Ok(plan) = bag.plan_buy(snapshot, slot, item, Buyer::Hero) {
                    seat.order(&mut Native, IssuedOrder::hero(Order::Buy {item}))?;
                    bag.commit_buy(slot, plan);
                }
            }
            if seat.bot.pending_once.is_some_and(|request| request.launched) {
                seat.bot.pending_once = None;
            }
            for &order in orders.iter() {
                out.push(slot, order).map_err(crate::BotError::new)?;
            }
        }
        Ok(())
    }
}

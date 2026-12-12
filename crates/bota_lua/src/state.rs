use bota_client_core::IssuedOrder;
use bota_proto::{AbilityView, EntityId, HeroId, ItemSlot, ItemView, SlotId, Team, UnitView};
use luagee::{LuaError, TableId, Value, Vm};

use crate::{BindingError, BotSeat};

pub(crate) const MAX_ORDERS: usize = bota_proto::limits::MAX_ORDERS_PER_TICK;
/// Workshop inventory index for the enchantment paired with the neutral artifact.
pub(crate) const NEUTRAL_ENCHANTMENT_SLOT: ItemSlot = ItemSlot(17);
use bota_bot::orders::Controllers;
pub(crate) use bota_bot::memory::{KnownUnit, MAX_HANDLES, PendingOnce, Player, Snapshot, UnitStatistics};
#[cfg(test)]
pub(crate) use bota_bot::memory::AttackFact;

impl From<bota_bot::memory::MemoryError> for BindingError {
    fn from(error: bota_bot::memory::MemoryError) -> Self {
        Self::Configuration(error.0)
    }
}

/// Resolving a handle or a tracked unit is an indexed lookup: its price does not grow with the
/// handles pinned or the units tracked.
pub(crate) const HANDLE_FUEL: u64 = 1;
/// The unit a handle names once Dota would call it invalid. No view holds it: its ids count up from zero with generation zero.
pub(crate) const INVALID_UNIT: EntityId = EntityId {
    idx: u32::MAX,
    generation: u32::MAX,
};
/// Script-only handles for non-targetable base blocker bodies.
const BASE_THINKER_FIRST: u32 = 1 << 31;
// Covers two snapshots during replacement, handle storage, callback captures and bounded seat bookkeeping.
pub(crate) const HOST_STORAGE_BYTES: usize = 16 << 20;

#[derive(Default)]
pub(crate) struct BotState {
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
pub(crate) struct NativeCourierCommand {
    pub unit: EntityId,
    pub ability: bota_proto::AbilityId,
    pub issued_at: u32,
}

/// Only a discarded native reply rewinds host continuations; Lua-visible state does not.
#[derive(Clone, Copy)]
pub(crate) struct HostCheckpoint {
    pub last_chat: Option<u32>,
    pub pending_once: Option<PendingOnce>,
    pub native_courier: Option<NativeCourierCommand>,
    pub courier_command: Option<(u8, u32)>,
    pub native_laning: Option<crate::default_bot::LaningMovement>,
    pub actions: Controllers,
}

impl Default for HostCheckpoint {
    fn default() -> Self {
        Self {
            last_chat: None,
            pending_once: None,
            native_courier: None,
            courier_command: None,
            native_laning: None,
            actions: Controllers::default(),
        }
    }
}

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
impl BotState {
    pub fn checkpoint(&self) -> HostCheckpoint {
        self.continuations
    }
    pub fn restore(&mut self, checkpoint: HostCheckpoint) {
        self.continuations = checkpoint;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lane {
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
pub(crate) struct LaneDesires([f64; 3]);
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
pub(crate) struct TeamDesires {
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

/// A Captains Mode lobby action emitted by `hero_selection.lua` during a selection frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmAction {
    /// Claim `slot` as captain for the script's team (`SetCMCaptain`).
    SetCaptain { slot: SlotId },
    /// Ban `hero` as the active banning team's captain (`CMBanHero`).
    Ban { hero: HeroId },
    /// Draft-pick `hero` as the active picking team's captain (`CMPickHero`).
    Pick { hero: HeroId },
}

pub(crate) const MAX_CM_ACTIONS_PER_FRAME: usize = 8;

pub(crate) struct State {
    pub activity_profiles:
        std::sync::Arc<std::collections::BTreeMap<String, bota_client_core::ActivityProfile>>,
    pub planted_tree_ids: std::collections::BTreeMap<u32, bota_proto::Vec2>,
    pub next_planted_tree_id: u32,
    pub workshop_layout: bool,
    pub mutable_vectors: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub rune_seen: [Option<u32>; 6],
    pub rune_visible: [Option<bool>; 6],

    pub statistics: Option<crate::statistics::SharedStatistics>,

    pub team: Team,
    pub seats: Vec<BotSeat>,
    pub declared_bots: [bool; 10],
    pub team_desires: TeamDesires,
    pub current_slot: Option<SlotId>,
    pub snapshot: Option<Snapshot>,
    pub sight: Option<bota_client_core::SightGround>,
    pub sight_prepared: bool,
    pub sight_lit: std::cell::RefCell<Option<Vec<u64>>>,
    pub sight_lit_ready: std::cell::Cell<bool>,
    pub orders: Vec<IssuedOrder>,
    pub chat: Vec<bota_proto::Line>,
    pub chat_callbacks: Option<TableId>,
    pub workshop_callbacks: Option<crate::api::callbacks::Callbacks>,
    pub workshop_paths: Option<crate::api::avoidance::PathCallbacks>,
    pub units: crate::handles::Pinned<EntityId>,
    unit_identities: crate::handles::Identities<EntityId>,
    pub unit_methods: Option<TableId>,
    pub vectors: Option<crate::vector::Vectors>,
    pub host_purchase: Option<Value>,
    pub ability_methods: Option<TableId>,
    pub ability_index: Option<Value>,
    pub abilities: crate::handles::Pinned<super::api::abilities::Identity>,
    pub ability_identities: crate::handles::Identities<super::api::abilities::Identity>,
    pub bots: Vec<BotState>,
    pub selecting: bool,
    pub selection_tick: u32,
    pub selection_lobby: Option<crate::api::players::SelectionLobby>,
    pub selection_finished: bool,
    pub assigned_lanes: [u8; 5],
    pub picks: Vec<Option<HeroId>>,
    pub cm_actions: Vec<CmAction>,
    pub purchases: Option<super::api::shop::Projection>,
}

impl State {
    pub(crate) const fn base_thinker_id(index: u32) -> EntityId {
        EntityId {
            idx: BASE_THINKER_FIRST + index,
            generation: 0,
        }
    }

    pub(crate) fn base_thinker(
        &self,
        id: EntityId,
    ) -> Option<(bota_proto::Vec2, bota_proto::Fixed)> {
        if id.generation != 0 || !self.workshop_layout {
            return None;
        }
        let index = id.idx.checked_sub(BASE_THINKER_FIRST)?;
        self.snapshot.as_ref()?.base_thinkers().nth(index as usize)
    }
    pub fn new(team: Team, seats: &[BotSeat]) -> Self {
        Self {
            activity_profiles: std::sync::Arc::new(std::collections::BTreeMap::new()),
            team,
            statistics: None,
            planted_tree_ids: Default::default(),
            next_planted_tree_id: 0,
            workshop_layout: false,
            mutable_vectors: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            rune_seen: [None; 6],
            rune_visible: [None; 6],
            seats: seats.to_vec(),
            declared_bots: [false; 10],
            team_desires: TeamDesires::default(),
            current_slot: Some(seats[0].slot),
            snapshot: None,
            sight: None,
            sight_prepared: false,
            sight_lit: std::cell::RefCell::new(None),
            sight_lit_ready: std::cell::Cell::new(false),
            orders: Vec::with_capacity(MAX_ORDERS),
            chat: Vec::new(),
            chat_callbacks: None,
            workshop_callbacks: None,
            workshop_paths: None,
            units: crate::handles::Pinned::new(),
            unit_identities: crate::handles::Identities::new(),
            unit_methods: None,
            vectors: None,
            host_purchase: None,
            ability_methods: None,
            ability_index: None,
            abilities: crate::handles::Pinned::new(),
            ability_identities: crate::handles::Identities::new(),
            bots: (0..seats.len()).map(|_| BotState::default()).collect(),
            selecting: false,
            selection_tick: 0,
            selection_lobby: None,
            selection_finished: false,
            assigned_lanes: [0; 5],
            picks: vec![None; seats.len()],
            cm_actions: Vec::new(),
            purchases: None,
        }
    }

    pub fn active_bot_index(&self) -> Option<usize> {
        self.seat_index(self.current_slot?)
    }

    pub fn bot_index(&self) -> usize {
        self.active_bot_index()
            .expect("active slot belongs to the team")
    }

    pub(crate) fn prepare_sight(&mut self, snapshot: &Snapshot) {
        bota_client_core::SightGround::refresh_forest(
            &mut self.sight,
            &snapshot.statics,
            &snapshot.felled_trees,
            &snapshot.planted_trees,
        );
        self.sight_prepared = self.sight.is_some();
        self.sight_lit_ready.set(false);
        if self.sight.is_none() {
            *self.sight_lit.borrow_mut() = None;
        }
    }

    /// Lazily populates the 288x288 team sight bitgrid at most once per tick on the first
    /// visibility query, avoiding per-tick full-map raycasts when no script queries visibility.
    pub(crate) fn sight_bit_at(&self, snapshot: &Snapshot, at: bota_proto::Vec2) -> Option<bool> {
        if !self.sight_prepared {
            return None;
        }
        let sight = self.sight.as_ref()?;
        let mut guard = self.sight_lit.borrow_mut();
        if !self.sight_lit_ready.get() {
            let lit =
                guard.get_or_insert_with(|| vec![0u64; bota_client_core::SightGround::LIT_WORDS]);
            sight.lit_units(
                snapshot
                    .units
                    .iter()
                    .filter(|known| known.visible)
                    .map(|known| &known.unit),
                self.team,
                lit,
            );
            self.sight_lit_ready.set(true);
        }
        guard
            .as_deref()
            .map(|lit| bota_client_core::SightGround::bit_at(lit, at))
    }

    pub fn snapshot(&self, vm: &mut Vm) -> Result<&Snapshot, LuaError> {
        self.snapshot
            .as_ref()
            .ok_or_else(|| vm.error("a current view is required"))
    }

    pub fn seat_index(&self, slot: SlotId) -> Option<usize> {
        self.seats.iter().position(|seat| seat.slot == slot)
    }

    pub fn is_declared_bot(&self, slot: SlotId) -> bool {
        self.seat_index(slot).is_some()
            || self
                .declared_bots
                .get(usize::from(slot.0))
                .copied()
                .unwrap_or(false)
    }

    pub fn own_id(&self) -> Option<EntityId> {
        let slot = self.current_slot?;
        self.snapshot
            .as_ref()?
            .players
            .iter()
            .find(|player| player.slot == slot)?
            .unit
    }

    pub fn require_own(&self, vm: &mut Vm, id: EntityId) -> Result<(), LuaError> {
        if Some(id) != self.own_id() {
            return Err(vm.error("action requires the active bot"));
        }
        Ok(())
    }

    pub fn unit(&self, id: EntityId) -> Option<&UnitView> {
        self.known_unit(id).map(|known| &known.unit)
    }

    pub fn known_unit(&self, id: EntityId) -> Option<&KnownUnit> {
        self.snapshot.as_ref()?.known_unit(id)
    }

    pub fn visible_unit(&self, id: EntityId) -> Option<&KnownUnit> {
        self.known_unit(id).filter(|known| known.visible)
    }

    pub fn player(&self, id: EntityId) -> Option<&Player> {
        self.snapshot
            .as_ref()?
            .players
            .iter()
            .find(|player| player.unit == Some(id))
    }

    pub fn owner_slot(&self, id: EntityId) -> Option<SlotId> {
        self.player(id)
            .map(|player| player.slot)
            .or_else(|| self.unit(id).and_then(|unit| unit.owner))
    }

    pub fn is_dead_hero(&self, id: EntityId) -> bool {
        self.player(id)
            .is_some_and(|player| player.respawn_left > 0)
    }

    pub fn is_dead_ally(&self, id: EntityId) -> bool {
        self.player(id)
            .is_some_and(|player| player.team == self.team && player.respawn_left > 0)
    }

    pub fn dead_ally_pos(&self, id: EntityId) -> Option<(&Player, bota_proto::Vec2)> {
        let snapshot = self.snapshot.as_ref()?;
        let player = self
            .player(id)
            .filter(|player| player.team == self.team && player.respawn_left > 0)?;
        let pos = player.last_seen.map_or_else(
            || bota_core::fountain_pos(snapshot.map, self.team),
            |(_, pos)| pos,
        );
        Some((player, pos))
    }

    pub fn teammate_bot(&self, id: EntityId) -> Option<&Player> {
        self.player(id)
            .filter(|player| player.team == self.team && self.is_declared_bot(player.slot))
    }

    /// A receiver this seat may ask about: a body, player or courier of its own team, or any body in view.
    /// The reference refuses the rest ("cannot be seen"). O(units + players): callers have paid.
    pub fn askable(&self, id: EntityId) -> bool {
        self.known_unit(id)
            .is_some_and(|known| known.visible || known.unit.team == self.team)
            || self
                .player(id)
                .is_some_and(|player| player.team == self.team)
            || self.ally_courier_last_seen(id).is_some()
            || self.base_thinker(id).is_some()
    }

    /// Where an allied courier was last seen and its collision bound: it leaves the view while it
    /// lies dead, yet the unit lives on and stands again, as an allied hero's does.
    pub fn ally_courier_last_seen(
        &self,
        id: EntityId,
    ) -> Option<(bota_proto::Vec2, bota_proto::Fixed)> {
        self.snapshot
            .as_ref()?
            .players
            .iter()
            .filter(|player| player.team == self.team)
            .find_map(|player| player.courier.filter(|&(courier, _, _)| courier == id))
            .map(|(_, pos, bound)| (pos, bound))
    }

    pub fn is_own_dead_courier(&self, slot: SlotId, id: EntityId) -> bool {
        self.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot.players.iter().any(|player| {
                player.team == self.team
                    && player.slot == slot
                    && player.courier.is_some_and(|(courier, _, _)| courier == id)
            })
        }) || self.known_unit(id).is_some_and(|known| {
            known.unit.kind == bota_proto::UnitKind::Courier
                && known.unit.team == self.team
                && known.unit.owner == Some(slot)
        })
    }

    /// Counts a call the reference rejects with a logged error, or one the seat cannot answer.
    /// `name` is `<API name>_<reason>`; unmeasured runs keep no statistics.
    pub fn decline(&self, name: &'static str) {
        if let Some(statistics) = &self.statistics {
            statistics
                .borrow_mut()
                .declined_api_calls
                .record(name.as_bytes());
        }
    }

    /// Last received own-hero body position survives respawn waits; foreign memory does not.
    pub fn position(&self, id: EntityId) -> Option<bota_proto::Vec2> {
        self.unit(id)
            .map(|unit| unit.pos)
            .or_else(|| {
                self.player(id)
                    .filter(|player| player.team == self.team)
                    .and_then(|player| player.last_seen.map(|(_, position)| position))
            })
            .or_else(|| self.ally_courier_last_seen(id).map(|(pos, _)| pos))
            .or_else(|| self.base_thinker(id).map(|(pos, _)| pos))
    }

    /// Position of a unit, gating out non-askable (FoW-hidden enemy) bodies in Workshop mode.
    pub fn askable_position(&self, id: EntityId) -> Option<bota_proto::Vec2> {
        if self.workshop_layout {
            self.askable(id).then(|| self.position(id)).flatten()
        } else {
            self.position(id)
        }
    }

    /// Resolves an observed value for a unit handle, returning `fallback` in Workshop mode or
    /// raising `"unit is no longer known"` in strict mode when absent.
    pub fn or_stale_unit<T>(
        &self,
        vm: &mut Vm,
        value: Option<T>,
        fallback: T,
    ) -> Result<T, LuaError> {
        match value {
            Some(value) => Ok(value),
            None if self.workshop_layout => Ok(fallback),
            None => Err(vm.error("unit is no longer known")),
        }
    }

    pub fn hero(&self, id: EntityId) -> Option<HeroId> {
        self.player(id)
            .map(|player| player.hero)
            .or_else(|| self.unit(id)?.hero)
    }

    pub fn ability_book(&self, id: EntityId) -> Option<&[AbilityView]> {
        self.player(id)
            .and_then(|player| player.kit.as_ref())
            .map(|kit| kit.abilities.as_slice())
            .or_else(|| self.unit(id).map(|unit| unit.abilities.as_slice()))
    }

    pub fn item(&self, id: EntityId, slot: ItemSlot) -> Option<ItemView> {
        Self::item_on(self.player(id), self.unit(id), slot, self.workshop_layout)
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

    pub fn id(&self, table: Value) -> Option<EntityId> {
        self.units
            .value(table)
            .or_else(|| self.unit_identities.value(table))
    }

    pub fn handle(&mut self, vm: &mut Vm, id: Option<EntityId>) -> Result<Value, LuaError> {
        let _timer = crate::statistics::HandleTimer::new(&self.statistics);
        let Some(id) = id else { return Ok(Value::Nil) };
        vm.charge_fuel(HANDLE_FUEL)?;
        if let Some(table) = self.units.table(id) {
            return Ok(Value::Table(table));
        }
        let tracked = self.holds_handle(id);
        crate::handles::recover_handle(
            vm,
            &mut self.units,
            &mut self.unit_identities,
            id,
            tracked,
            "unit handle limit exceeded",
            self.unit_methods.map_or(Value::Nil, Value::Table),
        )
    }

    pub fn tracked(&self, id: EntityId) -> bool {
        self.known_unit(id).is_some() || self.player(id).is_some()
    }

    /// Whether a script may keep a handle to the unit. A Workshop script's handle ends with the unit's place in
    /// its world (an enemy leaving sight, a creep dying), as Dota's does; any other script's lives while the
    /// unit is remembered.
    pub(crate) fn holds_handle(&self, id: EntityId) -> bool {
        if self.workshop_layout {
            self.askable(id)
        } else {
            self.tracked(id)
        }
    }

    /// Whether the script's table is a handle Dota would call invalid: one whose unit left its world. It names
    /// [`INVALID_UNIT`], so reads find nothing, and it never names a unit again.
    pub fn is_invalid_handle(&self, table: Value) -> bool {
        self.workshop_layout && self.unit_identities.value(table) == Some(INVALID_UNIT)
    }

    pub fn retire_handles(&mut self) -> Vec<TableId> {
        let mut units = std::mem::replace(&mut self.units, crate::handles::Pinned::new());
        let mut retired = units.retire(|id| self.holds_handle(id));
        self.units = units;
        if self.workshop_layout {
            for &table in &retired {
                self.unit_identities.invalidate(table, INVALID_UNIT);
            }
        }
        let mut abilities = std::mem::replace(&mut self.abilities, crate::handles::Pinned::new());
        let retired_abilities = abilities.retire(|identity| self.keeps_ability(identity));
        self.abilities = abilities;
        if self.workshop_layout {
            for &table in &retired_abilities {
                if let Some(identity) = self.ability_identities.value(Value::Table(table))
                    && !matches!(identity, super::api::abilities::Identity::GroundItem { .. })
                    && !self.holds_handle(identity.owner())
                {
                    self.ability_identities.invalidate(
                        table,
                        super::api::abilities::Identity::Placeholder {
                            unit: INVALID_UNIT,
                            at: u8::MAX,
                        },
                    );
                }
            }
        }
        retired.extend(retired_abilities);
        retired
    }

    fn keeps_ability(&self, identity: super::api::abilities::Identity) -> bool {
        match identity {
            super::api::abilities::Identity::GroundItem { id, item } => {
                self.snapshot.as_ref().is_some_and(|snapshot| {
                    snapshot
                        .loot
                        .binary_search_by_key(&id, |loot| loot.id)
                        .ok()
                        .is_some_and(|at| snapshot.loot[at].item == item)
                })
            }
            _ => {
                self.holds_handle(identity.owner()) && super::api::abilities::valid(self, identity)
            }
        }
    }

    pub(crate) fn request_debug_pause(&mut self, vm: &mut Vm) -> Result<(), LuaError> {
        let pause = bota_proto::Order::DebugPause;
        if self.snapshot.is_none() || self.orders.iter().any(|issued| issued.order == pause) {
            return Ok(());
        }
        if self.orders.len() + self.active_bot_index().map_or(0, |index| self.bots[index].actions.pending(None)) >= MAX_ORDERS {
            return Err(vm.error("order limit exceeded"));
        }
        self.orders.push(IssuedOrder::hero(pause));
        Ok(())
    }

    pub fn order(&mut self, vm: &mut Vm, order: IssuedOrder) -> Result<(), LuaError> {
        let Some(index) = self.active_bot_index() else {
            return Err(vm.error("action requires the active bot"));
        };
        if self.orders.len() + self.bots[index].actions.pending(None) >= MAX_ORDERS {
            return Err(vm.error("order limit exceeded"));
        }
        let source = order.unit.or_else(|| self.own_id());
        let replaces_action = !order.queue && self.breaks_once(source, order.order);
        let body = order
            .unit
            .map_or(Some(0), |unit| self.controller_body(unit));
        if order.queue
            && let Some(body) = body
            && self.bots[index].actions[body].needs_start()
        {
            self.flush_body_action(index, body, source);
        } else if replaces_action && let Some(body) = body {
            self.reset_body_continuations(index, body, true);
            let action = source
                .and_then(|source| self.unit(source))
                .and_then(|unit| {
                    bota_client_core::bot_actions::BotAction::ordinary(order.order, unit)
                });
            let tick = self.snapshot.as_ref().map_or(0, |snapshot| snapshot.tick);
            let controller = &mut self.bots[index].actions[body];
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

    fn flush_body_action(&mut self, index: usize, body: usize, source: Option<EntityId>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let controller = &mut self.bots[index].actions[body];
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

impl State {
    pub(crate) fn controller_body(&self, id: EntityId) -> Option<usize> {
        let index = self.active_bot_index()?;
        self.bots[index].actions.body(self.snapshot.as_ref()?, self.seats[index].slot, id)
    }

    pub(crate) fn driven_units(&self, slot: SlotId) -> Vec<EntityId> {
        match (self.seat_index(slot), &self.snapshot) {
            (Some(index), Some(snapshot)) => self.bots[index].actions.driven_units(snapshot, slot, self.workshop_layout),
            _ => Vec::new(),
        }
    }

    pub(crate) fn record_server_queued_action(
        &mut self,
        vm: &mut Vm,
        id: EntityId,
        action: bota_client_core::bot_actions::BotAction,
    ) -> Result<(), LuaError> {
        let body = self.controller_body_or_err(vm, id)?;
        let index = self.bot_index();
        let controller = &mut self.bots[index].actions[body];
        controller.bind(Some(id));
        controller
            .record_server_queued(action)
            .map_err(|_| vm.error("bot action queue limit exceeded"))
    }
    pub(crate) fn request_action(
        &mut self,
        vm: &mut Vm,
        id: EntityId,
        action: bota_client_core::bot_actions::BotAction,
        mode: bota_client_core::bot_actions::BotActionMode,
    ) -> Result<(), LuaError> {
        self.request_actions(vm, id, &[action], mode)
    }
    pub(crate) fn request_actions(
        &mut self,
        vm: &mut Vm,
        id: EntityId,
        actions: &[bota_client_core::bot_actions::BotAction],
        mode: bota_client_core::bot_actions::BotActionMode,
    ) -> Result<(), LuaError> {
        use bota_client_core::bot_actions::{BOT_ACTION_CAPACITY, BotActionMode};
        let units = self
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.units.len());
        // One roster lookup, a controller copy plus its possible shift/clear, and
        // one constant-time insertion per requested entry. The roster is not rescanned per slot.
        vm.charge_fuel(16 + units as u64 + 2 * BOT_ACTION_CAPACITY as u64 + actions.len() as u64)?;
        let body = self.controller_body_or_err(vm, id)?;
        if actions.len() > BOT_ACTION_CAPACITY {
            return Err(vm.error("bot action queue limit exceeded"));
        }
        let index = self.bot_index();
        let mut next = self.bots[index].actions[body];
        next.bind(Some(id));
        let mut changed = false;
        for (at, &action) in actions.iter().enumerate() {
            changed |= next
                .request(action, if at == 0 { mode } else { BotActionMode::Queue })
                .map_err(|_| vm.error("bot action queue limit exceeded"))?;
        }
        if !changed {
            return Ok(());
        }
        let pending = usize::from(next.needs_start()) + self.bots[index].actions.pending(Some(body));
        if self.orders.len() + pending > MAX_ORDERS {
            return Err(vm.error("order limit exceeded"));
        }
        self.bots[index].actions[body] = next;
        self.reset_body_continuations(index, body, mode != BotActionMode::Queue);
        Ok(())
    }
    pub(crate) fn clear_actions(
        &mut self,
        vm: &mut Vm,
        id: EntityId,
        stop: bool,
    ) -> Result<(), LuaError> {
        vm.charge_fuel(
            16 + bota_client_core::bot_actions::BOT_ACTION_CAPACITY as u64
                + self
                    .snapshot
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.units.len()) as u64,
        )?;
        let body = self.controller_body_or_err(vm, id)?;
        let index = self.bot_index();
        let mut next = self.bots[index].actions[body];
        next.bind(Some(id));
        let order = next.clear(stop);
        if self.orders.len() + usize::from(order.is_some()) + self.bots[index].actions.pending(Some(body))
            > MAX_ORDERS
        {
            return Err(vm.error("order limit exceeded"));
        }
        self.bots[index].actions[body] = next;
        self.reset_body_continuations(index, body, true);
        if let Some(order) = order {
            self.orders.push(IssuedOrder {
                unit: if body == 0 { None } else { Some(id) },
                order,
                queue: false,
            });
        }
        Ok(())
    }
    fn controller_body_or_err(&self, vm: &mut Vm, id: EntityId) -> Result<usize, LuaError> {
        self.controller_body(id).ok_or_else(|| {
            vm.error(
                "action requires the active bot, its visible living courier or another unit it drives",
            )
        })
    }
    fn reset_body_continuations(&mut self, index: usize, body: usize, clear_hero: bool) {
        match body {
            0 if clear_hero => {
                self.bots[index].pending_once = None;
                self.bots[index].native_laning = None;
            }
            1 => self.bots[index].native_courier = None,
            _ => {}
        }
    }
    pub(crate) fn flush_actions(&mut self, index: usize, observe: bool) {
        if let Some(snapshot) = &self.snapshot {
            self.bots[index].actions.flush(snapshot, self.seats[index].slot, observe, &mut self.orders);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support as support;

    #[test]
    fn offensive_power_uses_the_reproducible_decay_bits() {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let own = sessions[0].own_hero().expect("hero").id;
        let mut snapshot = Snapshot::capture(&sessions[0]).expect("snapshot");
        let unit = &mut snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id == own)
            .expect("hero")
            .unit;
        unit.attack_damage = 10;
        unit.attack_time = 1000;
        snapshot.tick = u32::from(snapshot.statics.metadata().tick_rate) * 4;
        snapshot.smooth_offensive_power(None);
        // Twelve samples of the fixed-point decay applied to 40 damage over four seconds.
        assert_eq!(
            snapshot
                .known_unit(own)
                .expect("hero")
                .offensive_power
                .to_bits(),
            0x403c_b3eb_ea77_962c
        );
    }

    #[test]
    fn the_opposing_snapshot_never_captures_private_inventory_or_gold() {
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let item = bota_core::item_by_key("item_branches").expect("item");
        let buy = sessions[0]
            .issue(IssuedOrder::hero(bota_proto::Order::Buy { item }))
            .expect("buy");
        let streams = local.step(&[&[buy], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
        let own = Snapshot::capture(&sessions[0]).expect("own snapshot");
        let enemy = Snapshot::capture(&sessions[1]).expect("opposing snapshot");
        let own_player = own
            .players
            .iter()
            .find(|player| player.slot == SlotId(0))
            .expect("own player");
        let hidden_player = enemy
            .players
            .iter()
            .find(|player| player.slot == SlotId(0))
            .expect("opposing player");
        assert!(own_player.gold.is_some());
        assert!(own_player.stash.is_some());
        assert_eq!(hidden_player.gold, None);
        assert_eq!(hidden_player.unit, None);
        assert!(hidden_player.stash.is_none());
        assert!(hidden_player.kit.is_none());
        assert!(
            !enemy
                .units
                .iter()
                .any(|known| known.unit.owner == Some(SlotId(0)))
        );
    }

    #[test]
    fn last_visible_motion_freezes_when_an_enemy_walks_into_fog() {
        use bota_proto::{Order, Target, UnitKind, Vec2};
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let home = bota_core::fountain_pos(sessions[0].map(), Team::Radiant);
        let middle = Vec2::from_ints(9216, 9216);
        let mut last_seen = None;
        let mut hidden_ticks = 0;
        for _ in 0..2000 {
            let radiant = sessions[0]
                .issue(IssuedOrder::hero(Order::Move {
                    target: Target::Pos(if last_seen.is_some() { home } else { middle }),
                }))
                .expect("radiant order");
            let dire = sessions[1]
                .issue(IssuedOrder::hero(Order::Move {
                    target: Target::Pos(middle),
                }))
                .expect("dire order");
            let streams = local.step(&[&[radiant], &[dire]]).expect("step");
            for (session, stream) in sessions.iter_mut().zip(streams) {
                support::fold(session, stream);
            }
            let snapshot = Snapshot::capture(&sessions[1]).expect("opposing snapshot");
            let Some(known) = snapshot.units.iter().find(|known| {
                known.unit.owner == Some(SlotId(0)) && known.unit.kind == UnitKind::Hero
            }) else {
                continue;
            };
            if known.visible {
                assert_eq!(known.last_visible, (snapshot.tick, known.unit.pos));
                last_seen = Some((known.last_visible, known.velocity));
            } else {
                assert_eq!(Some((known.last_visible, known.velocity)), last_seen);
                hidden_ticks += 1;
                if hidden_ticks == 10 {
                    break;
                }
            }
        }
        assert_eq!(
            hidden_ticks, 10,
            "the enemy was seen moving, then lost in fog"
        );
    }

    #[test]
    fn talent_capture_keeps_only_the_receiving_teams_talents() {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        for (index, slot) in [(0, SlotId(0)), (1, SlotId(1))] {
            let snapshot = Snapshot::capture(&sessions[index]).expect("snapshot");
            assert!(!snapshot.talents.is_empty());
            assert!(snapshot.talents.iter().all(|talents| talents.slot == slot));
        }
    }

    #[test]
    fn shop_capture_uses_only_the_announced_catalogue_and_received_stock() {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        for session in &sessions {
            let snapshot = Snapshot::capture(session).expect("snapshot");
            assert_eq!(snapshot.catalogue, session.statics().catalogue());
            assert_eq!(snapshot.stock, session.current().expect("view").stock);
        }
    }
}

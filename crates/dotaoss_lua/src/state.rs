use crate::engine::{LuaError, TableId, Value, Vm};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{AbilityView, EntityId, HeroId, ItemView, SlotId, Team, UnitView};

use crate::{BindingError, BotSeat};

pub(crate) const MAX_ORDERS: usize = dotaoss_proto::limits::MAX_ORDERS_PER_TICK;
#[cfg(test)]
pub(crate) use dotaoss_bot_sdk::memory::AttackFact;
pub(crate) use dotaoss_bot_sdk::memory::{
    KnownUnit, MAX_HANDLES, NEUTRAL_ENCHANTMENT_SLOT, PendingOnce, Player, Snapshot, UnitStatistics,
};

impl From<dotaoss_bot_sdk::memory::MemoryError> for BindingError {
    fn from(error: dotaoss_bot_sdk::memory::MemoryError) -> Self {
        Self::Configuration(error.0)
    }
}

/// At most one snapshot a team is done with, shared between its interpreter and whoever captures the next one,
/// which may be another thread. What a capture tells does not depend on whether one was there.
#[derive(Clone, Default)]
pub(crate) struct SpareSnapshot(std::sync::Arc<std::sync::Mutex<Option<Snapshot>>>);

impl SpareSnapshot {
    pub fn capture_team(
        &self,
        sessions: &[&dotaoss_bot_sdk::BotSession],
    ) -> Result<Snapshot, dotaoss_bot_sdk::memory::MemoryError> {
        let retired = self.0.lock().ok().and_then(|mut spare| spare.take());
        Snapshot::capture_team_reusing(sessions, retired)
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub fn capture_memory(
        &self,
        memory: &dotaoss_bot_sdk::TeamMemory,
        team: Team,
        ended: Option<dotaoss_client_sdk::SessionEnd>,
        refusals: &[dotaoss_bot_sdk::OrderRefusal],
    ) -> Result<Snapshot, dotaoss_bot_sdk::memory::MemoryError> {
        let retired = self.0.lock().ok().and_then(|mut spare| spare.take());
        Snapshot::capture_memory_reusing(memory, team, ended, refusals, retired)
    }

    pub fn keep(&self, retired: Option<Snapshot>) {
        if let Ok(mut spare) = self.0.lock() {
            *spare = retired;
        }
    }
}

/// Resolving a handle or a tracked unit is an indexed lookup: its price does not grow with the
/// handles pinned or the units tracked.
pub(crate) const HANDLE_FUEL: u64 = 1;
/// The unit a handle names once Dota would call it invalid. No view holds it: its ids count up from zero with generation zero.
pub(crate) const INVALID_UNIT: EntityId = EntityId::new(u32::MAX, u32::MAX);
/// Script-only handles for non-targetable base blocker bodies.
const BASE_THINKER_FIRST: u32 = 1 << 31;
// Covers two snapshots during replacement, handle storage, callback captures and bounded seat bookkeeping.
pub(crate) const HOST_STORAGE_BYTES: usize = 16 << 20;

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub(crate) use dotaoss_bot::HostCheckpoint;
pub(crate) use dotaoss_bot::{BotState, Lane, LaneDesires, TeamDesires};

pub use dotaoss_bot_sdk::draft::CmAction;

pub(crate) const MAX_CM_ACTIONS_PER_FRAME: usize = 8;

pub(crate) struct State {
    pub activity_profiles:
        std::sync::Arc<std::collections::BTreeMap<String, dotaoss_bot_sdk::ActivityProfile>>,
    pub planted_tree_ids: std::collections::BTreeMap<u32, dotaoss_proto::Vec2>,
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
    pub sight: Option<dotaoss_client_sdk::SightGround>,
    pub sight_prepared: bool,
    pub sight_cells: std::cell::RefCell<crate::cell_sight::CellSight>,
    /// What the team sees through on this tick, gathered at the first question about a cell.
    sight_eyes: std::cell::OnceCell<dotaoss_core::vision::SightViewers>,
    pub orders: Vec<IssuedOrder>,
    pub actions: Vec<dotaoss_proto::MatchAction>,
    pub chat: Vec<dotaoss_proto::Line>,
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
    pub purchases: Option<dotaoss_bot_sdk::shop::Plan>,
}

impl State {
    pub(crate) const fn base_thinker_id(index: u32) -> EntityId {
        EntityId::side(BASE_THINKER_FIRST + index)
    }

    pub(crate) fn base_thinker(
        &self,
        id: EntityId,
    ) -> Option<(dotaoss_proto::Vec2, dotaoss_proto::Fixed)> {
        if id.generation() != 0 || !self.workshop_layout {
            return None;
        }
        let index = id.index().checked_sub(BASE_THINKER_FIRST)?;
        self.snapshot.as_ref()?.base_thinkers().nth(index as usize)
    }
    pub fn new(team: Team, seats: &[BotSeat], keys: crate::engine::Keys) -> Self {
        let hasher = crate::handles::HandleBuildHasher::keyed(keys);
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
            sight_cells: std::cell::RefCell::default(),
            sight_eyes: std::cell::OnceCell::new(),
            orders: Vec::with_capacity(MAX_ORDERS),
            actions: Vec::new(),
            chat: Vec::new(),
            chat_callbacks: None,
            workshop_callbacks: None,
            workshop_paths: None,
            units: crate::handles::Pinned::new(hasher),
            unit_identities: crate::handles::Identities::new(hasher),
            unit_methods: None,
            vectors: None,
            host_purchase: None,
            ability_methods: None,
            ability_index: None,
            abilities: crate::handles::Pinned::new(hasher),
            ability_identities: crate::handles::Identities::new(hasher),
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
        dotaoss_client_sdk::SightGround::refresh_forest(
            &mut self.sight,
            &snapshot.statics,
            &snapshot.felled_trees,
            &snapshot.planted_trees,
        );
        self.sight_prepared = self.sight.is_some();
        self.sight_cells.get_mut().forget();
        self.sight_eyes.take();
    }

    /// Whether the team sees the cell that holds this point. A tick without questions pays nothing.
    pub(crate) fn sees_cell(&self, snapshot: &Snapshot, at: dotaoss_proto::Vec2) -> Option<bool> {
        if !self.sight_prepared {
            return None;
        }
        let ground = self.sight.as_ref()?;
        let eyes = || {
            self.sight_eyes.get_or_init(|| {
                let visible = snapshot.units.iter().filter(|known| known.visible);
                ground.viewers_among(visible.map(|known| &known.unit), self.team)
            })
        };
        Some(self.sight_cells.borrow_mut().answer(
            at,
            |middle| ground.seen_by(eyes(), middle),
            |seen| ground.lit_by(eyes(), seen),
        ))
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
                .get(usize::from(slot.index()))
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

    pub fn dead_ally_pos(&self, id: EntityId) -> Option<(&Player, dotaoss_proto::Vec2)> {
        let snapshot = self.snapshot.as_ref()?;
        let player = self
            .player(id)
            .filter(|player| player.team == self.team && player.respawn_left > 0)?;
        let pos = player.last_seen.map_or_else(
            || dotaoss_core::fountain_pos(snapshot.map, self.team),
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
    ) -> Option<(dotaoss_proto::Vec2, dotaoss_proto::Fixed)> {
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
            known.unit.kind == dotaoss_proto::UnitKind::Courier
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
    pub fn position(&self, id: EntityId) -> Option<dotaoss_proto::Vec2> {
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
    pub fn askable_position(&self, id: EntityId) -> Option<dotaoss_proto::Vec2> {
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
        self.snapshot.as_ref()?.ability_book(id)
    }
    pub fn item(&self, id: EntityId, slot: u8) -> Option<ItemView> {
        self.snapshot.as_ref()?.item(id, slot, self.workshop_layout)
    }
    pub fn item_on(
        player: Option<&Player>,
        unit: Option<&UnitView>,
        slot: u8,
        workshop: bool,
    ) -> Option<ItemView> {
        Snapshot::item_on(player, unit, slot, workshop)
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
        let mut units = self.units.take();
        let mut retired = units.retire(|id| self.holds_handle(id));
        self.units = units;
        if self.workshop_layout {
            for &table in &retired {
                self.unit_identities.invalidate(table, INVALID_UNIT);
            }
        }
        let mut abilities = self.abilities.take();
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

    pub(crate) fn request_debug_pause(&mut self, _vm: &mut Vm) -> Result<(), LuaError> {
        let pause = dotaoss_proto::MatchAction::DebugPause;
        if self.snapshot.is_none() || self.actions.contains(&pause) {
            return Ok(());
        }
        self.actions.push(pause);
        Ok(())
    }

    pub fn policy(&mut self, index: usize) -> dotaoss_bot::Seat<'_> {
        dotaoss_bot::Seat {
            snapshot: self.snapshot.as_ref(),
            bot: &mut self.bots[index],
            current_slot: self.current_slot,
            team: self.team,
            workshop_layout: self.workshop_layout,
            orders: &mut self.orders,
            team_desires: self.team_desires,
            assigned_lanes: self.assigned_lanes,
        }
    }

    pub fn order(&mut self, vm: &mut Vm, order: IssuedOrder) -> Result<(), LuaError> {
        let Some(index) = self.active_bot_index() else {
            return Err(vm.error("action requires the active bot"));
        };
        self.policy(index)
            .issue(order)
            .map_err(|message| vm.error(message))
    }
}

impl State {
    pub(crate) fn controller_body(&self, id: EntityId) -> Option<usize> {
        let index = self.active_bot_index()?;
        self.bots[index]
            .actions
            .body(self.snapshot.as_ref()?, self.seats[index].slot, id)
    }

    pub(crate) fn driven_units(&self, slot: SlotId) -> Vec<EntityId> {
        match (self.seat_index(slot), &self.snapshot) {
            (Some(index), Some(snapshot)) => {
                self.bots[index]
                    .actions
                    .driven_units(snapshot, slot, self.workshop_layout)
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn record_server_queued_action(
        &mut self,
        vm: &mut Vm,
        id: EntityId,
        action: dotaoss_bot_sdk::bot_actions::BotAction,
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
        action: dotaoss_bot_sdk::bot_actions::BotAction,
        mode: dotaoss_bot_sdk::bot_actions::BotActionMode,
    ) -> Result<(), LuaError> {
        self.request_actions(vm, id, &[action], mode)
    }
    pub(crate) fn request_actions(
        &mut self,
        vm: &mut Vm,
        id: EntityId,
        actions: &[dotaoss_bot_sdk::bot_actions::BotAction],
        mode: dotaoss_bot_sdk::bot_actions::BotActionMode,
    ) -> Result<(), LuaError> {
        use dotaoss_bot_sdk::bot_actions::{BOT_ACTION_CAPACITY, BotActionMode};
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
        let mut next = self.bots[index].actions[body].clone();
        next.bind(Some(id));
        let mut changed = false;
        for (at, action) in actions.iter().enumerate() {
            changed |= next
                .request(
                    action.clone(),
                    if at == 0 { mode } else { BotActionMode::Queue },
                )
                .map_err(|_| vm.error("bot action queue limit exceeded"))?;
        }
        if !changed {
            return Ok(());
        }
        let pending =
            usize::from(next.needs_start()) + self.bots[index].actions.pending(Some(body));
        if self.orders.len() + pending > MAX_ORDERS {
            return Err(vm.error("order limit exceeded"));
        }
        self.bots[index].actions[body] = next;
        self.bots[index].reset_body_continuations(body, mode != BotActionMode::Queue);
        Ok(())
    }
    pub(crate) fn clear_actions(
        &mut self,
        vm: &mut Vm,
        id: EntityId,
        stop: bool,
    ) -> Result<(), LuaError> {
        vm.charge_fuel(
            16 + dotaoss_bot_sdk::bot_actions::BOT_ACTION_CAPACITY as u64
                + self
                    .snapshot
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.units.len()) as u64,
        )?;
        let body = self.controller_body_or_err(vm, id)?;
        let index = self.bot_index();
        let mut next = self.bots[index].actions[body].clone();
        next.bind(Some(id));
        let order = next.clear(stop);
        if self.orders.len()
            + usize::from(order.is_some())
            + self.bots[index].actions.pending(Some(body))
            > MAX_ORDERS
        {
            return Err(vm.error("order limit exceeded"));
        }
        self.bots[index].actions[body] = next;
        self.bots[index].reset_body_continuations(body, true);
        if let Some(order) = order {
            self.orders.push(IssuedOrder::Unit {
                unit: if body == 0 { None } else { Some(id) },
                order,
                queue: dotaoss_proto::QueueMode::Now,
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
    pub(crate) fn flush_actions(&mut self, index: usize, observe: bool) {
        if let Some(snapshot) = &self.snapshot {
            self.bots[index].actions.flush(
                snapshot,
                self.seats[index].slot,
                observe,
                &mut self.orders,
            );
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
        unit.attack_time = dotaoss_proto::GameSpan::from_millis(1000);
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
        let item = dotaoss_core::item_by_key("item_branches").expect("item");
        let buy = crate::test_support::issue(
            &mut sessions[0],
            IssuedOrder::hero(dotaoss_proto::Order::Buy { item }),
        );
        let streams = local.step(&[&[buy], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
        let own = Snapshot::capture(&sessions[0]).expect("own snapshot");
        let enemy = Snapshot::capture(&sessions[1]).expect("opposing snapshot");
        let own_player = own
            .players
            .iter()
            .find(|player| player.slot == SlotId::of::<0>())
            .expect("own player");
        let hidden_player = enemy
            .players
            .iter()
            .find(|player| player.slot == SlotId::of::<0>())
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
                .any(|known| known.unit.owner == Some(SlotId::of::<0>()))
        );
    }

    #[test]
    fn last_visible_motion_freezes_when_an_enemy_walks_into_fog() {
        use dotaoss_proto::{NavTarget, Order, UnitKind, Vec2};
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let home = dotaoss_core::fountain_pos(sessions[0].map(), Team::Radiant);
        let middle = Vec2::from_ints(9216, 9216);
        let mut last_seen = None;
        let mut hidden_ticks = 0;
        for _ in 0..2000 {
            let radiant = crate::test_support::issue(
                &mut sessions[0],
                IssuedOrder::hero(Order::Move {
                    target: NavTarget::Pos(if last_seen.is_some() { home } else { middle }),
                }),
            );
            let dire = crate::test_support::issue(
                &mut sessions[1],
                IssuedOrder::hero(Order::Move {
                    target: NavTarget::Pos(middle),
                }),
            );
            let streams = local.step(&[&[radiant], &[dire]]).expect("step");
            for (session, stream) in sessions.iter_mut().zip(streams) {
                support::fold(session, stream);
            }
            let snapshot = Snapshot::capture(&sessions[1]).expect("opposing snapshot");
            let Some(known) = snapshot.units.iter().find(|known| {
                known.unit.owner == Some(SlotId::of::<0>()) && known.unit.kind == UnitKind::Hero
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
        for (index, slot) in [(0, SlotId::of::<0>()), (1, SlotId::of::<1>())] {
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

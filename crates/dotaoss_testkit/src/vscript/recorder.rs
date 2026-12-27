//! Zero-overhead opt-in scenario recorder (`DOTAOSS_EXPORT_VSCRIPT=<dir>`) for `dotaoss_testkit`.
//!
//! When `DOTAOSS_EXPORT_VSCRIPT` is unset, [`TestServer`] holds `None` for its recorder and incurs
//! zero allocations and zero behavioral changes. When set, every `dotaoss_scenarios` test automatically
//! exports `<test_name>.scenario.json` + `<test_name>.lua` (or `<test_name>.unsupported.json`
//! for non-VScript tests) on [`TestServer`] drop.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{
    AbilityId, AbilitySlot, AttackTarget, Cheat, EntityId, ItemId, ItemSlot, MapId, NavTarget,
    Order, PutTarget, RecordedOrder, RulePreset, RuneKind, Target, Team, Tick, TickRate, UnitView,
    Vec2,
};

use super::catalog::{
    ability_key, angle_to_deg, control_kind_to_ir, damage_kind_to_ir, demo_unit_to_ir, hero_key,
    is_toggle_item, item_key, status_flag_from_bit, talent_key, team_to_ir,
};
use super::compiler::{VscriptOptions, compile_to_vscript};
use super::ir::{
    AssertionIr, AssertionKind, AssertionOutcome, CheatOpIr, CheckpointIr, DamageKindIr,
    DotaBugRef, DotaOSSRunResult, HeroSetupIr, LearnedAbilityIr, NeutralItemIr, OrderIr, Pos2,
    ScenarioIr, StepIr, UnitSetupIr, UnsupportedReason, WaitEventIr,
};
use crate::{ARENA_WEST, SeatHandle, SeatSpec, neutral_tier_of};

static EXPORT_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

thread_local! {
    static TEST_SERVER_SEQ: RefCell<BTreeMap<String, usize>> = const { RefCell::new(BTreeMap::new()) };
}

/// Returns the configured export directory if `DOTAOSS_EXPORT_VSCRIPT` is set and non-empty.
#[must_use]
pub fn export_dir() -> Option<&'static Path> {
    EXPORT_DIR
        .get_or_init(|| {
            let raw = std::env::var_os("DOTAOSS_EXPORT_VSCRIPT")?;
            if raw.is_empty() {
                return None;
            }
            Some(PathBuf::from(raw))
        })
        .as_deref()
}

/// Compact `Copy` handle identifying a recorded actor inside `UnitSnap` / `PlayerSnap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ActorRecId {
    Seat(u8),
    Unit(u16),
    Rune(u16),
}

/// RAII guard suppressing observation recording during internal wait/staging loops.
pub(crate) struct SuppressGuard<'a> {
    depth: &'a Cell<u32>,
}

impl<'a> SuppressGuard<'a> {
    pub(crate) const fn new(depth: &'a Cell<u32>) -> Self {
        Self { depth }
    }
}

impl Drop for SuppressGuard<'_> {
    fn drop(&mut self) {
        self.depth.set(self.depth.get().saturating_sub(1));
    }
}

/// Per-`TestServer` recorder active only when `DOTAOSS_EXPORT_VSCRIPT` is set.
pub(crate) struct ScenarioRecorder {
    export_dir: PathBuf,
    scenario: ScenarioIr,
    tick_rate: TickRate,
    base_tick: Tick,
    last_tick: Tick,
    seat_actors: Vec<String>,
    unit_actors: Vec<(EntityId, String)>,
    rune_actors: Vec<(EntityId, String)>,
    next_unit_idx: u16,
    next_rune_idx: u16,
    next_assert_idx: u32,
    next_cp_idx: u32,
    seen_views: BTreeSet<(u32, String)>,
    seen_asserts: BTreeSet<(u32, String, String)>,
    damage_marks: BTreeMap<Tick, String>,
    last_try_step: Option<usize>,
    /// The tick each cheat-spawned unit appeared on.
    spawn_ticks: Vec<(EntityId, u32)>,
    /// Per-assertion value trace recorded during `DotaOSS` execution for `tools/oracle_diff.py`.
    dotaoss_trace: Vec<AssertionOutcome>,
    disabled: bool,
    pub(crate) suppress_depth: Cell<u32>,
}

impl ScenarioRecorder {
    #[cfg(test)]
    pub(crate) fn scenario_clone(&self) -> ScenarioIr {
        self.scenario.clone()
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal snapshot constructor mirroring ScenarioBuilder fields"
    )]
    pub(crate) fn new(
        export_dir: PathBuf,
        tick_rate: TickRate,
        seed: u64,
        map: MapId,
        preset: RulePreset,
        has_rule_edits: bool,
        recorded: bool,
        spectator: bool,
        all_vision: Option<bool>,
        disable_creeps: bool,
        wtf: Option<bool>,
        night: Option<bool>,
        has_ability_draft: bool,
        has_delays: bool,
        has_economy_or_spawn_mods: bool,
        seats: &[SeatSpec],
    ) -> Self {
        let test_name = current_test_name();
        let mut scenario = ScenarioIr::new(test_name.clone());
        scenario.source = Some(format!("dotaoss_scenarios::{test_name}"));
        scenario.setup.seed = seed;
        scenario.setup.all_vision = all_vision.unwrap_or(true);
        scenario.setup.disable_creeps = disable_creeps;
        scenario.setup.wtf = wtf.unwrap_or(false);
        scenario.setup.night = night;

        if recorded {
            scenario.unsupported = Some(UnsupportedReason::ReplayParity);
        } else if spectator {
            scenario.unsupported = Some(UnsupportedReason::FogOfWarOrSpectator);
        } else if has_ability_draft {
            scenario.unsupported = Some(UnsupportedReason::AbilityDraft);
        } else if has_rule_edits || preset != RulePreset::Default || tick_rate != TickRate::DOTA {
            scenario.unsupported = Some(UnsupportedReason::CustomMatchRules);
        } else if map != DOTA_ID {
            scenario.unsupported = Some(UnsupportedReason::CustomMap(format!("{map:?}")));
        } else if has_delays {
            scenario.unsupported = Some(UnsupportedReason::OrderDelay);
        } else if has_economy_or_spawn_mods {
            scenario.unsupported = Some(UnsupportedReason::EconomySchedule);
        }

        let mut seat_actors = Vec::with_capacity(seats.len());
        for (i, spec) in seats.iter().enumerate() {
            let side = match spec.team_value() {
                Team::Radiant => "rad",
                Team::Dire => "dire",
                _ => "unit",
            };
            let id = format!("{side}_{i}");
            seat_actors.push(id);
        }

        Self {
            export_dir,
            scenario,
            tick_rate,
            base_tick: Tick::ZERO,
            last_tick: Tick::ZERO,
            seat_actors,
            unit_actors: Vec::new(),
            rune_actors: Vec::new(),
            spawn_ticks: Vec::new(),
            last_try_step: None,
            next_unit_idx: 0,
            next_rune_idx: 0,
            next_assert_idx: 0,
            next_cp_idx: 0,
            seen_views: BTreeSet::new(),
            seen_asserts: BTreeSet::new(),
            damage_marks: BTreeMap::new(),
            dotaoss_trace: Vec::new(),
            disabled: false,
            suppress_depth: Cell::new(0),
        }
    }

    pub(crate) fn disable(&mut self) {
        self.disabled = true;
    }

    pub(crate) fn is_suppressed(&self) -> bool {
        self.disabled || self.suppress_depth.get() > 0
    }

    /// Notes a read the test made outside the `observe` API (once per kind of read).
    pub(crate) fn note_raw_read(&mut self, what: String) {
        if self.is_suppressed() || self.scenario.raw_reads.contains(&what) {
            return;
        }
        self.scenario.raw_reads.push(what);
    }

    pub(crate) fn mark_unsupported(&mut self, reason: UnsupportedReason) {
        if self.scenario.unsupported.is_none() {
            self.scenario.unsupported = Some(reason);
        }
    }

    /// Snapshots all seated heroes' final initial state right after `ScenarioBuilder::build_seats`
    /// finishes staging, so setup ops live cleanly in `SetupIr` and the timeline starts at tick 0.
    #[allow(
        clippy::too_many_arguments,
        reason = "internal setup finalizer receiving seat snapshots"
    )]
    pub(crate) fn finalize_setup(
        &mut self,
        current_tick: u32,
        seats: &[SeatSpec],
        views: &[Option<&UnitView>],
        has_shard: &[bool],
        has_scepter: &[bool],
        attr_bonus: &[u8],
        passive_all: bool,
        no_auto_attack_all: bool,
    ) {
        self.base_tick = Tick::new(current_tick);
        self.last_tick = Tick::new(current_tick);
        self.scenario.setup.heroes.clear();

        if let Some(first_pos) = views
            .iter()
            .flatten()
            .next()
            .map(|v| Pos2::from_vec2(v.pos))
        {
            self.scenario.setup.anchor = first_pos;
        } else {
            self.scenario.setup.anchor = Pos2::from_vec2(ARENA_WEST);
        }

        for (i, spec) in seats.iter().enumerate() {
            let id = self.seat_actors[i].clone();
            let Some(hkey) = hero_key(spec.hero_value()) else {
                self.mark_unsupported(UnsupportedReason::Other(format!(
                    "unknown hero {:?}",
                    spec.hero_value()
                )));
                continue;
            };
            let view = views.get(i).and_then(|v| *v);
            let pos = view
                .map(|v| Pos2::from_vec2(v.pos))
                .or_else(|| spec.pos_value().map(Pos2::from_vec2))
                .unwrap_or(self.scenario.setup.anchor);
            let mut h = HeroSetupIr::new(id, team_to_ir(spec.team_value()), hkey, pos);
            h.shard = has_shard.get(i).copied().unwrap_or(false);
            h.scepter = has_scepter.get(i).copied().unwrap_or(false);
            h.attribute_bonus = attr_bonus.get(i).copied().unwrap_or(0);
            h.held = spec.is_held() || passive_all;
            h.no_auto_attack = spec.is_no_auto_attack() || passive_all || no_auto_attack_all;
            h.disarmed = spec.is_disarmed();
            h.teleport_requires_halt = spec.teleport_requires_halt_value();
            h.talents = spec
                .talent_slots()
                .into_iter()
                .filter_map(|slot| talent_key(spec.hero_value(), slot).map(str::to_string))
                .collect();

            if let Some(v) = view {
                h.level = v.level.max(1);
                h.facing_deg = Some(angle_to_deg(v.facing));
                if v.hp < v.max_hp {
                    h.hp = Some(v.hp);
                }
                if v.mana < v.max_mana {
                    h.mana = Some(v.mana);
                }
                for ab in &v.abilities {
                    if let Some(lvl) = ab.level
                        && lvl > 0
                        && let Some(ak) = ability_key(ab.id)
                    {
                        h.abilities.push(LearnedAbilityIr {
                            ability_key: ak.to_string(),
                            level: lvl,
                        });
                    }
                }
                for slot in &v.items {
                    if let Some(it) = slot
                        && let Some(ik) = item_key(it.id)
                    {
                        h.items.push(ik.to_string());
                    }
                }
                if let Some(n) = v.neutral
                    && let Some(artifact) = n.artifact
                    && let Some(ak) = item_key(artifact)
                {
                    h.neutral_item = Some(NeutralItemIr {
                        tier: neutral_tier_of(artifact).unwrap_or(1),
                        artifact_key: ak.to_string(),
                        enchantment_key: n
                            .enchantment
                            .and_then(|e| item_key(e.item))
                            .map(str::to_string),
                        curio_boost: spec.has_neutral_curio(),
                    });
                }
            }
            self.scenario.setup.heroes.push(h);
        }
    }

    pub(crate) fn seat_name(&self, seat: usize) -> Option<&str> {
        self.seat_actors.get(seat).map(String::as_str)
    }

    pub(crate) fn actor_name(&self, id: ActorRecId) -> Option<String> {
        match id {
            ActorRecId::Seat(s) => self.seat_actors.get(usize::from(s)).cloned(),
            ActorRecId::Unit(idx) => Some(format!("unit_{idx}")),
            ActorRecId::Rune(idx) => Some(format!("rune_{idx}")),
        }
    }

    pub(crate) fn register_unit(&mut self, entity: EntityId) -> String {
        if let Some((_, existing)) = self.unit_actors.iter().find(|(e, _)| *e == entity) {
            return existing.clone();
        }
        let id = format!("unit_{}", self.next_unit_idx);
        self.next_unit_idx = self.next_unit_idx.saturating_add(1);
        self.unit_actors.push((entity, id.clone()));
        id
    }

    pub(crate) fn unit_rec_id(&self, entity: EntityId) -> Option<ActorRecId> {
        if let Some((_, name)) = self.unit_actors.iter().find(|(e, _)| *e == entity) {
            let idx = name.strip_prefix("unit_")?.parse::<u16>().ok()?;
            return Some(ActorRecId::Unit(idx));
        }
        let (_, name) = self.rune_actors.iter().find(|(e, _)| *e == entity)?;
        let idx = name.strip_prefix("rune_")?.parse::<u16>().ok()?;
        Some(ActorRecId::Rune(idx))
    }

    pub(crate) fn rune_name(&self, entity: EntityId) -> Option<&str> {
        self.rune_actors
            .iter()
            .find(|(e, _)| *e == entity)
            .map(|(_, name)| name.as_str())
    }

    pub(crate) fn record_spawn_rune(
        &mut self,
        current_tick: u32,
        entity: EntityId,
        kind: RuneKind,
        at: Vec2,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        self.sync_ticks(current_tick);
        let id = if let Some((_, existing)) = self.rune_actors.iter().find(|(e, _)| *e == entity) {
            existing.clone()
        } else {
            let name = format!("rune_{}", self.next_rune_idx);
            self.next_rune_idx = self.next_rune_idx.saturating_add(1);
            self.rune_actors.push((entity, name.clone()));
            name
        };
        let kind_key = rune_kind_key(kind).to_string();
        self.scenario.steps.push(StepIr::Cheat {
            op: CheatOpIr::SpawnRune {
                id,
                kind: kind_key,
                pos: Pos2::from_vec2(at),
            },
        });
    }

    pub(crate) fn record_bind_courier(
        &mut self,
        current_tick: u32,
        owner_seat: usize,
        entity: EntityId,
    ) {
        if self.is_suppressed()
            || self.scenario.unsupported.is_some()
            || self.unit_actors.iter().any(|(e, _)| *e == entity)
        {
            return;
        }
        let Some(owner) = self.seat_name(owner_seat).map(str::to_string) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "courier owner seat {owner_seat} has no actor"
            )));
            return;
        };
        self.sync_ticks(current_tick);
        let actor = self.register_unit(entity);
        self.scenario
            .steps
            .push(StepIr::BindCourier { actor, owner });
    }

    fn sync_ticks(&mut self, current_tick: u32) {
        let Some(elapsed) = Tick::new(current_tick).since(self.last_tick) else {
            return;
        };
        let delta = elapsed.count();
        if delta > 0 {
            if let Some(StepIr::AdvanceTicks { ticks }) = self.scenario.steps.last_mut() {
                *ticks = ticks.saturating_add(delta);
            } else {
                self.scenario
                    .steps
                    .push(StepIr::AdvanceTicks { ticks: delta });
            }
            self.last_tick = Tick::new(current_tick);
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal order hook receiving pre/post tick and actor resolution state"
    )]
    pub(crate) fn record_order(
        &mut self,
        tick_before: u32,
        tick_after: u32,
        actor_name: &str,
        actor_view: Option<&UnitView>,
        recorded: RecordedOrder,
        resolve_entity: &dyn Fn(EntityId) -> Option<String>,
        seat_hero: dotaoss_proto::HeroId,
        was_try: bool,
        rejected: bool,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        self.sync_ticks(tick_before);
        match recorded {
            RecordedOrder::Cheat { cheat, .. } => {
                self.record_cheat_inner(actor_name, actor_view, *cheat, resolve_entity);
                self.last_tick = Tick::new(tick_after);
            }
            RecordedOrder::Seat(other) => {
                self.mark_unsupported(UnsupportedReason::Other(format!(
                    "unsupported order {other:?}"
                )));
                self.last_tick = Tick::new(tick_after);
            }
            RecordedOrder::Unit { order: other, .. } => {
                if let Some(unit) = order_unit_target(other)
                    && self
                        .spawn_ticks
                        .iter()
                        .any(|&(spawned, tick)| spawned == unit && tick == tick_before)
                {
                    self.mark_unsupported(UnsupportedReason::Other(
                        "orders a unit on the tick a cheat spawned it: Dota lets an order target \
                         such a unit only from the next tick"
                            .to_string(),
                    ));
                    self.last_tick = Tick::new(tick_after);
                    return;
                }
                if matches!(other, Order::Buy { .. }) {
                    self.note_raw_read("VScript emulates purchases without a shop order".into());
                }
                if let Some(ir_order) = lower_order(actor_view, other, resolve_entity, seat_hero) {
                    // A tried order's outcome is an expectation only when the test asserts it
                    // (`TryOrder::expect_*`): DotaOSS's own answer is not Dota's rule.
                    let _ = rejected;
                    self.last_try_step = was_try.then_some(self.scenario.steps.len());
                    self.scenario.steps.push(StepIr::Order {
                        actor: actor_name.to_string(),
                        order: ir_order,
                        expect_rejected: None,
                    });
                    // Preserve the 1-tick execution step so immediate post-order reads wait for
                    // ExecuteOrderFromTable to dispatch in Dota 7.42a.
                    self.sync_ticks(tick_after);
                } else {
                    self.mark_unsupported(UnsupportedReason::Other(format!(
                        "unsupported order {other:?}"
                    )));
                    self.last_tick = Tick::new(tick_after);
                }
            }
        }
    }

    fn record_cheat_inner(
        &mut self,
        actor_name: &str,
        actor_view: Option<&UnitView>,
        cheat: Cheat,
        resolve_entity: &dyn Fn(EntityId) -> Option<String>,
    ) {
        let rate = self.tick_rate;
        let resolve_target_actor = |target: Target| -> Option<String> {
            match target {
                Target::None => Some(actor_name.to_string()),
                Target::Unit(id) => resolve_entity(id),
                _ => None,
            }
        };
        let op = match cheat {
            Cheat::SetVitals { target, vitals } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "SetVitals target".into(),
                    ));
                    return;
                };
                CheatOpIr::SetVitals {
                    actor: t,
                    hp: vitals.hp().map(dotaoss_proto::CheatHp::get),
                    mana: vitals.mana().map(dotaoss_proto::CheatMana::get),
                }
            }
            Cheat::SetPools { health, mana } => CheatOpIr::SetPools {
                actor: actor_name.to_string(),
                hp_pct: health.get(),
                mana_pct: mana.get(),
            },
            Cheat::SetFacing { target, toward } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "SetFacing target".into(),
                    ));
                    return;
                };
                CheatOpIr::SetFacing {
                    actor: t,
                    toward: Pos2::from_vec2(toward),
                }
            }
            Cheat::Teleport { at } => CheatOpIr::Teleport {
                actor: actor_name.to_string(),
                pos: Pos2::from_vec2(at),
            },
            Cheat::Dispel {
                target,
                strong,
                buffs,
            } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "Dispel target".into(),
                    ));
                    return;
                };
                CheatOpIr::Dispel {
                    actor: t,
                    strong,
                    buffs,
                }
            }
            Cheat::Hit {
                target,
                amount,
                kind,
                attributed,
            } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "Hit target".into(),
                    ));
                    return;
                };
                CheatOpIr::Hit {
                    attacker: Some(actor_name.to_string()),
                    target: t,
                    amount: amount.get(),
                    kind: damage_kind_to_ir(kind),
                    attributed,
                }
            }
            Cheat::Damage {
                target,
                amount,
                kind,
            } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "Damage target".into(),
                    ));
                    return;
                };
                CheatOpIr::Hit {
                    attacker: None,
                    target: t,
                    amount: u32::from(amount.get()),
                    kind: damage_kind_to_ir(kind),
                    attributed: false,
                }
            }
            Cheat::Refresh => CheatOpIr::RefreshAll,
            Cheat::RefreshHero { what } => CheatOpIr::ResetCooldowns {
                actor: actor_name.to_string(),
                spells: what.spells(),
                restore_vitals: what.health(),
            },
            Cheat::Control {
                target,
                control,
                ticks,
            } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "Control target".into(),
                    ));
                    return;
                };
                CheatOpIr::ApplyControl {
                    caster: Some(actor_name.to_string()),
                    target: t,
                    control: control_kind_to_ir(control),
                    duration_secs: ticks_to_secs(ticks.count(), rate),
                }
            }
            Cheat::Stun { target, ticks } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "Stun target".into(),
                    ));
                    return;
                };
                CheatOpIr::ApplyControl {
                    caster: Some(actor_name.to_string()),
                    target: t,
                    control: super::ir::ControlKindIr::Stun,
                    duration_secs: ticks_to_secs(ticks.count(), rate),
                }
            }
            Cheat::SpellImmunity { target, ticks } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "SpellImmunity target".into(),
                    ));
                    return;
                };
                CheatOpIr::ApplySpellImmunity {
                    caster: Some(actor_name.to_string()),
                    target: t,
                    duration_secs: ticks_to_secs(ticks.count(), rate),
                }
            }
            Cheat::Item { item } => {
                let Some(ik) = item_key(item) else {
                    self.mark_unsupported(UnsupportedReason::Other(format!(
                        "unknown item in Cheat::Item: {item:?}"
                    )));
                    return;
                };
                CheatOpIr::GrantItem {
                    actor: actor_name.to_string(),
                    item_key: ik.to_string(),
                }
            }
            Cheat::ToggleUpgrade { scepter } => CheatOpIr::GrantUpgrade {
                actor: actor_name.to_string(),
                scepter,
            },
            Cheat::Levels { count } => CheatOpIr::LevelUp {
                actor: actor_name.to_string(),
                levels: count,
            },
            Cheat::LearnAbility { slot } => {
                let Some(ak) = actor_view
                    .and_then(|v| v.abilities.get(usize::from(slot)))
                    .and_then(|ab| ability_key(ab.id))
                else {
                    self.mark_unsupported(UnsupportedReason::Other(format!(
                        "unmapped ability slot {slot:?} in Cheat::LearnAbility"
                    )));
                    return;
                };
                CheatOpIr::LearnAbilityCheat {
                    actor: actor_name.to_string(),
                    ability_key: ak.to_string(),
                }
            }
            Cheat::MaxAbilities => CheatOpIr::MaxAbilities {
                actor: actor_name.to_string(),
            },
            Cheat::Suicide => CheatOpIr::Suicide {
                actor: actor_name.to_string(),
            },
            Cheat::Respawn => CheatOpIr::Respawn {
                actor: actor_name.to_string(),
            },
            Cheat::Invulnerable { on } => CheatOpIr::Invulnerable {
                actor: actor_name.to_string(),
                on,
            },
            Cheat::Destroy { target } => {
                let Some(t) = resolve_target_actor(target) else {
                    self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(
                        "Destroy target".into(),
                    ));
                    return;
                };
                CheatOpIr::DestroyUnit { actor: t }
            }
            Cheat::PlantTree { at } => CheatOpIr::PlantTree {
                pos: Pos2::from_vec2(at),
                duration_secs: 20.0,
            },
            Cheat::TimeOfDay { night } => CheatOpIr::TimeOfDay { night },
            Cheat::Gold { amount } => CheatOpIr::Gold {
                actor: actor_name.to_string(),
                amount: amount.get(),
                reliable: false,
            },
            Cheat::ReliableGold { amount } => CheatOpIr::Gold {
                actor: actor_name.to_string(),
                amount: amount.get(),
                reliable: true,
            },
            Cheat::CreepSpawning { on } => CheatOpIr::CreepSpawning { on },
            Cheat::AllVision { on } => CheatOpIr::AllVision { on },
            Cheat::Wtf { on } => CheatOpIr::Wtf { on },
            Cheat::Experience { amount } => CheatOpIr::AddExperience {
                actor: actor_name.to_string(),
                amount: amount.get(),
            },
            // Recorded via record_spawn_unit with the newly spawned entity handle.
            Cheat::SpawnUnit { .. } => return,
            Cheat::StartGame
            | Cheat::ApplyModifier { .. }
            | Cheat::ClearModifiers { .. }
            | Cheat::LevelBots { .. }
            | Cheat::CreateHero { .. }
            | Cheat::SpawnCreeps
            | Cheat::SpawnNeutrals
            | Cheat::KillCreeps { .. }
            | Cheat::ResetHero
            | Cheat::CreateCreeps { .. }
            | Cheat::SpawnRune { .. }
            | Cheat::ResetBuyback
            | Cheat::RemoveHero
            | Cheat::UnlearnAbilities
            | Cheat::Restore { .. }
            | Cheat::Madstone { .. }
            | Cheat::SetGameTime { .. }
            | Cheat::DemoTowers { .. }
            | Cheat::DemoSwapTeam
            | Cheat::DemoDummy
            | Cheat::DemoChangeHero { .. }
            | Cheat::DemoCreeps { .. }
            | Cheat::DemoRune { .. }
            | Cheat::DemoSpawnUnit { .. }
            | Cheat::DemoRegen { .. }
            | Cheat::DemoXp { .. }
            | Cheat::EquipNeutral { .. } => {
                self.mark_unsupported(UnsupportedReason::DemoOnlyCheat(format!("{cheat:?}")));
                return;
            }
        };
        self.scenario.steps.push(StepIr::Cheat { op });
    }

    pub(crate) fn record_spawn_unit(
        &mut self,
        current_tick: u32,
        entity: EntityId,
        team: Team,
        demo: dotaoss_proto::DemoUnit,
        at: Vec2,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(unit_kind) = demo_unit_to_ir(demo) else {
            self.mark_unsupported(UnsupportedReason::DemoOnlyCheat(format!("{demo:?}")));
            return;
        };
        self.sync_ticks(current_tick);
        let id = self.register_unit(entity);
        self.spawn_ticks.push((entity, current_tick));
        let spec = UnitSetupIr {
            id,
            team: team_to_ir(team),
            unit: unit_kind,
            pos: Pos2::from_vec2(at),
            hp: None,
            mana: None,
        };
        if self.scenario.steps.is_empty() && Tick::new(current_tick) == self.base_tick {
            self.scenario.setup.units.push(spec);
        } else {
            self.scenario.steps.push(StepIr::Cheat {
                op: CheatOpIr::SpawnUnit { unit: spec },
            });
        }
    }

    /// Records the binding of `owner`'s `ordinal`-th live summon `unit_key` from `ability_key`.
    pub(crate) fn record_bind_summon(
        &mut self,
        current_tick: u32,
        owner_seat: usize,
        entity: EntityId,
        ability_key: &str,
        unit_key: &str,
        ordinal: u8,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(owner) = self.seat_name(owner_seat).map(str::to_string) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "summon owner seat {owner_seat} has no actor"
            )));
            return;
        };
        self.sync_ticks(current_tick);
        let actor = self.register_unit(entity);
        self.scenario.steps.push(StepIr::BindSummon {
            actor,
            owner,
            ability_key: ability_key.to_string(),
            unit_key: unit_key.to_string(),
            ordinal,
        });
    }

    /// Records the binding of `owner`'s `ordinal`-th live illusion (by entity id) as an actor.
    pub(crate) fn record_bind_illusion(
        &mut self,
        current_tick: u32,
        owner_seat: usize,
        entity: EntityId,
        ordinal: u8,
    ) {
        if self.is_suppressed()
            || self.scenario.unsupported.is_some()
            || self.unit_actors.iter().any(|(e, _)| *e == entity)
        {
            return;
        }
        let Some(owner) = self.seat_name(owner_seat).map(str::to_string) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "illusion owner seat {owner_seat} has no actor"
            )));
            return;
        };
        self.sync_ticks(current_tick);
        let actor = self.register_unit(entity);
        self.scenario.steps.push(StepIr::BindIllusion {
            actor,
            owner,
            ordinal,
        });
    }

    /// The step of the order the last `try_*` call recorded, taken once.
    pub(crate) fn take_last_try_step(&mut self) -> Option<usize> {
        self.last_try_step.take()
    }

    /// Exports the outcome a test asserted for the tried order recorded at `step`.
    pub(crate) fn expect_order_rejected(&mut self, step: usize, rejected: bool) {
        if let Some(StepIr::Order {
            expect_rejected, ..
        }) = self.scenario.steps.get_mut(step)
        {
            *expect_rejected = Some(rejected);
        }
    }

    pub(crate) fn record_damage_mark(&mut self, current_tick: u32) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        if self.damage_marks.contains_key(&Tick::new(current_tick)) {
            return;
        }
        self.sync_ticks(current_tick);
        let label = format!("dmg_w{}", self.damage_marks.len());
        self.damage_marks
            .insert(Tick::new(current_tick), label.clone());
        self.scenario.steps.push(StepIr::Cheat {
            op: CheatOpIr::MarkDamageWindow { label },
        });
    }

    fn ensure_checkpoint(&mut self, current_tick: u32) -> &mut CheckpointIr {
        self.sync_ticks(current_tick);
        if !matches!(self.scenario.steps.last(), Some(StepIr::Checkpoint(_))) {
            let label = format!("cp_{}", self.next_cp_idx);
            self.next_cp_idx = self.next_cp_idx.saturating_add(1);
            let mut capture_actors = self.seat_actors.clone();
            for (_, u) in &self.unit_actors {
                capture_actors.push(u.clone());
            }
            self.scenario.steps.push(StepIr::Checkpoint(CheckpointIr {
                label,
                capture_actors,
                assertions: Vec::new(),
            }));
        }
        match self.scenario.steps.last_mut() {
            Some(StepIr::Checkpoint(cp)) => cp,
            _ => unreachable!(),
        }
    }

    pub(crate) fn set_expected_dota_bug(&mut self, bug: DotaBugRef) {
        self.scenario.expected_dota_bug = Some(bug);
    }

    pub(crate) fn damage_window_for(&self, mark_tick: Tick) -> Option<String> {
        self.damage_marks.get(&mark_tick).cloned()
    }

    /// Ensures a checkpoint exists at `current_tick` and returns its label (used by
    /// `Observed::sub` to bind `(hp_before - hp_after)` to a named HP snapshot).
    pub(crate) fn snapshot_checkpoint_label(&mut self, current_tick: u32) -> Option<String> {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return None;
        }
        Some(self.ensure_checkpoint(current_tick).label.clone())
    }

    /// Records a causal event-driven wait (`StepIr::WaitUntil`) replacing raw tick counts from
    /// `dotaoss_testkit`'s `until_*` / `wait_*` helpers.
    pub(crate) fn record_causal_wait(
        &mut self,
        tick_before: u32,
        tick_after: u32,
        event: WaitEventIr,
        max_ticks: u32,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        self.sync_ticks(tick_before);
        self.scenario.steps.push(StepIr::WaitUntil {
            event,
            max_ticks: max_ticks.max(1),
        });
        self.last_tick = Tick::new(tick_after);
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal assertion recorder capturing IR kind and DotaOSS value trace"
    )]
    pub(crate) fn record_explicit_assertion(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        property: String,
        kind: AssertionKind,
        expected_dota_bug: Option<DotaBugRef>,
        derivation: Option<&str>,
        passed: bool,
        actual: String,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "explicit assertion actor {actor_id:?} ({property})"
            )));
            return;
        };
        let id = format!("a_{}", self.next_assert_idx);
        self.next_assert_idx = self.next_assert_idx.saturating_add(1);
        let expected_str = format_expected_kind(&kind, derivation);
        let rel_tick = Tick::new(current_tick)
            .since(self.base_tick)
            .map_or(0, |d| d.count());
        let cp = self.ensure_checkpoint(current_tick);
        let cp_label = cp.label.clone();
        cp.assertions.push(AssertionIr {
            id: id.clone(),
            actor: actor.clone(),
            kind,
            derivation: derivation.map(str::to_owned),
            expected_dota_bug,
        });
        self.dotaoss_trace.push(AssertionOutcome {
            id,
            checkpoint: cp_label,
            actor,
            property,
            passed,
            expected: expected_str,
            actual,
            tick: rel_tick,
        });
    }

    fn push_assertion(
        &mut self,
        current_tick: u32,
        actor: String,
        dedup_tag: String,
        kind: AssertionKind,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        if !self
            .seen_asserts
            .insert((current_tick, actor.clone(), dedup_tag))
        {
            return;
        }
        let id = format!("a_{}", self.next_assert_idx);
        self.next_assert_idx = self.next_assert_idx.saturating_add(1);
        let cp = self.ensure_checkpoint(current_tick);
        cp.assertions.push(AssertionIr {
            id,
            actor,
            kind,
            derivation: None,
            expected_dota_bug: None,
        });
    }

    /// Records core observable properties when a test inspects a unit snapshot.
    pub(crate) fn record_unit_view_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        view: &UnitView,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "unit view actor {actor_id:?}"
            )));
            return;
        };
        if !self.seen_views.insert((current_tick, actor.clone())) {
            return;
        }
        self.push_assertion(
            current_tick,
            actor.clone(),
            "alive".into(),
            AssertionKind::Alive { expected: true },
        );
        self.push_assertion(
            current_tick,
            actor.clone(),
            "hp".into(),
            AssertionKind::HpEq { expected: view.hp },
        );
        if view.max_mana > 0 {
            self.push_assertion(
                current_tick,
                actor.clone(),
                "mana".into(),
                AssertionKind::ManaEq {
                    expected: view.mana,
                },
            );
        }
        self.push_assertion(
            current_tick,
            actor.clone(),
            "pos".into(),
            AssertionKind::PosEq { expected: view.pos },
        );
        self.push_assertion(
            current_tick,
            actor.clone(),
            "armor".into(),
            AssertionKind::ArmorEq {
                expected: view.armor,
            },
        );
        self.push_assertion(
            current_tick,
            actor,
            "move_speed".into(),
            AssertionKind::MoveSpeedEq {
                expected: view.move_speed,
            },
        );
    }

    pub(crate) fn record_alive_check(&mut self, current_tick: u32, seat: SeatHandle, alive: bool) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(actor) = self.seat_name(seat.index()).map(str::to_string) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "alive check seat {}",
                seat.index()
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            "alive".into(),
            AssertionKind::Alive { expected: alive },
        );
    }

    pub(crate) fn record_status_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        flag_bit: u32,
        actual: bool,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(flag) = status_flag_from_bit(flag_bit) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "unsupported status flag bit 0x{flag_bit:x}"
            )));
            return;
        };
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "status read actor {actor_id:?}"
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            format!("status:{flag:?}"),
            AssertionKind::StatusFlag {
                flag,
                expected: actual,
            },
        );
    }

    pub(crate) fn record_ability_cd_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        ability: AbilityId,
        expected: std::time::Duration,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(ak) = ability_key(ability) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "unknown ability in cooldown read: {ability:?}"
            )));
            return;
        };
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "ability cooldown actor {actor_id:?}"
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            format!("ab_cd:{ak}"),
            AssertionKind::AbilityCooldownEq {
                ability_key: ak.to_string(),
                expected,
            },
        );
    }

    pub(crate) fn record_ability_charges_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        ability: AbilityId,
        charges: u8,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(ak) = ability_key(ability) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "unknown ability in charges read: {ability:?}"
            )));
            return;
        };
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "ability charges actor {actor_id:?}"
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            format!("ab_charges:{ak}"),
            AssertionKind::AbilityChargesEq {
                ability_key: ak.to_string(),
                expected: charges,
            },
        );
    }

    pub(crate) fn record_ability_level_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        ability: AbilityId,
        level: u8,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(ak) = ability_key(ability) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "unknown ability in level read: {ability:?}"
            )));
            return;
        };
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "ability level actor {actor_id:?}"
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            format!("ab_lvl:{ak}"),
            AssertionKind::AbilityLevelEq {
                ability_key: ak.to_string(),
                expected: level,
            },
        );
    }

    pub(crate) fn record_item_cd_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        item: ItemId,
        expected: std::time::Duration,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(ik) = item_key(item) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "unknown item in cooldown read: {item:?}"
            )));
            return;
        };
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "item cooldown actor {actor_id:?}"
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            format!("it_cd:{ik}"),
            AssertionKind::ItemCooldownEq {
                item_key: ik.to_string(),
                expected,
            },
        );
    }

    pub(crate) fn record_item_charges_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        item: ItemId,
        charges: u8,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(ik) = item_key(item) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "unknown item in charges read: {item:?}"
            )));
            return;
        };
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "item charges actor {actor_id:?}"
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            format!("it_charges:{ik}"),
            AssertionKind::ItemChargesEq {
                item_key: ik.to_string(),
                expected: charges,
            },
        );
    }

    pub(crate) fn record_has_item_read(
        &mut self,
        current_tick: u32,
        actor_id: ActorRecId,
        item: ItemId,
        has: bool,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let Some(ik) = item_key(item) else {
            self.mark_unsupported(UnsupportedReason::Other(format!(
                "unknown item in has_item read: {item:?}"
            )));
            return;
        };
        let Some(actor) = self.actor_name(actor_id) else {
            self.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                "has_item actor {actor_id:?}"
            )));
            return;
        };
        self.push_assertion(
            current_tick,
            actor,
            format!("has_item:{ik}"),
            AssertionKind::HasItem {
                item_key: ik.to_string(),
                expected: has,
            },
        );
    }

    pub(crate) fn record_damage_total_read(
        &mut self,
        current_tick: u32,
        mark_tick: Option<Tick>,
        actor: String,
        damage_kind: Option<DamageKindIr>,
        inflictor: Option<String>,
        total: i32,
    ) {
        if self.is_suppressed() || self.scenario.unsupported.is_some() {
            return;
        }
        let window = mark_tick.and_then(|t| self.damage_marks.get(&t).cloned());
        self.push_assertion(
            current_tick,
            actor,
            format!("dmg:{window:?}:{damage_kind:?}:{inflictor:?}"),
            AssertionKind::DamageTakenEq {
                window,
                damage_kind,
                inflictor,
                expected: total,
            },
        );
    }

    pub(crate) fn export_on_drop(&mut self) {
        let export_on_fail = std::env::var_os("DOTAOSS_EXPORT_VSCRIPT_ON_FAIL")
            .is_some_and(|v| !v.is_empty() && v != "0");
        let panicking = std::thread::panicking();
        if self.disabled || (panicking && !export_on_fail) {
            return;
        }
        if self.scenario.unsupported.is_none()
            && self.scenario.steps.is_empty()
            && self.scenario.setup.heroes.is_empty()
        {
            return;
        }
        if fs::create_dir_all(&self.export_dir).is_err() {
            return;
        }
        self.scenario.truncated = panicking;
        if self.scenario.unsupported.is_none()
            && self.scenario.expected_dota_bug.is_some()
            && self.scenario.assertion_count() == 0
        {
            self.scenario.unsupported = Some(UnsupportedReason::Other(
                "bug assertion relies on non-VScript queries (trees, heals, or economy)".into(),
            ));
        }
        let stem = sanitize_filename(&self.scenario.name);
        if self.scenario.unsupported.is_some() {
            let path = self.export_dir.join(format!("{stem}.unsupported.json"));
            if let Ok(json) = serde_json::to_string_pretty(&self.scenario)
                && let Err(err) = write_atomic(&path, json.as_bytes())
            {
                eprintln!("dotaoss_testkit: failed to write {}: {err}", path.display());
            }
            return;
        }

        // Write ScenarioIr JSON, DotaOSS per-assertion value trace, and compiled VScript Lua
        // atomically (temp file + rename) so truncated exports cannot be observed on disk.
        let json_path = self.export_dir.join(format!("{stem}.scenario.json"));
        if let Ok(json) = serde_json::to_string_pretty(&self.scenario)
            && let Err(err) = write_atomic(&json_path, json.as_bytes())
        {
            eprintln!(
                "dotaoss_testkit: failed to write {}: {err}",
                json_path.display()
            );
        }
        let trace = DotaOSSRunResult {
            scenario: self.scenario.name.clone(),
            passed: !panicking && self.dotaoss_trace.iter().all(|a| a.passed),
            total_ticks: self
                .last_tick
                .since(self.base_tick)
                .map_or(0, |d| d.count()),
            assertions: self.dotaoss_trace.clone(),
            captures: Vec::new(),
        };
        let trace_path = self.export_dir.join(format!("{stem}.dotaoss.json"));
        if let Ok(trace_json) = serde_json::to_string_pretty(&trace)
            && let Err(err) = write_atomic(&trace_path, trace_json.as_bytes())
        {
            eprintln!(
                "dotaoss_testkit: failed to write {}: {err}",
                trace_path.display()
            );
        }
        match compile_to_vscript(&self.scenario, &VscriptOptions::default()) {
            Ok(lua) => {
                let lua_path = self.export_dir.join(format!("{stem}.lua"));
                match write_atomic(&lua_path, lua.as_bytes()) {
                    Ok(()) => {
                        // A supported re-export supersedes this scenario's earlier marker.
                        let marker = self.export_dir.join(format!("{stem}.unsupported.json"));
                        if let Err(err) = fs::remove_file(&marker)
                            && err.kind() != std::io::ErrorKind::NotFound
                        {
                            eprintln!(
                                "dotaoss_testkit: failed to remove stale {}: {err}",
                                marker.display()
                            );
                        }
                    }
                    Err(err) => {
                        eprintln!(
                            "dotaoss_testkit: failed to write {}: {err}",
                            lua_path.display()
                        );
                    }
                }
            }
            Err(err) => {
                self.scenario.unsupported = Some(UnsupportedReason::Other(err.to_string()));
                let path = self.export_dir.join(format!("{stem}.unsupported.json"));
                if let Ok(json) = serde_json::to_string_pretty(&self.scenario)
                    && let Err(write_err) = write_atomic(&path, json.as_bytes())
                {
                    eprintln!(
                        "dotaoss_testkit: failed to write {}: {write_err}",
                        path.display()
                    );
                }
            }
        }
    }
}

/// The unit an order targets, if any.
fn order_unit_target(order: Order) -> Option<EntityId> {
    match order {
        Order::Attack {
            target: AttackTarget::Unit(id),
        }
        | Order::Cast {
            target: Target::Unit(id) | Target::VectorUnit { unit: id, .. },
            ..
        }
        | Order::Use {
            target: Target::Unit(id),
            ..
        }
        | Order::Put {
            target: PutTarget::Unit(id),
            ..
        } => Some(id),
        _ => None,
    }
}

fn lower_order(
    actor_view: Option<&UnitView>,
    order: Order,
    resolve_entity: &dyn Fn(EntityId) -> Option<String>,
    seat_hero: dotaoss_proto::HeroId,
) -> Option<OrderIr> {
    let ability_at = |slot: AbilitySlot| -> Option<String> {
        let ab = actor_view?.abilities.get(usize::from(slot.index()))?;
        ability_key(ab.id).map(str::to_string)
    };
    let item_at = |slot: ItemSlot| -> Option<String> {
        let v = actor_view?;
        let it = if slot == ItemSlot::TOWN_PORTAL {
            v.town_portal.as_ref()?
        } else if slot == ItemSlot::NEUTRAL {
            return item_key(v.neutral?.artifact?).map(str::to_string);
        } else {
            v.items.get(usize::from(slot.index()))?.as_ref()?
        };
        item_key(it.id).map(str::to_string)
    };

    match order {
        Order::Move { target } => match target {
            NavTarget::None => Some(OrderIr::Stop),
            NavTarget::Pos(p) => Some(OrderIr::MoveTo {
                pos: Pos2::from_vec2(p),
            }),
            NavTarget::Unit(_) => None,
        },
        Order::Attack { target } => match target {
            AttackTarget::None => Some(OrderIr::Hold),
            AttackTarget::Unit(id) => Some(OrderIr::AttackUnit {
                target: resolve_entity(id)?,
            }),
            AttackTarget::Pos(p) => Some(OrderIr::AttackMove {
                pos: Pos2::from_vec2(p),
            }),
        },
        Order::Cast { slot, target } => {
            let ak = ability_at(slot)?;
            let is_toggle = actor_view
                .and_then(|v| v.abilities.get(usize::from(slot.index())))
                .and_then(|ab| dotaoss_core::ability_def(ab.id))
                .is_some_and(|d| d.behavior.has(dotaoss_core::Behavior::TOGGLE));
            match target {
                Target::None if is_toggle => Some(OrderIr::ToggleAbility { ability_key: ak }),
                Target::None => Some(OrderIr::CastNoTarget { ability_key: ak }),
                Target::Unit(id) => Some(OrderIr::CastTarget {
                    ability_key: if ak == "courier_transfer_items" {
                        "courier_transfer_items_to_other_player".to_string()
                    } else {
                        ak
                    },
                    target: resolve_entity(id)?,
                }),
                Target::Pos(p) => Some(OrderIr::CastPoint {
                    ability_key: ak,
                    pos: Pos2::from_vec2(p),
                }),
                Target::Vector { start, end } => Some(OrderIr::CastVector {
                    ability_key: ak,
                    start: Pos2::from_vec2(start),
                    end: Pos2::from_vec2(end),
                }),
                Target::VectorUnit { unit, end } => Some(OrderIr::CastVectorUnit {
                    ability_key: ak,
                    target: resolve_entity(unit)?,
                    end: Pos2::from_vec2(end),
                }),
            }
        }
        Order::Use { slot, target } => {
            let ik = item_at(slot)?;
            let is_toggle = is_toggle_item(&ik);
            match target {
                Target::None if is_toggle => Some(OrderIr::ToggleItem { item_key: ik }),
                Target::None => Some(OrderIr::UseItemNoTarget { item_key: ik }),
                Target::Unit(id) => Some(OrderIr::UseItemTarget {
                    item_key: ik,
                    target: resolve_entity(id)?,
                }),
                Target::Pos(p) => Some(OrderIr::UseItemPoint {
                    item_key: ik,
                    pos: Pos2::from_vec2(p),
                }),
                Target::Vector { .. } | Target::VectorUnit { .. } => None,
            }
        }
        Order::Learn { slot } => Some(OrderIr::LearnAbility {
            ability_key: ability_at(slot)?,
        }),
        Order::LearnTalent { talent } => Some(OrderIr::LearnTalent {
            talent_key: talent_key(seat_hero, talent)?.to_string(),
        }),
        Order::Buy { item } => Some(OrderIr::BuyItem {
            item_key: item_key(item)?.to_string(),
        }),
        Order::Sell { slot } => Some(OrderIr::SellItem {
            item_key: item_at(slot)?,
        }),
        Order::Put {
            slot,
            target: PutTarget::Pos(p),
        } => Some(OrderIr::DropItem {
            item_key: item_at(slot)?,
            pos: Pos2::from_vec2(p),
        }),
        Order::Put {
            slot,
            target: PutTarget::Unit(id),
        } => Some(OrderIr::GiveItem {
            item_key: item_at(slot)?,
            target: resolve_entity(id)?,
        }),
        Order::Put {
            target: PutTarget::None,
            ..
        } => None,
        Order::Take { target } => {
            let target_name = resolve_entity(target.entity())?;
            if target_name.starts_with("rune_") {
                Some(OrderIr::PickupRune { rune: target_name })
            } else {
                None
            }
        }
        Order::Swap { from, to } => Some(OrderIr::SwapItems {
            from_slot: from.index(),
            to_slot: to.index(),
        }),
        Order::ToggleAuto { slot } => Some(OrderIr::ToggleAuto {
            ability_key: ability_at(slot)?,
        }),
        Order::LearnAttributeBonus
        | Order::SwitchWard { .. }
        | Order::MoveDirection { .. }
        | Order::Disassemble { .. }
        | Order::SetCombineLock { .. }
        | Order::CraftNeutral { .. }
        | Order::ConsumeEdda { .. }
        | Order::Patrol { .. }
        | Order::ChooseUpgrade { .. } => None,
    }
}

#[allow(clippy::float_arithmetic, reason = "converting tick count to seconds")]
fn ticks_to_secs(ticks: u32, rate: TickRate) -> f64 {
    f64::from(ticks) / f64::from(rate.per_second())
}

fn current_test_name() -> String {
    let base = std::thread::current()
        .name()
        .unwrap_or("unnamed_scenario")
        .to_string();
    TEST_SERVER_SEQ.with(|cell| {
        let mut map = cell.borrow_mut();
        let entry = map.entry(base.clone()).or_insert(0);
        *entry += 1;
        if *entry == 1 {
            base
        } else {
            format!("{base}__{}", *entry)
        }
    })
}

fn sanitize_filename(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "scenario".to_string()
    } else {
        out
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let pid = std::process::id();
    let tid = format!("{:?}", std::thread::current().id());
    let clean_tid: String = tid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let tmp = path.with_file_name(format!(
        ".{}.{pid}.{clean_tid}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("export")
    ));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn format_expected_kind(kind: &AssertionKind, derivation: Option<&str>) -> String {
    let base = match kind {
        AssertionKind::HpEq { expected }
        | AssertionKind::HpDeltaEq { expected, .. }
        | AssertionKind::ManaEq { expected }
        | AssertionKind::AttackDamageEq { expected }
        | AssertionKind::DamageTakenEq { expected, .. }
        | AssertionKind::XpEq { expected }
        | AssertionKind::XpDeltaEq { expected, .. } => expected.to_string(),
        AssertionKind::HpBeatRange { exact, min, max }
        | AssertionKind::HpDeltaBeatRange {
            exact, min, max, ..
        }
        | AssertionKind::DamageTakenBeatRange {
            exact, min, max, ..
        } => format!("{exact} (live [{min}, {max}])"),
        AssertionKind::HpRange { min, max }
        | AssertionKind::HpDeltaRange { min, max, .. }
        | AssertionKind::DamageTakenRange { min, max, .. }
        | AssertionKind::ManaRange { min, max }
        | AssertionKind::MaxHpRange { min, max }
        | AssertionKind::MaxManaRange { min, max }
        | AssertionKind::AttackDamageRange { min, max }
        | AssertionKind::XpRange { min, max }
        | AssertionKind::XpDeltaRange { min, max, .. } => format!("[{min}, {max}]"),
        AssertionKind::Alive { expected }
        | AssertionKind::StatusFlag { expected, .. }
        | AssertionKind::HasEffect { expected, .. }
        | AssertionKind::HasItem { expected, .. }
        | AssertionKind::OrderRejected { expected }
        | AssertionKind::AbilityOn { expected, .. }
        | AssertionKind::RuneExists { expected }
        | AssertionKind::VisibleTo { expected, .. } => expected.to_string(),
        AssertionKind::AbilityChargesEq { expected, .. }
        | AssertionKind::AbilityLevelEq { expected, .. }
        | AssertionKind::ItemChargesEq { expected, .. } => expected.to_string(),
        AssertionKind::AbilityCooldownEq { expected, .. }
        | AssertionKind::AbilityCooldownEq10Hz { expected, .. }
        | AssertionKind::ItemCooldownEq { expected, .. }
        | AssertionKind::ItemCooldownEq10Hz { expected, .. }
        | AssertionKind::CooldownReadyElapsedEq { expected, .. } => {
            format!("{:.4}", expected.as_secs_f64())
        }
        AssertionKind::AbilityCooldownRange { min, max, .. }
        | AssertionKind::AbilityCooldownRange10Hz { min, max, .. }
        | AssertionKind::ItemCooldownRange { min, max, .. }
        | AssertionKind::ItemCooldownRange10Hz { min, max, .. }
        | AssertionKind::CooldownReadyElapsedRange { min, max, .. } => {
            format!("[{:.4}, {:.4}]", min.as_secs_f64(), max.as_secs_f64())
        }
        AssertionKind::ArmorEq { expected }
        | AssertionKind::MoveSpeedEq { expected }
        | AssertionKind::HealthFractionEq { expected } => expected.shortest_decimal().to_string(),
        AssertionKind::ArmorRange { min, max }
        | AssertionKind::MoveSpeedRange { min, max }
        | AssertionKind::HealthFractionRange { min, max } => {
            format!("[{}, {}]", min.shortest_decimal(), max.shortest_decimal())
        }
        AssertionKind::PosEq { expected } => format!("{expected:?}"),
        AssertionKind::PosWithin { center, radius } => {
            format!("within {} of {center:?}", radius.shortest_decimal())
        }
        AssertionKind::PositionOutside { center, radius } => {
            format!("outside {} of {center:?}", radius.shortest_decimal())
        }
    };
    match derivation {
        Some(source) => format!("{base} from {source}"),
        None => base,
    }
}

pub(crate) fn rune_kind_key(kind: RuneKind) -> &'static str {
    match kind {
        RuneKind::Water => "water",
        RuneKind::Bounty => "bounty",
        RuneKind::Haste => "haste",
        RuneKind::AmplifyDamage => "amplify_damage",
        RuneKind::Arcane => "arcane",
        RuneKind::Regeneration => "regeneration",
        RuneKind::Illusion => "illusion",
        RuneKind::Invisibility => "invisibility",
        RuneKind::Shield => "shield",
    }
}

pub(crate) fn rune_kind_from_key(key: &str) -> Option<RuneKind> {
    match key {
        "water" => Some(RuneKind::Water),
        "bounty" => Some(RuneKind::Bounty),
        "haste" => Some(RuneKind::Haste),
        "amplify_damage" => Some(RuneKind::AmplifyDamage),
        "arcane" => Some(RuneKind::Arcane),
        "regeneration" => Some(RuneKind::Regeneration),
        "illusion" => Some(RuneKind::Illusion),
        "invisibility" => Some(RuneKind::Invisibility),
        "shield" => Some(RuneKind::Shield),
        _ => None,
    }
}

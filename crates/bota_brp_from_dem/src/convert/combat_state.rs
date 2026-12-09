//! Stateful per-match trackers for combat aggro, melee attack launches, unit lifecycle
//! and position discontinuities, hero death recaps, recent cast points, and priority
//! event batch clamping.

use std::cmp::Reverse;
use std::collections::{BTreeSet, VecDeque};

use bota_core::rules;
use bota_proto::limits::MAX_EVENTS_PER_BATCH;
use bota_proto::{
    AbilityId, AggroView, Angle, DamageKind, DeathRecap, EntityId, EventKind, HeroId, Inflictor,
    ItemId, MAX_RECAP_ENTRIES, MAX_RECAP_ROWS, Order, RECAP_WINDOW_TICKS, RecapAttacker,
    RecapEntry, RecapKiller, RecapRow, RelocationCause, SceneAudience, SeenBy, SlotId, SlotOrder,
    SwingView, Target, Team, UnitActionPhase, UnitKind, UnitView, Vec2, WorldView,
};
use dotadem::CombatLogEntry;
use dotadem::combat_log::CombatLogNames;
use dotadem::kinds::combat_log;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::catalogue::catalogue;

const AGGRO_STALE_TICKS: u32 = 90;
const CAST_POINT_STALE_TICKS: u32 = 60;
const MAX_LEDGER_BLOWS: usize = 4_096;

#[derive(Clone, Copy)]
struct AggroMemory {
    target: EntityId,
    engaged: bool,
    aggressive: bool,
    chasing: bool,
    updated_tick: u32,
}

/// Reconstructs `WorldView::aggro` from tower targets, attack orders, attack launches,
/// and physical attack hits while respecting every `bota_client_core` aggro invariant.
#[derive(Default)]
pub(super) struct AggroTracker {
    by_unit: FxHashMap<EntityId, AggroMemory>,
}

impl AggroTracker {
    pub(super) fn observe_orders(&mut self, tick: u32, view: &WorldView, orders: &[SlotOrder]) {
        for slot_order in orders {
            let actor = slot_order
                .unit
                .or_else(|| view.player(slot_order.slot).and_then(|p| p.unit));
            let Some(actor_id) = actor else {
                continue;
            };
            match slot_order.order {
                Order::Attack {
                    target: Target::Unit(target),
                } if target != actor_id => {
                    let engaged = self
                        .by_unit
                        .get(&actor_id)
                        .is_some_and(|prev| prev.target == target && prev.engaged);
                    self.by_unit.insert(
                        actor_id,
                        AggroMemory {
                            target,
                            engaged,
                            aggressive: true,
                            chasing: true,
                            updated_tick: tick,
                        },
                    );
                }
                Order::Move { .. }
                | Order::MoveDirection { .. }
                | Order::Attack {
                    target: Target::None,
                } => {
                    self.by_unit.remove(&actor_id);
                }
                _ => {}
            }
        }
    }

    pub(super) fn observe_events(&mut self, tick: u32, events: &[EventKind]) {
        for ev in events {
            match *ev {
                EventKind::AttackLaunched {
                    attacker,
                    target: Some(target),
                } if target != attacker => {
                    self.by_unit.insert(
                        attacker,
                        AggroMemory {
                            target,
                            engaged: true,
                            aggressive: false,
                            chasing: false,
                            updated_tick: tick,
                        },
                    );
                }
                EventKind::Damaged {
                    source: Some(source),
                    target,
                    inflictor: None,
                    kind: DamageKind::Physical,
                    ..
                } if target != source => {
                    self.by_unit.insert(
                        source,
                        AggroMemory {
                            target,
                            engaged: true,
                            aggressive: false,
                            chasing: false,
                            updated_tick: tick,
                        },
                    );
                }
                _ => {}
            }
        }
    }

    pub(super) fn target_of(&self, unit: EntityId) -> Option<EntityId> {
        self.by_unit.get(&unit).map(|m| m.target)
    }

    /// Builds a sorted, validated `Vec<AggroView>` for `view`.
    pub(super) fn project(
        &mut self,
        tick: u32,
        view: &WorldView,
        tower_targets: &FxHashMap<EntityId, EntityId>,
    ) -> Vec<AggroView> {
        let target_visible = |id: EntityId| {
            view.unit(id).is_some() || view.loot.binary_search_by_key(&id, |l| l.id).is_ok()
        };

        for (&tower, &target) in tower_targets {
            if tower != target && target_visible(target) {
                self.by_unit.insert(
                    tower,
                    AggroMemory {
                        target,
                        engaged: true,
                        aggressive: false,
                        chasing: false,
                        updated_tick: tick,
                    },
                );
            }
        }

        // Remove stale entries and entries whose attacker or target left the view.
        self.by_unit.retain(|&unit_id, mem| {
            if let Some(&live_tower_tgt) = tower_targets.get(&unit_id) {
                return mem.target == live_tower_tgt && target_visible(mem.target);
            }
            let Some(unit) = view.unit(unit_id) else {
                return false;
            };
            if unit.kind == UnitKind::Tower {
                return false;
            }
            if !target_visible(mem.target) {
                return false;
            }
            let in_attack = unit.action_phase.is_some_and(|p| {
                matches!(
                    p.phase,
                    UnitActionPhase::AttackWindup | UnitActionPhase::AttackBackswing
                )
            });
            in_attack || tick.saturating_sub(mem.updated_tick) <= AGGRO_STALE_TICKS
        });

        let mut out = Vec::with_capacity(self.by_unit.len());
        for (&unit_id, mem) in &self.by_unit {
            let Some(unit) = view.unit(unit_id) else {
                continue;
            };
            if !target_visible(mem.target) {
                continue;
            }
            let swing = unit
                .action_phase
                .filter(|p| p.phase == UnitActionPhase::AttackWindup)
                .map(|phase| {
                    let point = u64::from(unit.attack_point)
                        .saturating_mul(u64::from(rules::TICKS_PER_SECOND));
                    let strike_bound = (point.div_ceil(1000) + 1).min(u64::from(u32::MAX)) as u32;
                    let strike_in = strike_bound
                        .saturating_sub(phase.elapsed)
                        .clamp(1, strike_bound.max(1));
                    SwingView {
                        target: mem.target,
                        strike_in,
                    }
                });
            let engaged = mem.engaged || swing.is_some();
            out.push(AggroView {
                unit: unit_id,
                target: Some(mem.target),
                swing,
                returning: false,
                held_for: Some(0),
                draw_wait: Some(0),
                engaged,
                aggressive: mem.aggressive,
                chasing: mem.chasing && !engaged,
            });
        }
        out.sort_unstable_by_key(|a| a.unit);
        out.dedup_by_key(|a| a.unit);
        out.truncate(view.units.len());
        out
    }
}

/// Emits `EventKind::AttackLaunched` for melee (and non-projectile) attacks by tracking
/// per-unit increments of Source 2's `m_flLastAttackTime`.
#[derive(Default)]
pub(super) struct MeleeAttackTracker {
    prev_last_attack: FxHashMap<EntityId, f32>,
}

impl MeleeAttackTracker {
    #[allow(
        clippy::float_arithmetic,
        reason = "detecting Source 2 m_flLastAttackTime increments"
    )]
    pub(super) fn detect(
        &mut self,
        view: &WorldView,
        current_last_attack: &FxHashMap<EntityId, f32>,
        aggro: &AggroTracker,
        events: &mut Vec<EventKind>,
    ) {
        let already_launched: FxHashSet<EntityId> = events
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::AttackLaunched { attacker, .. } => Some(attacker),
                _ => None,
            })
            .collect();
        let mut phys_hits: FxHashMap<EntityId, EntityId> = FxHashMap::default();
        for ev in events.iter() {
            if let EventKind::Damaged {
                source: Some(source),
                target,
                inflictor: None,
                kind: DamageKind::Physical,
                ..
            } = *ev
            {
                phys_hits.entry(source).or_insert(target);
            }
        }

        let mut new_events = Vec::new();
        for (&eid, &lat) in current_last_attack {
            let prev = self.prev_last_attack.insert(eid, lat);
            let advanced = match prev {
                Some(old) => lat > old + 0.01,
                None => false,
            };
            if !advanced || already_launched.contains(&eid) {
                continue;
            }
            let Some(unit) = view.unit(eid) else {
                continue;
            };
            let target = phys_hits
                .get(&eid)
                .copied()
                .filter(|&id| view.unit(id).is_some())
                .or_else(|| aggro.target_of(eid).filter(|&id| view.unit(id).is_some()))
                .or_else(|| nearest_melee_target(view, unit));
            new_events.push(EventKind::AttackLaunched {
                attacker: eid,
                target,
            });
        }
        self.prev_last_attack
            .retain(|eid, _| current_last_attack.contains_key(eid));
        events.extend(new_events);
    }
}

fn nearest_melee_target(view: &WorldView, attacker: &UnitView) -> Option<EntityId> {
    let reach = i64::from((attacker.attack_range.raw >> 16).saturating_add(200));
    let reach_sq = reach.saturating_mul(reach);
    let mut best: Option<(i64, EntityId)> = None;
    for other in &view.units {
        if other.id == attacker.id || other.hp <= 0 || other.team == attacker.team {
            continue;
        }
        let dx = i64::from((other.pos.x.raw - attacker.pos.x.raw) >> 16);
        let dy = i64::from((other.pos.y.raw - attacker.pos.y.raw) >> 16);
        let d2 = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
        if d2 <= reach_sq && best.is_none_or(|(bd, _)| d2 < bd) {
            best = Some((d2, other.id));
        }
    }
    best.map(|(_, id)| id)
}

#[derive(Clone, Copy)]
struct PrevUnit {
    pos: Vec2,
    facing: Angle,
    seen_by: SeenBy,
    kind: UnitKind,
}

/// Emits `PositionDiscontinuity`, `UnitSpawned`, `UnitRespawned`, and `UnitDeathPose`
/// events from consecutive snapshots and combat events.
#[derive(Default)]
pub(super) struct LifecycleAndJumpTracker {
    initialized: bool,
    prev_units: FxHashMap<EntityId, PrevUnit>,
    dead_heroes: FxHashSet<EntityId>,
}

impl LifecycleAndJumpTracker {
    #[allow(
        clippy::float_arithmetic,
        reason = "computing unit displacement distance across tick delta for jump detection"
    )]
    pub(super) fn step(&mut self, view: &WorldView, dt_secs: f64, events: &mut Vec<EventKind>) {
        let mut next_units: FxHashMap<EntityId, PrevUnit> =
            FxHashMap::with_capacity_and_hasher(view.units.len(), Default::default());
        for u in &view.units {
            next_units.insert(
                u.id,
                PrevUnit {
                    pos: u.pos,
                    facing: u.facing,
                    seen_by: u.seen_by.unwrap_or(SeenBy {
                        radiant: true,
                        dire: true,
                    }),
                    kind: u.kind,
                },
            );
        }

        // Record dead seated heroes so their subsequent return emits `UnitRespawned`.
        let mut currently_dead_heroes: FxHashSet<EntityId> = FxHashSet::default();
        for player in &view.players {
            if player.respawn_left > 0
                && let Some(uid) = player.unit
            {
                currently_dead_heroes.insert(uid);
            }
        }

        if !self.initialized {
            self.initialized = true;
            self.prev_units = next_units;
            self.dead_heroes.extend(currently_dead_heroes);
            return;
        }

        let explicit_causes = collect_relocation_causes(view, events);
        let mut emitted = Vec::new();
        let jump_threshold = (2500.0 * dt_secs.max(0.033)).max(350.0);

        // 1. Jumps, spawns, and respawns for live units.
        for unit in &view.units {
            let visible = unit.seen_by.unwrap_or(SeenBy {
                radiant: true,
                dire: true,
            });
            if let Some(prev) = self.prev_units.get(&unit.id) {
                let dx = f64::from(unit.pos.x.raw - prev.pos.x.raw) / 65536.0;
                let dy = f64::from(unit.pos.y.raw - prev.pos.y.raw) / 65536.0;
                let dist = dx.hypot(dy);
                if let Some(&(cause, inflictor)) = explicit_causes.get(&unit.id) {
                    if dist >= 100.0 {
                        emitted.push(EventKind::PositionDiscontinuity {
                            entity: unit.id,
                            from: Some(prev.pos),
                            to: Some(unit.pos),
                            cause,
                            inflictor,
                        });
                    }
                } else if dist > jump_threshold {
                    let cause = if dist > 2000.0 {
                        RelocationCause::Teleport
                    } else {
                        RelocationCause::Forced
                    };
                    emitted.push(EventKind::PositionDiscontinuity {
                        entity: unit.id,
                        from: Some(prev.pos),
                        to: Some(unit.pos),
                        cause,
                        inflictor: None,
                    });
                }
            } else if self.dead_heroes.remove(&unit.id) {
                emitted.push(EventKind::UnitRespawned {
                    unit: unit.id,
                    at: unit.pos,
                    facing: unit.facing,
                    audience: Some(SceneAudience {
                        event: visible,
                        ..SceneAudience::default()
                    }),
                });
            } else {
                // Newly spawned unit (respecting illusion privacy matching `bota_server`).
                let event_seen = if unit.is_illusion {
                    SeenBy {
                        radiant: unit.team == Team::Radiant,
                        dire: unit.team == Team::Dire,
                    }
                } else {
                    visible
                };
                let source_unit = unit
                    .summoned_by
                    .and(unit.owner)
                    .and_then(|slot| view.player(slot))
                    .and_then(|p| p.unit)
                    .filter(|&id| id != unit.id);
                let source_seen = source_unit
                    .and_then(|id| view.unit(id))
                    .and_then(|u| u.seen_by)
                    .unwrap_or_default();
                emitted.push(EventKind::UnitSpawned {
                    unit: unit.id,
                    kind: unit.kind,
                    hero: unit.hero,
                    source: source_unit.map(Box::new),
                    inflictor: unit.summoned_by,
                    at: unit.pos,
                    facing: unit.facing,
                    audience: Some(SceneAudience {
                        event: event_seen,
                        source: source_seen,
                        ..SceneAudience::default()
                    }),
                });
            }
        }

        // 2. Deaths (UnitDeathPose) for units that disappeared from `view.units`.
        let died_ids: BTreeSet<EntityId> = events
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::Died { unit, .. } | EventKind::StructureDestroyed { unit, .. } => {
                    Some(unit)
                }
                _ => None,
            })
            .collect();
        for (&eid, &prev) in &self.prev_units {
            if next_units.contains_key(&eid) {
                continue;
            }
            let is_dead = currently_dead_heroes.contains(&eid)
                || died_ids.contains(&eid)
                || prev.kind != UnitKind::Hero;
            if is_dead {
                emitted.push(EventKind::UnitDeathPose {
                    unit: eid,
                    at: prev.pos,
                    facing: prev.facing,
                    audience: Some(SceneAudience {
                        event: prev.seen_by,
                        ..SceneAudience::default()
                    }),
                });
            }
        }

        self.dead_heroes.extend(currently_dead_heroes);
        self.prev_units = next_units;
        events.extend(emitted);
    }
}

fn collect_relocation_causes(
    view: &WorldView,
    events: &[EventKind],
) -> FxHashMap<EntityId, (RelocationCause, Option<Inflictor>)> {
    let mut map = FxHashMap::default();
    for ev in events {
        match *ev {
            EventKind::Teleported { slot, .. } => {
                if let Some(uid) = view.player(slot).and_then(|p| p.unit) {
                    map.insert(
                        uid,
                        (
                            RelocationCause::Teleport,
                            Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
                        ),
                    );
                }
            }
            EventKind::GateWarped {
                unit: Some(uid), ..
            } => {
                map.insert(uid, (RelocationCause::Teleport, None));
            }
            EventKind::ItemUsed {
                caster: Some(uid),
                item,
                ..
            } if matches!(
                item,
                ItemId::BLINK_DAGGER
                    | ItemId::OVERWHELMING_BLINK
                    | ItemId::ARCANE_BLINK
                    | ItemId::SWIFT_BLINK
            ) =>
            {
                map.insert(uid, (RelocationCause::Blink, Some(Inflictor::Item(item))));
            }
            EventKind::AbilityCast {
                caster, ability, ..
            } => {
                let cause = match ability {
                    AbilityId::ANTIMAGE_BLINK
                    | AbilityId::QOP_BLINK
                    | AbilityId::PHANTOM_STRIKE
                    | AbilityId::BLINK_STRIKE
                    | AbilityId::TIME_LAPSE
                    | AbilityId::REALITY
                    | AbilityId::ASTRAL_STEP => Some(RelocationCause::Blink),
                    AbilityId::TELEPORTATION
                    | AbilityId::WISP_RELOCATE
                    | AbilityId::DARK_PORTAL => Some(RelocationCause::Teleport),
                    AbilityId::NETHER_SWAP => Some(RelocationCause::Swap),
                    _ => None,
                };
                if let Some(c) = cause {
                    map.insert(caster, (c, Some(Inflictor::Ability(ability))));
                }
            }
            _ => {}
        }
    }
    map
}

#[derive(Clone, Copy)]
struct LedgerBlow {
    tick: u32,
    attacker: RecapAttacker,
    inflictor: Option<Inflictor>,
    kind: DamageKind,
    amount: i32,
}

#[derive(Default)]
struct SeatDamageLedger {
    blows: VecDeque<LedgerBlow>,
    frozen_recap: Option<DeathRecap>,
}

impl SeatDamageLedger {
    fn record(&mut self, blow: LedgerBlow) {
        while self
            .blows
            .front()
            .is_some_and(|old| blow.tick.saturating_sub(old.tick) > RECAP_WINDOW_TICKS)
        {
            self.blows.pop_front();
        }
        if self.blows.len() == MAX_LEDGER_BLOWS {
            self.blows.pop_front();
        }
        self.blows.push_back(blow);
    }

    fn build_recap(&self, fell_at: u32, killer: RecapKiller) -> DeathRecap {
        let mut recap = DeathRecap {
            fell_at,
            killer,
            rows: Vec::new(),
            physical: 0,
            magical: 0,
            pure: 0,
            total: 0,
        };
        let mut sources: Vec<(RecapAttacker, i32, i32, Vec<RecapEntry>)> = Vec::new();
        for blow in self
            .blows
            .iter()
            .filter(|b| fell_at.saturating_sub(b.tick) <= RECAP_WINDOW_TICKS)
        {
            match blow.kind {
                DamageKind::Physical => recap.physical = recap.physical.saturating_add(blow.amount),
                DamageKind::Magical => recap.magical = recap.magical.saturating_add(blow.amount),
                DamageKind::Pure => recap.pure = recap.pure.saturating_add(blow.amount),
            }
            recap.total = recap.total.saturating_add(blow.amount);

            let idx = match sources.iter().position(|(a, _, _, _)| *a == blow.attacker) {
                Some(i) => i,
                None => {
                    sources.push((blow.attacker, 0, 0, Vec::new()));
                    sources.len() - 1
                }
            };
            let (_, total, attack, entries) = &mut sources[idx];
            *total = total.saturating_add(blow.amount);
            match blow.inflictor {
                Some(src @ (Inflictor::Ability(_) | Inflictor::Item(_))) => {
                    if let Some(entry) = entries.iter_mut().find(|e| e.source == src) {
                        entry.damage = entry.damage.saturating_add(blow.amount);
                    } else {
                        entries.push(RecapEntry {
                            source: src,
                            damage: blow.amount,
                        });
                    }
                }
                _ => {
                    *attack = attack.saturating_add(blow.amount);
                }
            }
        }
        if sources.len() > MAX_RECAP_ROWS {
            sources.retain(|(a, _, _, _)| matches!(a, RecapAttacker::Hero(_)));
        }
        sources.sort_by_key(|(_, total, _, _)| Reverse(*total));
        sources.truncate(MAX_RECAP_ROWS);
        recap.rows = sources
            .into_iter()
            .map(|(attacker, total, attack, mut entries)| {
                entries.sort_by_key(|e| Reverse(e.damage));
                entries.truncate(MAX_RECAP_ENTRIES);
                RecapRow {
                    attacker,
                    attack,
                    entries,
                    total,
                }
            })
            .collect();
        recap
    }
}

/// Tracks per-seat combat-log damage ledgers and produces spec-compliant `Kit::recap`
/// entries for fallen heroes (matching `bota_server::game::death_recap`).
#[derive(Default)]
pub(super) struct RecapTracker {
    by_slot: FxHashMap<SlotId, SeatDamageLedger>,
}

impl RecapTracker {
    pub(super) fn observe_combat_entries(
        &mut self,
        tick: u32,
        entries: &[CombatLogEntry<'_>],
        names: &CombatLogNames<'_>,
        hero_by_key: &FxHashMap<String, (SlotId, HeroId)>,
        hero_levels: &FxHashMap<SlotId, u8>,
    ) {
        let cat = catalogue();
        for entry in entries {
            let Some(kind) = entry.kind else {
                continue;
            };
            let target_name = names.get(entry.target_name);
            let Some((target_slot, target_hero)) = target_name
                .filter(|_| entry.is_target_illusion != Some(true))
                .and_then(|n| hero_by_key.get(n).copied())
            else {
                continue;
            };
            let attacker_name = names.get(entry.attacker_name);
            let damage_source_name = names.get(entry.damage_source_name);
            let attacker_info = resolve_recap_attacker(
                attacker_name,
                damage_source_name,
                entry.is_attacker_hero == Some(true),
                entry.is_attacker_illusion == Some(true),
                hero_by_key,
            );

            match kind.raw() {
                combat_log::DAMAGE => {
                    let amount = entry.value.unwrap_or(0).min(i32::MAX as u32) as i32;
                    if amount <= 0 {
                        continue;
                    }
                    let Some((attacker, _)) = attacker_info else {
                        continue;
                    };
                    let dmg_kind = match entry.damage_type.unwrap_or(1) {
                        2 => DamageKind::Magical,
                        4 => DamageKind::Pure,
                        _ => DamageKind::Physical,
                    };
                    let inflictor = names.get(entry.inflictor_name).and_then(|name| {
                        cat.item_by_key(name)
                            .map(Inflictor::Item)
                            .or_else(|| cat.ability_by_key(name).map(Inflictor::Ability))
                    });
                    self.by_slot
                        .entry(target_slot)
                        .or_default()
                        .record(LedgerBlow {
                            tick,
                            attacker,
                            inflictor,
                            kind: dmg_kind,
                            amount,
                        });
                }
                combat_log::DEATH => {
                    let (killer_attacker, killer_slot) = attacker_info
                        .unwrap_or((RecapAttacker::Hero(target_hero), Some(target_slot)));
                    let level = killer_slot
                        .and_then(|s| hero_levels.get(&s).copied())
                        .unwrap_or(0);
                    let killer = RecapKiller {
                        attacker: killer_attacker,
                        player: killer_slot,
                        level,
                    };
                    let ledger = self.by_slot.entry(target_slot).or_default();
                    ledger.frozen_recap = Some(ledger.build_recap(tick, killer));
                }
                _ => {}
            }
        }
    }

    /// Attaches `Kit::recap` for every fallen seat (`respawn_left > 0`) and clears frozen
    /// recaps once a hero stands alive again.
    pub(super) fn attach_to_players(&mut self, tick: u32, view: &mut WorldView) {
        for player in &mut view.players {
            let ledger = self.by_slot.entry(player.slot).or_default();
            if player.respawn_left == 0 {
                ledger.frozen_recap = None;
                if let Some(kit) = &mut player.kit {
                    kit.recap = None;
                }
                continue;
            }
            if ledger.frozen_recap.is_none() {
                let fallback_killer = RecapKiller {
                    attacker: RecapAttacker::Hero(player.hero),
                    player: Some(player.slot),
                    level: player.level,
                };
                ledger.frozen_recap = Some(ledger.build_recap(tick, fallback_killer));
            }
            if let Some(kit) = &mut player.kit {
                kit.recap = ledger.frozen_recap.clone();
            }
        }
    }
}

fn resolve_recap_attacker(
    attacker_name: Option<&str>,
    damage_source_name: Option<&str>,
    is_attacker_hero: bool,
    is_attacker_illusion: bool,
    hero_by_key: &FxHashMap<String, (SlotId, HeroId)>,
) -> Option<(RecapAttacker, Option<SlotId>)> {
    let cat = catalogue();
    if let Some(name) = attacker_name {
        if let Some(&(slot, hid)) = hero_by_key.get(name) {
            return Some((RecapAttacker::Hero(hid), Some(slot)));
        }
        if let Some(hid) = cat.hero_by_name(name) {
            return Some((RecapAttacker::Hero(hid), None));
        }
    }
    if (is_attacker_hero || is_attacker_illusion)
        && let Some(name) = damage_source_name
        && let Some(&(slot, hid)) = hero_by_key.get(name)
    {
        return Some((RecapAttacker::Hero(hid), Some(slot)));
    }
    let name = attacker_name?;
    let kind = if name.contains("tower") {
        UnitKind::Tower
    } else if name.contains("fountain") {
        UnitKind::Fountain
    } else if name.contains("roshan") {
        UnitKind::Roshan
    } else if name.contains("miniboss") {
        UnitKind::Tormentor
    } else if name.contains("neutral") {
        UnitKind::CreepNeutral
    } else if name.contains("siege") {
        UnitKind::CreepSiege
    } else if name.contains("ranged") {
        UnitKind::CreepRanged
    } else if name.contains("creep") {
        UnitKind::CreepMelee
    } else {
        UnitKind::Summon
    };
    let neutral = (kind == UnitKind::CreepNeutral)
        .then(|| cat.neutral_by_key(name))
        .flatten();
    let owner = damage_source_name
        .and_then(|n| hero_by_key.get(n))
        .map(|&(slot, _)| slot);
    Some((
        RecapAttacker::Unit {
            kind,
            neutral,
            tier: None,
        },
        owner,
    ))
}

/// Remembers each unit's most recent point/vector `Order::Cast` so `EventKind::AbilityCast`
/// can recover the cast point when Source 2's CombatLog omits `location_x`/`location_y`.
#[derive(Default)]
pub(super) struct RecentCastPointTracker {
    by_unit_ability: FxHashMap<(EntityId, AbilityId), (u32, Vec2)>,
}

impl RecentCastPointTracker {
    pub(super) fn observe_orders(&mut self, tick: u32, view: &WorldView, orders: &[SlotOrder]) {
        for slot_order in orders {
            let Order::Cast {
                slot: ab_slot,
                target,
            } = slot_order.order
            else {
                continue;
            };
            let point = match target {
                Target::Pos(p) => p,
                Target::Vector { start, .. } => start,
                _ => continue,
            };
            let actor = slot_order
                .unit
                .or_else(|| view.player(slot_order.slot).and_then(|p| p.unit));
            let Some(actor_id) = actor else {
                continue;
            };
            let Some(unit) = view.unit(actor_id) else {
                continue;
            };
            let Some(ab) = unit.abilities.get(usize::from(ab_slot.0)) else {
                continue;
            };
            self.by_unit_ability
                .insert((actor_id, ab.id), (tick, point));
        }
        self.by_unit_ability
            .retain(|_, (t, _)| tick.saturating_sub(*t) <= CAST_POINT_STALE_TICKS);
    }

    pub(super) fn lookup(&self, tick: u32, caster: EntityId, ability: AbilityId) -> Option<Vec2> {
        let &(t, pt) = self.by_unit_ability.get(&(caster, ability))?;
        (tick.saturating_sub(t) <= CAST_POINT_STALE_TICKS).then_some(pt)
    }
}

/// Priority tier matching `bota_server::game::perspective::event_priority`.
const fn event_priority(event: &EventKind) -> u8 {
    match event {
        EventKind::NeutralCrafting(_)
        | EventKind::RetiredItemState { .. }
        | EventKind::Scan { .. }
        | EventKind::StructureDestroyed { .. }
        | EventKind::BossFell { .. }
        | EventKind::MegaCreeps { .. }
        | EventKind::BoughtBack { .. }
        | EventKind::Died { .. } => 0,
        EventKind::ItemBought { .. }
        | EventKind::LevelUp { .. }
        | EventKind::Captured { .. }
        | EventKind::ShrineActivated { .. }
        | EventKind::Teleported { .. }
        | EventKind::RuneSpawned { .. }
        | EventKind::RuneActivated { .. }
        | EventKind::RuneBottled { .. }
        | EventKind::RuneDenied { .. }
        | EventKind::LotusGrown { .. }
        | EventKind::LotusPlucked { .. }
        | EventKind::BossRoared { .. } => 1,
        EventKind::AbilityCast { .. }
        | EventKind::ItemUsed { .. }
        | EventKind::ItemDestroyed { .. }
        | EventKind::ItemPlaced { .. }
        | EventKind::ItemTaken { .. }
        | EventKind::Landed { .. }
        | EventKind::TreeFelled { .. }
        | EventKind::TreeGrew { .. }
        | EventKind::PositionDiscontinuity { .. }
        | EventKind::ItemProc { .. }
        | EventKind::GateWarped { .. } => 2,
        EventKind::Damaged { .. }
        | EventKind::Healed { .. }
        | EventKind::AttackLaunched { .. }
        | EventKind::Missed { .. } => 3,
        EventKind::ProjectileLaunched { .. }
        | EventKind::ProjectileEnded { .. }
        | EventKind::UnitSpawned { .. }
        | EventKind::UnitRespawned { .. }
        | EventKind::UnitDeathPose { .. } => 4,
    }
}

/// Caps `events` at [`MAX_EVENTS_PER_BATCH`], keeping higher-priority events first while
/// preserving chronological order among kept events.
pub(super) fn clamp_event_batch(events: &mut Vec<EventKind>) {
    if events.len() <= MAX_EVENTS_PER_BATCH {
        return;
    }
    let mut ranked: Vec<(u8, usize)> = events
        .iter()
        .enumerate()
        .map(|(idx, ev)| (event_priority(ev), idx))
        .collect();
    ranked.select_nth_unstable(MAX_EVENTS_PER_BATCH - 1);
    let mut keep = vec![false; events.len()];
    for &(_, idx) in &ranked[..MAX_EVENTS_PER_BATCH] {
        keep[idx] = true;
    }
    let mut pos = 0usize;
    events.retain(|_| {
        let kept = keep[pos];
        pos += 1;
        kept
    });
}

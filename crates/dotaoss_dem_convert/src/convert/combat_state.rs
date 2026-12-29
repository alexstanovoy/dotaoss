//! Stateful per-match trackers for melee attack launches, unit lifecycle
//! and position discontinuities, hero death recaps, recent aims, and priority
//! event batch clamping.

use std::cell::RefCell;
#[cfg(feature = "viewer")]
use std::cmp::Reverse;
#[cfg(feature = "viewer")]
use std::collections::BTreeSet;
use std::collections::VecDeque;

#[cfg(feature = "viewer")]
use dotadem::CombatLogEntry;
#[cfg(feature = "viewer")]
use dotadem::combat_log::CombatLogNames;
#[cfg(feature = "viewer")]
use dotadem::kinds::combat_log;
use dotaoss_core::rules;
use dotaoss_proto::game_limits::MAX_TETHERS;
use dotaoss_proto::limits::MAX_EVENTS_PER_BATCH;
use dotaoss_proto::{
    AbilityId, AbilitySlot, Angle, DamageKind, EffectId, EntityId, EventKind, Fixed, Inflictor,
    ItemId, ItemSlot, Order, QueueMode, SeenBy, SlotOrder, StatusFlags, Target, Team, TetherHead,
    TetherSpan, TetherView, UnitView, Vec2, WorldView,
};
#[cfg(feature = "viewer")]
use dotaoss_proto::{
    DeathPose, DeathRecap, HeroId, MAX_RECAP_ENTRIES, MAX_RECAP_ROWS, RECAP_WINDOW_TICKS,
    RecapAttacker, RecapEntry, RecapKiller, RecapRow, RelocationCause, SceneAudience, SlotId,
    UnitKind,
};
use rustc_hash::{FxHashMap, FxHashSet};

use super::aggro::AggroTracker;
use super::bodies::name_who_struck;
use super::source_events::add_at_sample;

#[cfg(feature = "viewer")]
use super::{tick_passes::wave_creep_tier, unit_bodies};
#[cfg(feature = "viewer")]
use crate::{catalogue::catalogue, fields::told_amount};

/// How long an order may take to come to its cast: its unit walks into range first.
const AIM_STALE_TICKS: u32 = 300;
/// Maximum queued aim entries retained per `(unit, button)` pair.
const MAX_QUEUED_AIMS: usize = 8;
/// Facing tolerance used when choosing a faced melee strike target over side bystanders.
const MELEE_FACED_GAP: u16 = dotaoss_core::degrees_to_brads(20);
#[cfg(feature = "viewer")]
const MAX_LEDGER_BLOWS: usize = 4_096;

/// Tells the strikes no projectile does, a melee unit's, by when Dota says it last struck
/// (`m_flLastAttackTime`).
#[derive(Default)]
pub(super) struct MeleeAttackTracker {
    prev_last_attack: FxHashMap<EntityId, f32>,
}

impl MeleeAttackTracker {
    /// `skipped_tick` gives the tick of a game time, if it lies between the last view and this.
    #[allow(
        clippy::float_arithmetic,
        reason = "detecting Source 2 m_flLastAttackTime increments"
    )]
    pub(super) fn detect(
        &mut self,
        view: &mut WorldView,
        current_last_attack: &FxHashMap<EntityId, f32>,
        skipped_tick: impl Fn(f32) -> Option<u32>,
        aggro: &AggroTracker,
        events: &mut Vec<EventKind>,
    ) {
        let already_launched: FxHashSet<EntityId> = events
            .iter()
            .chain(view.skipped_ticks.iter().flat_map(|step| &step.events))
            .filter_map(|ev| match *ev {
                EventKind::AttackLaunched { attacker, .. } => Some(attacker),
                _ => None,
            })
            .collect();
        let mut strikers: FxHashMap<EntityId, f32> = FxHashMap::default();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
        )]
        for (&eid, &lat) in current_last_attack {
            let prev = self.prev_last_attack.insert(eid, lat);
            let advanced = prev.is_some_and(|old| lat > old + 0.01);
            if advanced && !already_launched.contains(&eid) {
                strikers.insert(eid, lat);
            }
        }
        name_who_struck(view, &strikers.keys().copied().collect(), events);
        let mut struck: Vec<(EntityId, Option<EntityId>, Option<u32>)> = Vec::new();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
        )]
        for (eid, lat) in strikers {
            let Some(unit) = view.unit(eid) else {
                continue;
            };
            // Whom the blow killed is in the view no longer, nor whom another did.
            let target = events
                .iter()
                .find_map(|event| blow_of(event).filter(|&(source, _)| source == eid))
                .map(|(_, target)| target)
                .or_else(|| aggro.target_of(view, unit))
                .or_else(|| nearest_melee_target(view, unit));
            struck.push((eid, target, skipped_tick(lat)));
        }
        self.prev_last_attack
            .retain(|eid, _| current_last_attack.contains_key(eid));
        struck.sort_unstable_by_key(|&(attacker, ..)| attacker);
        let swings = struck
            .iter()
            .filter_map(|&(attacker, target, _)| Some((attacker, target?)));
        name_who_missed(swings, events);
        for (attacker, target, tick) in struck {
            let strike = EventKind::AttackLaunched { attacker, target };
            let blow = events
                .iter()
                .position(|event| blow_of(event).is_some_and(|(source, _)| source == attacker));
            match (tick, blow) {
                (None, Some(blow)) => events.insert(blow, strike),
                _ => add_at_sample(view, events, tick, strike),
            }
        }
    }
}

/// A replay tells of a miss by the unit that was missed alone. Whoever of `swings` swung at it and
/// dealt it no blow is who missed, unless more did than there were misses.
fn name_who_missed(swings: impl Iterator<Item = (EntityId, EntityId)>, events: &mut [EventKind]) {
    let untold = |event: &EventKind| match *event {
        EventKind::Missed {
            source: None,
            target,
        } => Some(target),
        _ => None,
    };
    if !events.iter().any(|event| untold(event).is_some()) {
        return;
    }
    let mut missed: FxHashMap<EntityId, Vec<EntityId>> = FxHashMap::default();
    for (attacker, target) in swings {
        if !events
            .iter()
            .any(|event| blow_of(event) == Some((attacker, target)))
        {
            missed.entry(target).or_default().push(attacker);
        }
    }
    #[expect(
        clippy::iter_over_hash_type,
        reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
    )]
    for (target, attackers) in missed {
        let misses = events
            .iter_mut()
            .filter(|event| untold(event) == Some(target));
        let mut misses: Vec<&mut EventKind> = misses.collect();
        if attackers.len() <= misses.len() {
            for (miss, attacker) in misses.iter_mut().zip(attackers) {
                **miss = EventKind::Missed {
                    source: Some(attacker),
                    target,
                };
            }
        }
    }
}

/// Who struck whom, of an event that tells the blow of an attack or its miss.
fn blow_of(event: &EventKind) -> Option<(EntityId, EntityId)> {
    match *event {
        EventKind::Damaged {
            source: Some(source),
            target,
            inflictor: None,
            kind: DamageKind::Physical,
            ..
        }
        | EventKind::Missed {
            source: Some(source),
            target,
        } => (source != target).then_some((source, target)),
        _ => None,
    }
}

fn melee_targetable_by(attacker: &UnitView, other: &UnitView) -> bool {
    if other.id == attacker.id || other.hp <= 0 || other.team == attacker.team {
        return false;
    }
    if attacker.team == Team::Neutral {
        if other.statuses.bits & StatusFlags::INVISIBLE != 0 {
            return false;
        }
    } else if other.seen_by.is_some_and(|s| !s.by(attacker.team)) {
        return false;
    }
    if other.statuses.bits
        & (StatusFlags::INVULNERABLE | StatusFlags::OUT_OF_GAME | StatusFlags::UNTARGETABLE)
        != 0
    {
        return false;
    }
    if other.statuses.bits & StatusFlags::ETHEREAL != 0
        && !super::projection::unit_can_attack_ethereal(attacker)
    {
        return false;
    }
    !other
        .effects
        .iter()
        .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT)
}

fn nearest_melee_target(view: &WorldView, attacker: &UnitView) -> Option<EntityId> {
    let reach = i64::from((attacker.attack_range.raw >> 16).saturating_add(200));
    let reach_sq = reach.saturating_mul(reach);
    let mut best: Option<(bool, u16, i64, EntityId)> = None;
    for other in &view.units {
        if !melee_targetable_by(attacker, other) {
            continue;
        }
        let dx = i64::from((other.pos.x.raw - attacker.pos.x.raw) >> 16);
        let dy = i64::from((other.pos.y.raw - attacker.pos.y.raw) >> 16);
        let d2 = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
        if d2 > reach_sq {
            continue;
        }
        let gap = dotaoss_core::facing_gap(
            attacker.facing,
            dotaoss_core::facing_towards(attacker.pos, other.pos),
        );
        let faced = gap <= MELEE_FACED_GAP;
        let key = (!faced, if faced { gap } else { 0 }, d2);
        if best.is_none_or(|(nf, bg, bd, _)| key < (nf, bg, bd)) {
            best = Some((key.0, key.1, key.2, other.id));
        }
    }
    best.map(|(_, _, _, id)| id)
}

#[cfg(feature = "viewer")]
mod viewer_trackers {
    use super::*;

    /// Whether an entity that left `view.units` is still alive, transitioned to dead, or was
    /// deleted from the entity table.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum EntityFate {
        Alive,
        Dead,
        Deleted,
    }

    #[derive(Clone, Copy)]
    struct PrevUnit {
        pos: Vec2,
        facing: Angle,
        seen_by: SeenBy,
        kind: UnitKind,
        timed_life_left: Option<u32>,
        wukong_soldier: bool,
        present: bool,
        absent_secs: f64,
    }

    #[derive(Clone, Copy)]
    struct RelocationHint {
        cause: RelocationCause,
        inflictor: Option<Inflictor>,
        /// When true, only apply if actual displacement exceeds `jump_threshold` (handles
        /// `Teleported { landed: false }` when a long TP lands > 800u from its building without
        /// firing on small pushes during a cancelled TP).
        requires_jump: bool,
    }

    fn unit_timed_life_left(unit: &UnitView) -> Option<u32> {
        unit.effects
            .iter()
            .filter(|e| matches!(e.id, EffectId::TIMED_LIFE | EffectId::ILLUSION))
            .filter_map(|e| e.time.map(|t| t.left.count()))
            .min()
    }

    fn is_wukong_soldier(unit: &UnitView) -> bool {
        unit.effects
            .iter()
            .any(|e| e.id == EffectId::WUKONGS_COMMAND_SOLDIER)
    }

    fn snapshot_prev_units(view: &WorldView) -> FxHashMap<EntityId, PrevUnit> {
        let mut units = FxHashMap::with_capacity_and_hasher(view.units.len(), Default::default());
        for u in &view.units {
            units.insert(
                u.id,
                PrevUnit {
                    pos: u.pos,
                    facing: u.facing,
                    seen_by: u.seen_by.unwrap_or(SeenBy {
                        radiant: true,
                        dire: true,
                    }),
                    kind: u.kind,
                    timed_life_left: unit_timed_life_left(u),
                    wukong_soldier: is_wukong_soldier(u),
                    present: true,
                    absent_secs: 0.0,
                },
            );
        }
        units
    }

    #[allow(
        clippy::float_arithmetic,
        reason = "computing unit displacement distance across tick delta for jump detection"
    )]
    fn detect_jump(
        unit: &UnitView,
        prev: PrevUnit,
        dt_secs: f64,
        explicit_causes: &FxHashMap<EntityId, RelocationHint>,
    ) -> Option<EventKind> {
        if !prev.present && (prev.wukong_soldier || is_wukong_soldier(unit)) {
            return None;
        }
        let elapsed_secs = if prev.present {
            dt_secs
        } else {
            prev.absent_secs + dt_secs
        };
        let jump_threshold = (2500.0 * elapsed_secs.max(0.033)).max(350.0);
        let dx = f64::from(unit.pos.x.raw - prev.pos.x.raw) / 65536.0;
        let dy = f64::from(unit.pos.y.raw - prev.pos.y.raw) / 65536.0;
        let dist = dx.hypot(dy);
        if let Some(&hint) = explicit_causes.get(&unit.id) {
            let moved_enough = if hint.requires_jump {
                dist > jump_threshold
            } else {
                dist >= 100.0
            };
            return moved_enough.then_some(EventKind::PositionDiscontinuity {
                entity: unit.id,
                from: Some(prev.pos),
                to: Some(unit.pos),
                cause: hint.cause,
                inflictor: hint.inflictor,
            });
        }
        if dist > jump_threshold {
            let cause = if dist > 2000.0 {
                RelocationCause::Teleport
            } else {
                RelocationCause::Forced
            };
            return Some(EventKind::PositionDiscontinuity {
                entity: unit.id,
                from: Some(prev.pos),
                to: Some(unit.pos),
                cause,
                inflictor: None,
            });
        }
        None
    }

    fn build_spawn_event(unit: &UnitView, view: &WorldView, events: &[EventKind]) -> EventKind {
        let visible = unit.seen_by.unwrap_or(SeenBy {
            radiant: true,
            dire: true,
        });
        let event_seen = if unit.is_illusion {
            SeenBy {
                radiant: unit.team == Team::Radiant,
                dire: unit.team == Team::Dire,
            }
        } else {
            visible
        };
        let (source_unit, inflictor) = spawn_attribution(unit, view, events);
        let source_seen = source_unit
            .and_then(|id| view.unit(id))
            .and_then(|u| u.seen_by)
            .unwrap_or_default();
        EventKind::UnitSpawned {
            unit: unit.id,
            kind: unit.kind,
            hero: unit.hero,
            source: source_unit.map(Box::new),
            inflictor,
            at: unit.pos,
            facing: unit.facing,
            audience: Some(SceneAudience {
                event: event_seen,
                source: source_seen,
                ..SceneAudience::default()
            }),
        }
    }

    fn emit_death_poses(
        mut death_poses: Vec<(EntityId, PrevUnit)>,
        events: &mut [EventKind],
        emitted: &mut Vec<EventKind>,
    ) {
        death_poses.sort_unstable_by_key(|&(unit, _)| unit);
        for (unit, prev) in death_poses {
            let pose = Some(DeathPose {
                at: prev.pos,
                facing: prev.facing,
            });
            let audience = Some(Box::new(SceneAudience {
                event: prev.seen_by,
                ..SceneAudience::default()
            }));
            if let Some(EventKind::Died {
                pose: existing_pose,
                audience: existing_audience,
                ..
            }) = events.iter_mut().find(
                |ev| matches!(ev, EventKind::Died { unit: died_unit, .. } if *died_unit == unit),
            ) {
                *existing_pose = pose;
                *existing_audience = audience;
            } else {
                emitted.push(EventKind::Died {
                    unit,
                    killer: None,
                    denied: false,
                    assists: 0,
                    credited_hero: None,
                    pose,
                    audience,
                });
            }
        }
    }

    /// Emits `PositionDiscontinuity`, `UnitSpawned`, `UnitRespawned`, and `Died.pose`
    /// fields from consecutive snapshots and combat events.
    #[derive(Default)]
    pub(crate) struct LifecycleAndJumpTracker {
        initialized: bool,
        prev_units: FxHashMap<EntityId, PrevUnit>,
        dead_heroes: FxHashSet<EntityId>,
    }

    impl LifecycleAndJumpTracker {
        #[allow(
            clippy::float_arithmetic,
            reason = "computing elapsed ticks and absent duration for vanished entities"
        )]
        fn collect_vanished_deaths(
            &self,
            dt_secs: f64,
            entity_fate: &impl Fn(EntityId) -> EntityFate,
            currently_dead_heroes: &FxHashSet<EntityId>,
            died_ids: &BTreeSet<EntityId>,
            next_units: &mut FxHashMap<EntityId, PrevUnit>,
        ) -> Vec<(EntityId, PrevUnit)> {
            let elapsed_ticks =
                (dt_secs.max(0.0) * f64::from(rules::TICKS_PER_SECOND)).ceil() as u32;
            let mut death_poses = Vec::new();
            #[expect(
                clippy::iter_over_hash_type,
                reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
            )]
            for (&eid, &prev) in &self.prev_units {
                if next_units.contains_key(&eid) {
                    continue;
                }
                if currently_dead_heroes.contains(&eid) || died_ids.contains(&eid) {
                    if prev.present {
                        death_poses.push((eid, prev));
                    }
                    continue;
                }
                match entity_fate(eid) {
                    EntityFate::Alive => {
                        next_units.insert(
                            eid,
                            PrevUnit {
                                present: false,
                                absent_secs: prev.absent_secs + dt_secs.max(0.0),
                                ..prev
                            },
                        );
                    }
                    EntityFate::Deleted => {}
                    EntityFate::Dead => {
                        let expired_timed_life = prev
                            .timed_life_left
                            .is_some_and(|left| left <= elapsed_ticks.saturating_add(6));
                        if prev.present && prev.kind != UnitKind::Hero && !expired_timed_life {
                            death_poses.push((eid, prev));
                        }
                    }
                }
            }
            death_poses
        }

        pub(crate) fn step(
            &mut self,
            view: &WorldView,
            dt_secs: f64,
            entity_fate: impl Fn(EntityId) -> EntityFate,
            events: &mut Vec<EventKind>,
        ) {
            let mut next_units = snapshot_prev_units(view);
            let mut currently_dead_heroes: FxHashSet<EntityId> = FxHashSet::default();
            for player in &view.players {
                if !player.respawn_left.is_zero()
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
            for unit in &view.units {
                if let Some(&prev) = self.prev_units.get(&unit.id) {
                    if let Some(jump) = detect_jump(unit, prev, dt_secs, &explicit_causes) {
                        emitted.push(jump);
                    }
                } else if self.dead_heroes.remove(&unit.id) {
                    let visible = unit.seen_by.unwrap_or(SeenBy {
                        radiant: true,
                        dire: true,
                    });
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
                    emitted.push(build_spawn_event(unit, view, events));
                }
            }

            let died_ids: BTreeSet<EntityId> = events
                .iter()
                .filter_map(|ev| match *ev {
                    EventKind::Died { unit, .. } | EventKind::StructureDestroyed { unit, .. } => {
                        Some(unit)
                    }
                    _ => None,
                })
                .collect();
            let death_poses = self.collect_vanished_deaths(
                dt_secs,
                &entity_fate,
                &currently_dead_heroes,
                &died_ids,
                &mut next_units,
            );
            emit_death_poses(death_poses, events, &mut emitted);

            self.dead_heroes.extend(currently_dead_heroes);
            self.prev_units = next_units;
            events.extend(emitted);
        }
    }

    fn spawn_attribution(
        unit: &UnitView,
        view: &WorldView,
        events: &[EventKind],
    ) -> (Option<EntityId>, Option<Inflictor>) {
        let owner_hero = || {
            unit.owner
                .and_then(|slot| view.player(slot))
                .and_then(|p| p.unit)
                .filter(|&id| id != unit.id)
        };
        if let Some(inflictor) = unit.summoned_by {
            let source = owner_hero()
                .or_else(|| {
                    unit.effects
                        .iter()
                        .find(|e| e.id == EffectId::TIMED_LIFE)
                        .and_then(|e| e.caster)
                        .filter(|&id| id != unit.id)
                })
                .or_else(|| ward_planter_from_events(unit, view, events));
            return (source, Some(inflictor));
        }
        if unit.is_illusion {
            let ill = unit.effects.iter().find(|e| e.id == EffectId::ILLUSION);
            let inflictor = ill.and_then(|e| e.inflictor);
            let source = ill
                .and_then(|e| e.caster)
                .filter(|&id| id != unit.id)
                .or_else(owner_hero);
            return (source, inflictor);
        }
        (None, None)
    }

    fn ward_planter_from_events(
        unit: &UnitView,
        view: &WorldView,
        events: &[EventKind],
    ) -> Option<EntityId> {
        if !matches!(unit.kind, UnitKind::Ward | UnitKind::WardSentry) {
            return None;
        }
        events.iter().find_map(|ev| match *ev {
            EventKind::ItemUsed {
                caster: Some(planter),
                item: ItemId::OBSERVER_WARD | ItemId::SENTRY_WARD | ItemId::WARD_DISPENSER,
                at: Some(spot),
                ..
            } if planter != unit.id && view.unit(planter).is_some_and(|u| u.team == unit.team) => {
                let dx = i64::from((unit.pos.x.raw - spot.x.raw) >> 16);
                let dy = i64::from((unit.pos.y.raw - spot.y.raw) >> 16);
                (dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)) <= 100 * 100)
                    .then_some(planter)
            }
            _ => None,
        })
    }

    fn explicit_hint(cause: RelocationCause, inflictor: Option<Inflictor>) -> RelocationHint {
        RelocationHint {
            cause,
            inflictor,
            requires_jump: false,
        }
    }

    fn register_ability_relocation(
        caster: EntityId,
        ability: AbilityId,
        target: Option<EntityId>,
        map: &mut FxHashMap<EntityId, RelocationHint>,
    ) {
        let inflictor = Some(Inflictor::Ability(ability));
        match ability {
            AbilityId::ANTIMAGE_BLINK
            | AbilityId::QOP_BLINK
            | AbilityId::PHANTOM_STRIKE
            | AbilityId::BLINK_STRIKE
            | AbilityId::REALITY
            | AbilityId::ASTRAL_STEP
            | AbilityId::BURROWSTRIKE
            | AbilityId::NETHER_STRIKE => {
                map.insert(caster, explicit_hint(RelocationCause::Blink, inflictor));
            }
            AbilityId::TELEPORTATION
            | AbilityId::WISP_RELOCATE
            | AbilityId::DARK_PORTAL
            | AbilityId::TIME_LAPSE
            | AbilityId::ETHEREAL_JAUNT
            | AbilityId::PSIONIC_PROJECTION => {
                map.insert(caster, explicit_hint(RelocationCause::Teleport, inflictor));
            }
            AbilityId::TIME_LAPSE_ALLY => {
                map.insert(
                    target.unwrap_or(caster),
                    explicit_hint(RelocationCause::Teleport, inflictor),
                );
            }
            AbilityId::NETHER_SWAP => {
                let hint = explicit_hint(RelocationCause::Swap, inflictor);
                map.insert(caster, hint);
                if let Some(swapped) = target {
                    map.insert(swapped, hint);
                }
            }
            _ => {}
        }
    }

    fn collect_relocation_causes(
        view: &WorldView,
        events: &[EventKind],
    ) -> FxHashMap<EntityId, RelocationHint> {
        let mut map = FxHashMap::default();
        for ev in events {
            match ev {
                EventKind::Teleported { slot, landed } => {
                    if let Some(uid) = view.player(*slot).and_then(|p| p.unit) {
                        let hint = RelocationHint {
                            cause: RelocationCause::Teleport,
                            inflictor: Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
                            requires_jump: !*landed,
                        };
                        if *landed {
                            map.insert(uid, hint);
                        } else {
                            map.entry(uid).or_insert(hint);
                        }
                    }
                }
                EventKind::GateWarped {
                    unit: Some(uid), ..
                } => {
                    map.insert(
                        *uid,
                        explicit_hint(
                            RelocationCause::Teleport,
                            Some(Inflictor::Ability(AbilityId::TWIN_GATE_WARP)),
                        ),
                    );
                }
                EventKind::ItemUsed {
                    caster: Some(uid),
                    item,
                    ..
                } if matches!(
                    *item,
                    ItemId::BLINK_DAGGER
                        | ItemId::OVERWHELMING_BLINK
                        | ItemId::ARCANE_BLINK
                        | ItemId::SWIFT_BLINK
                ) =>
                {
                    map.insert(
                        *uid,
                        explicit_hint(RelocationCause::Blink, Some(Inflictor::Item(*item))),
                    );
                }
                EventKind::AbilityCast {
                    caster,
                    ability,
                    target,
                    ..
                } => register_ability_relocation(
                    *caster,
                    *ability,
                    target.as_deref().copied(),
                    &mut map,
                ),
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
        pending_unit_killer_level: bool,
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
                fell_at: dotaoss_proto::Tick::new(fell_at),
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
                // Cap added damage to remaining i32 headroom so `physical + magical + pure == total`
                // and every row / entry sum stays strictly within `i32::MAX`.
                let take = blow.amount.min(i32::MAX - recap.total);
                if take <= 0 {
                    continue;
                }
                match blow.kind {
                    DamageKind::Physical => recap.physical += take,
                    DamageKind::Magical => recap.magical += take,
                    DamageKind::Pure => recap.pure += take,
                }
                recap.total += take;

                let idx = match sources.iter().position(|(a, _, _, _)| *a == blow.attacker) {
                    Some(i) => i,
                    None => {
                        sources.push((blow.attacker, 0, 0, Vec::new()));
                        sources.len() - 1
                    }
                };
                let (_, total, attack, entries) = &mut sources[idx];
                *total += take;
                match blow.inflictor {
                    Some(src @ (Inflictor::Ability(_) | Inflictor::Item(_))) => {
                        if let Some(entry) = entries.iter_mut().find(|e| e.source == src) {
                            entry.damage += take;
                        } else {
                            entries.push(RecapEntry {
                                source: src,
                                damage: take,
                            });
                        }
                    }
                    _ => {
                        *attack += take;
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

    fn recap_summoning_spell(ability: &str) -> Option<&'static str> {
        match ability {
            "warlock_golem_flaming_fists" | "warlock_golem_permanent_immolation" => {
                Some("warlock_rain_of_chaos")
            }
            "warlock_imp_explode" => Some("warlock_eldritch_summoning"),
            _ => None,
        }
    }

    fn unit_recap_attacker(unit: &UnitView) -> Option<RecapAttacker> {
        if unit.kind == UnitKind::Hero {
            return None;
        }
        let neutral = match unit.kind {
            UnitKind::Roshan => Some(dotaoss_core::NeutralKind::Roshan.id()),
            UnitKind::CreepNeutral => unit.neutral_creep,
            _ => None,
        };
        Some(RecapAttacker::Unit {
            kind: unit.kind,
            neutral,
            tier: unit.creep_tier,
        })
    }

    /// Tracks per-seat combat-log damage ledgers and produces spec-compliant `Kit::recap`
    /// entries for fallen heroes (matching `dotaoss_server::game::death_recap`).
    #[derive(Default)]
    pub(crate) struct RecapTracker {
        by_slot: FxHashMap<SlotId, SeatDamageLedger>,
        unit_levels: FxHashMap<(RecapAttacker, Option<SlotId>), u8>,
        unit_levels_any: FxHashMap<RecapAttacker, u8>,
    }

    impl RecapTracker {
        fn resolve_unit_level(&self, attacker: RecapAttacker, owner: Option<SlotId>) -> u8 {
            self.unit_levels
                .get(&(attacker, owner))
                .or_else(|| self.unit_levels.get(&(attacker, None)))
                .or_else(|| self.unit_levels_any.get(&attacker))
                .copied()
                .unwrap_or_else(|| match attacker {
                    RecapAttacker::Unit {
                        neutral: Some(nid), ..
                    } => dotaoss_core::NeutralKind::of(nid).map_or(0, |k| k.def().base_level),
                    _ => 0,
                })
        }

        fn record_damage_entry(
            &mut self,
            tick: u32,
            target_slot: SlotId,
            attacker: RecapAttacker,
            entry: &CombatLogEntry<'_>,
            names: &CombatLogNames<'_>,
        ) {
            let amount = told_amount(entry.value);
            if amount <= 0 {
                return;
            }
            let cat = catalogue();
            let dmg_kind = match entry.damage_type.unwrap_or(1) {
                2 => DamageKind::Magical,
                0 | 4 => DamageKind::Pure,
                _ => DamageKind::Physical,
            };
            let inflictor = names.get(entry.inflictor_name).and_then(|name| {
                cat.item_by_key(name).map(Inflictor::Item).or_else(|| {
                    cat.ability_by_key(recap_summoning_spell(name).unwrap_or(name))
                        .map(Inflictor::Ability)
                })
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

        fn record_death_entry(
            &mut self,
            tick: u32,
            target_slot: SlotId,
            target_hero: HeroId,
            attacker_info: Option<(RecapAttacker, Option<SlotId>)>,
            hero_levels: &FxHashMap<SlotId, u8>,
        ) {
            let (attacker, player) =
                attacker_info.unwrap_or((RecapAttacker::Hero(target_hero), Some(target_slot)));
            let (level, pending_unit_level) = match attacker {
                RecapAttacker::Hero(_) => (
                    player
                        .and_then(|slot| hero_levels.get(&slot).copied())
                        .unwrap_or(0),
                    false,
                ),
                RecapAttacker::Unit { .. } => (0, true),
            };
            let ledger = self.by_slot.entry(target_slot).or_default();
            ledger.frozen_recap = Some(ledger.build_recap(
                tick,
                RecapKiller {
                    attacker,
                    player,
                    level,
                },
            ));
            ledger.pending_unit_killer_level = pending_unit_level;
        }

        pub(crate) fn observe_combat_entries(
            &mut self,
            tick: u32,
            entries: &[CombatLogEntry<'_>],
            names: &CombatLogNames<'_>,
            hero_by_key: &FxHashMap<String, (SlotId, HeroId)>,
            hero_levels: &FxHashMap<SlotId, u8>,
        ) {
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
                        if let Some((attacker, _)) = attacker_info {
                            self.record_damage_entry(tick, target_slot, attacker, entry, names);
                        }
                    }
                    combat_log::DEATH if entry.will_reincarnate != Some(true) => {
                        if names.get(entry.inflictor_name) == Some("meepo_divided_we_stand")
                            && attacker_name == target_name
                        {
                            continue;
                        }
                        self.record_death_entry(
                            tick,
                            target_slot,
                            target_hero,
                            attacker_info,
                            hero_levels,
                        );
                    }
                    _ => {}
                }
            }
        }

        /// Attaches the last confirmed death recap while the seat's hero is dead.
        pub(crate) fn attach_to_players(&mut self, view: &mut WorldView) {
            for unit in &view.units {
                if let Some(attacker) = unit_recap_attacker(unit) {
                    self.unit_levels.insert((attacker, unit.owner), unit.level);
                    self.unit_levels_any.insert(attacker, unit.level);
                }
            }
            for player in &mut view.players {
                let mut resolved_unit_level = None;
                if let Some(ledger) = self.by_slot.get(&player.slot)
                    && ledger.pending_unit_killer_level
                    && let Some(recap) = ledger.frozen_recap.as_ref()
                    && matches!(recap.killer.attacker, RecapAttacker::Unit { .. })
                {
                    resolved_unit_level =
                        Some(self.resolve_unit_level(recap.killer.attacker, recap.killer.player));
                }
                let ledger = self.by_slot.entry(player.slot).or_default();
                if ledger.pending_unit_killer_level {
                    if let (Some(recap), Some(level)) =
                        (ledger.frozen_recap.as_mut(), resolved_unit_level)
                    {
                        recap.killer.level = level;
                    }
                    ledger.pending_unit_killer_level = false;
                }
                if player.respawn_left.is_zero() {
                    ledger.frozen_recap = None;
                }
                if let Some(kit) = player.kit_mut() {
                    kit.recap = (!kit.reincarnating)
                        .then(|| ledger.frozen_recap.clone())
                        .flatten();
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
        let owner = damage_source_name
            .and_then(|n| hero_by_key.get(n))
            .map(|&(slot, _)| slot);
        Some((recapped_unit(name), owner))
    }

    /// What a unit of this name, no hero, goes into a recap as.
    fn recapped_unit(name: &str) -> RecapAttacker {
        // A zealot marches with the waves too.
        let of_a_wave = [
            "npc_dota_creep_",
            "_goodguys_siege",
            "_badguys_siege",
            super::super::DEFAULT_ZEALOT,
        ]
        .iter()
        .any(|part| name.contains(part));
        let base_key = name.strip_suffix("_gold").unwrap_or(name);
        let neutral_id = catalogue().neutral_by_key(base_key);
        let kind = if of_a_wave {
            [
                ("siege", UnitKind::CreepSiege),
                ("ranged", UnitKind::CreepRanged),
                ("flagbearer", UnitKind::CreepFlagbearer),
            ]
            .into_iter()
            .find_map(|(part, kind)| name.contains(part).then_some(kind))
            .unwrap_or(UnitKind::CreepMelee)
        } else if name.contains("tower") {
            UnitKind::Tower
        } else if name.contains("fountain") {
            UnitKind::Fountain
        } else if name.contains("roshan") && !name.contains("banner") {
            UnitKind::Roshan
        } else if name.contains("miniboss") {
            UnitKind::Tormentor
        } else if neutral_id.is_some() || name.contains("neutral") {
            UnitKind::CreepNeutral
        } else {
            unit_bodies::kind_raised_as(name)
        };
        RecapAttacker::Unit {
            kind,
            neutral: match kind {
                UnitKind::CreepNeutral => neutral_id,
                UnitKind::Roshan => Some(dotaoss_core::NeutralKind::Roshan.id()),
                _ => None,
            },
            tier: of_a_wave.then(|| wave_creep_tier(name)),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use dotaoss_proto::CreepTier;

        #[test]
        fn a_creep_goes_into_a_recap_with_its_tier_and_a_ward_as_a_ward() {
            for (name, kind, tier) in [
                (
                    "npc_dota_creep_badguys_flagbearer",
                    UnitKind::CreepFlagbearer,
                    Some(CreepTier::Normal),
                ),
                (
                    "npc_dota_creep_goodguys_ranged_upgraded",
                    UnitKind::CreepRanged,
                    Some(CreepTier::Super),
                ),
                (
                    "npc_dota_goodguys_siege_upgraded_mega",
                    UnitKind::CreepSiege,
                    Some(CreepTier::Mega),
                ),
                ("npc_dota_badguys_tower2_mid", UnitKind::Tower, None),
                (
                    "npc_dota_venomancer_plague_ward",
                    UnitKind::WardCombat,
                    None,
                ),
                ("npc_dota_lycan_wolf1", UnitKind::Summon, None),
            ] {
                let neutral = None;
                assert_eq!(
                    recapped_unit(name),
                    RecapAttacker::Unit {
                        kind,
                        neutral,
                        tier
                    },
                    "{name}"
                );
            }
            let roshan = recapped_unit("npc_dota_roshan");
            assert!(
                matches!(
                    roshan,
                    RecapAttacker::Unit {
                        kind: UnitKind::Roshan,
                        neutral: Some(_),
                        tier: None
                    }
                ),
                "{roshan:?}"
            );
        }
    }
}

#[cfg(feature = "viewer")]
pub(super) use viewer_trackers::{EntityFate, LifecycleAndJumpTracker, RecapTracker};

/// What an order aimed a spell or an item at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Aim {
    pub unit: Option<EntityId>,
    /// The ground aimed at, or where a vector from the unit points.
    pub spot: Option<Vec2>,
}

impl From<Target> for Aim {
    fn from(target: Target) -> Self {
        let (unit, spot) = match target {
            Target::None => (None, None),
            Target::Pos(spot) | Target::Vector { start: spot, .. } => (None, Some(spot)),
            Target::Unit(unit) => (Some(unit), None),
            Target::VectorUnit { unit, end } => (Some(unit), Some(end)),
        };
        Self { unit, spot }
    }
}

/// What the ability button `slot` of a unit does.
fn ability_button(unit: &UnitView, slot: AbilitySlot) -> Option<Inflictor> {
    let ability = unit.abilities.get(usize::from(slot.index()));
    ability.map(|ability| Inflictor::Ability(ability.id))
}

/// What the item button `slot` of a unit does.
fn item_button(unit: &UnitView, slot: ItemSlot) -> Option<Inflictor> {
    let item = match slot {
        ItemSlot::TOWN_PORTAL => unit.town_portal.as_ref().map(|item| item.id),
        ItemSlot::NEUTRAL => unit.neutral.and_then(|neutral| neutral.artifact),
        _ => {
            let item = unit.items.get(usize::from(slot.index()))?;
            item.as_ref().map(|item| item.id)
        }
    };
    item.map(Inflictor::Item)
}

type AimQueue = VecDeque<(u32, Aim)>;

#[derive(Default)]
struct AimState {
    queued: FxHashMap<(EntityId, Inflictor), AimQueue>,
    /// Front queued aims replaced by an unqueued order, kept for `AIM_STALE_TICKS` so orders
    /// issued while a cast is in flight do not strip the completing cast's aim.
    superseded: FxHashMap<(EntityId, Inflictor), (u32, Aim)>,
    last_used: FxHashMap<(EntityId, Inflictor), (u32, Aim)>,
}

fn replaces_action_queue(order: Order) -> bool {
    match order {
        Order::Move { .. }
        | Order::MoveDirection { .. }
        | Order::Attack { .. }
        | Order::Patrol { .. }
        | Order::Put { .. }
        | Order::Take { .. } => true,
        Order::Cast { target, .. } | Order::Use { target, .. } => target != Target::None,
        _ => false,
    }
}

fn purge_stale(queue: &mut AimQueue, tick: u32) {
    while queue
        .front()
        .is_some_and(|&(ordered, _)| tick.saturating_sub(ordered) > AIM_STALE_TICKS)
    {
        queue.pop_front();
    }
}

fn replace_pending_aims(state: &mut AimState, unit_id: EntityId, queue: QueueMode, tick: u32) {
    match queue {
        QueueMode::Now => {
            let superseded = &mut state.superseded;
            state.queued.retain(|&key, q| {
                if key.0 != unit_id {
                    return true;
                }
                purge_stale(q, tick);
                if let Some((ordered, aim)) = q.front().copied() {
                    superseded.insert(key, (ordered, aim));
                }
                false
            });
        }
        QueueMode::ReplaceQueued => {
            state.queued.retain(|&key, q| {
                if key.0 == unit_id {
                    purge_stale(q, tick);
                    q.truncate(1);
                    return !q.is_empty();
                }
                true
            });
        }
        QueueMode::Append => {}
    }
}

/// Remembers what each unit was ordered to aim each of its abilities and items at, for a cast
/// or a use whose log leaves it out: Dota's names a creep by its kind alone.
#[derive(Default)]
pub(super) struct RecentAimTracker {
    state: RefCell<AimState>,
    /// Who chose the other ward of a Ward Dispenser this tick.
    switched_wards: Vec<EntityId>,
}

impl RecentAimTracker {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        let state = self.state.borrow();
        state.queued.is_empty() && state.superseded.is_empty() && state.last_used.is_empty()
    }

    /// Takes in the `orders` given since the view `before`. A slot is looked up as it was then:
    /// what an order uses up is gone from its slot in `view`, at the end of the tick. A unit that
    /// has just come into the match has no earlier slots.
    pub(super) fn observe_orders(
        &mut self,
        tick: u32,
        (before, view): (Option<&WorldView>, &WorldView),
        orders: &[SlotOrder],
    ) {
        self.switched_wards.clear();
        let mut state_ref = self.state.borrow_mut();
        let state = &mut *state_ref;
        for slot_order in orders {
            let dotaoss_proto::RecordedOrder::Unit { unit, order, queue } = slot_order.order else {
                continue;
            };
            let actor = unit.or_else(|| view.player(slot_order.slot).and_then(|p| p.unit));
            let Some(unit) = actor.and_then(|id| {
                before
                    .and_then(|before| before.unit(id))
                    .or_else(|| view.unit(id))
            }) else {
                continue;
            };
            if matches!(order, Order::SwitchWard { .. }) {
                self.switched_wards.push(unit.id);
                continue;
            }
            if replaces_action_queue(order) {
                replace_pending_aims(state, unit.id, queue, tick);
            }
            let (with, target) = match order {
                Order::Cast { slot, target } => (ability_button(unit, slot), target),
                Order::Use { slot, target } => (item_button(unit, slot), target),
                _ => continue,
            };
            if let Some(with) = with {
                let key = (unit.id, with);
                let q = state.queued.entry(key).or_default();
                purge_stale(q, tick);
                match queue {
                    QueueMode::Now => {
                        state.superseded.remove(&key);
                        q.clear();
                        q.push_back((tick, target.into()));
                    }
                    QueueMode::Append | QueueMode::ReplaceQueued => {
                        if q.len() < MAX_QUEUED_AIMS {
                            q.push_back((tick, target.into()));
                        }
                    }
                }
            }
        }
        state.queued.retain(|_, q| {
            purge_stale(q, tick);
            !q.is_empty()
        });
        state
            .superseded
            .retain(|_, (t, _)| tick.saturating_sub(*t) <= AIM_STALE_TICKS);
        state
            .last_used
            .retain(|_, (t, _)| tick.saturating_sub(*t) <= AIM_STALE_TICKS);
    }

    pub(super) fn take(&self, tick: u32, caster: EntityId, with: Inflictor) -> Aim {
        let mut state = self.state.borrow_mut();
        let key = (caster, with);
        if let Some(q) = state.queued.get_mut(&key) {
            purge_stale(q, tick);
            let found = q.pop_front().map(|(_, aim)| aim);
            if q.is_empty() {
                state.queued.remove(&key);
            }
            if let Some(aim) = found {
                state.superseded.remove(&key);
                state.last_used.insert(key, (tick, aim));
                return aim;
            }
        }
        if let Some((ordered, aim)) = state.superseded.remove(&key)
            && tick.saturating_sub(ordered) <= AIM_STALE_TICKS
        {
            state.last_used.insert(key, (tick, aim));
            return aim;
        }
        state
            .last_used
            .get(&key)
            .filter(|&&(used_at, _)| tick.saturating_sub(used_at) <= AIM_STALE_TICKS)
            .map_or(Aim::default(), |&(_, aim)| aim)
    }

    /// Whether Dota logged a use where a player only chose the other ward of a Ward Dispenser.
    pub(super) fn only_switched_wards(&self, event: &EventKind) -> bool {
        matches!(
            event,
            EventKind::ItemUsed {
                caster: Some(user),
                item: ItemId::WARD_DISPENSER,
                ..
            } if self.switched_wards.contains(user)
        )
    }
}

/// Priority tier matching `dotaoss_server::game::perspective::event_priority`.
const fn event_priority(event: &EventKind) -> u8 {
    match event {
        EventKind::StructureDestroyed { .. }
        | EventKind::BossFell { .. }
        | EventKind::MegaCreeps { .. }
        | EventKind::BoughtBack { .. }
        | EventKind::Died { .. } => 0,
        EventKind::ItemBought { .. }
        | EventKind::LevelUp { .. }
        | EventKind::Captured { .. }
        | EventKind::ShrineActivated { .. }
        | EventKind::Teleported { .. }
        | EventKind::RuneActivated { .. }
        | EventKind::RuneBottled { .. }
        | EventKind::RuneDenied { .. }
        | EventKind::LotusPlucked { .. }
        | EventKind::BossRoared { .. }
        | EventKind::Paid { .. } => 1,
        EventKind::AbilityCast { .. }
        | EventKind::ItemUsed { .. }
        | EventKind::ItemDestroyed { .. }
        | EventKind::ItemPlaced { .. }
        | EventKind::ItemTaken { .. }
        | EventKind::Landed { .. }
        | EventKind::TreeFelled { .. }
        | EventKind::TreeGrew { .. }
        | EventKind::PositionDiscontinuity { .. }
        | EventKind::Proc { .. }
        | EventKind::GateWarped { .. } => 2,
        EventKind::Damaged { .. }
        | EventKind::Healed { .. }
        | EventKind::AttackLaunched { .. }
        | EventKind::Missed { .. } => 3,
        EventKind::ProjectileLaunched { .. }
        | EventKind::ProjectileEnded { .. }
        | EventKind::UnitSpawned { .. }
        | EventKind::UnitRespawned { .. } => 4,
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

const HOOK_TETHER_IDX_BASE: u32 = 300_000;
const MAX_ACTIVE_HOOKS: usize = 16;
const MAX_HOOK_LIFETIME_TICKS: u32 = 120;

#[derive(Clone, Copy)]
struct ActiveMeatHook {
    id: EntityId,
    owner: EntityId,
    projectile: Option<EntityId>,
    from: Vec2,
    aim: Vec2,
    head: Vec2,
    returning: bool,
    caught: Option<EntityId>,
    was_caught: bool,
    start_tick: u32,
}

/// Tracks Meat Hook from its cast, network flight and catch as one continuous tether.
#[derive(Default)]
pub(super) struct MeatHookTetherTracker {
    next_seq: u32,
    hooks: Vec<ActiveMeatHook>,
}

#[allow(
    clippy::float_arithmetic,
    reason = "converting brads facing / target vector into bounded world-unit aim point"
)]
fn hook_aim_endpoint(from: Vec2, target: Option<Vec2>, facing: Angle, range: i32) -> Vec2 {
    let from_x = f64::from(from.x.raw) / f64::from(Fixed::ONE.raw);
    let from_y = f64::from(from.y.raw) / f64::from(Fixed::ONE.raw);
    let (ux, uy) = if let Some(pt) = target {
        let dx = f64::from(pt.x.raw - from.x.raw);
        let dy = f64::from(pt.y.raw - from.y.raw);
        let dist = dx.hypot(dy);
        if dist > 1.0 {
            (dx / dist, dy / dist)
        } else {
            let rad = f64::from(facing.brads) * std::f64::consts::TAU / 65536.0;
            (rad.cos(), rad.sin())
        }
    } else {
        let rad = f64::from(facing.brads) * std::f64::consts::TAU / 65536.0;
        (rad.cos(), rad.sin())
    };
    let reach = f64::from(range.max(100));
    let ax = (from_x + ux * reach).clamp(0.0, 18432.0);
    let ay = (from_y + uy * reach).clamp(0.0, 18432.0);
    Vec2 {
        x: Fixed {
            raw: (ax * f64::from(Fixed::ONE.raw)).round() as i32,
        },
        y: Fixed {
            raw: (ay * f64::from(Fixed::ONE.raw)).round() as i32,
        },
    }
}

impl MeatHookTetherTracker {
    fn alloc_id(&mut self) -> EntityId {
        let idx = HOOK_TETHER_IDX_BASE.saturating_add(self.next_seq);
        self.next_seq = self.next_seq.wrapping_add(1);
        EntityId::new(idx, 1)
    }

    /// Updates active Meat Hook trajectories from this tick's casts and catch modifiers,
    /// appending per-viewer `TetherView` rows onto `out_tethers`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step(
        &mut self,
        tick: u32,
        dt_ticks: u32,
        view: &WorldView,
        events: &[EventKind],
        meat_hook_caught: &[(EntityId, EntityId)],
        point_seen: &dyn Fn(Vec2) -> SeenBy,
        out_tethers: &mut Vec<TetherView>,
    ) {
        self.ingest_casts(tick, view, events);
        self.ingest_projectiles(tick, view, events);
        self.ingest_catches(tick, view, meat_hook_caught);
        self.advance_hooks(tick, dt_ticks, view, meat_hook_caught);
        self.project_tethers(view, point_seen, out_tethers);
    }

    fn ingest_casts(&mut self, tick: u32, view: &WorldView, events: &[EventKind]) {
        for ev in events {
            let EventKind::AbilityCast {
                caster,
                ability: AbilityId::MEAT_HOOK,
                point,
                facing,
                ..
            } = *ev
            else {
                continue;
            };
            let Some(owner) = view.unit(caster) else {
                continue;
            };
            let aim = hook_aim_endpoint(
                owner.pos,
                point,
                facing.unwrap_or(owner.facing),
                hook_range(owner),
            );
            if let Some(hook) = self
                .hooks
                .iter_mut()
                .find(|hook| hook.owner == caster && hook.projectile.is_some())
            {
                hook.aim = aim;
                continue;
            }
            self.hooks.retain(|h| h.owner != caster);
            if self.hooks.len() >= MAX_ACTIVE_HOOKS {
                self.hooks.remove(0);
            }
            let id = self.alloc_id();
            self.hooks.push(ActiveMeatHook {
                id,
                owner: caster,
                projectile: None,
                from: owner.pos,
                aim,
                head: owner.pos,
                returning: false,
                caught: None,
                was_caught: false,
                start_tick: tick,
            });
        }
    }

    fn ingest_projectiles(&mut self, tick: u32, view: &WorldView, events: &[EventKind]) {
        for shot in &view.projectiles {
            if shot.inflictor != Some(Inflictor::Ability(AbilityId::MEAT_HOOK)) || shot.homing {
                continue;
            }
            let Some(owner) = shot.source.and_then(|id| view.unit(id)) else {
                continue;
            };
            if let Some(hook) = self.hooks.iter_mut().find(|hook| hook.owner == owner.id) {
                hook.projectile = Some(shot.id);
                continue;
            }
            let from = events
                .iter()
                .find_map(|event| match *event {
                    EventKind::ProjectileLaunched { missile, from, .. } if missile == shot.id => {
                        Some(from)
                    }
                    _ => None,
                })
                .unwrap_or(owner.pos);
            if self.hooks.len() >= MAX_ACTIVE_HOOKS {
                self.hooks.remove(0);
            }
            self.hooks.push(ActiveMeatHook {
                id: shot.id,
                owner: owner.id,
                projectile: Some(shot.id),
                from,
                aim: hook_aim_endpoint(from, None, shot.facing, hook_range(owner)),
                head: shot.pos,
                returning: false,
                caught: None,
                was_caught: false,
                start_tick: tick,
            });
        }
    }

    fn ingest_catches(
        &mut self,
        tick: u32,
        view: &WorldView,
        meat_hook_caught: &[(EntityId, EntityId)],
    ) {
        for &(caught_eid, owner_eid) in meat_hook_caught {
            if let Some(existing) = self.hooks.iter_mut().find(|h| h.owner == owner_eid) {
                existing.returning = true;
                existing.caught = Some(caught_eid);
                existing.was_caught = true;
                continue;
            }
            let (Some(owner), Some(victim)) = (view.unit(owner_eid), view.unit(caught_eid)) else {
                continue;
            };
            if self.hooks.len() >= MAX_ACTIVE_HOOKS {
                self.hooks.remove(0);
            }
            let id = self.alloc_id();
            self.hooks.push(ActiveMeatHook {
                id,
                owner: owner_eid,
                projectile: None,
                from: owner.pos,
                aim: victim.pos,
                head: victim.pos,
                returning: true,
                caught: Some(caught_eid),
                was_caught: true,
                start_tick: tick,
            });
        }
    }

    fn advance_hooks(
        &mut self,
        tick: u32,
        dt_ticks: u32,
        view: &WorldView,
        meat_hook_caught: &[(EntityId, EntityId)],
    ) {
        let step_raw =
            (i64::from(rules::HOOK_SPEED) * i64::from(Fixed::ONE.raw) * i64::from(dt_ticks.max(1))
                / i64::from(rules::TICKS_PER_SECOND))
            .clamp(1, i64::from(i32::MAX)) as i32;
        let step = Fixed { raw: step_raw };

        self.hooks.retain_mut(|hook| {
            if tick.saturating_sub(hook.start_tick) > MAX_HOOK_LIFETIME_TICKS {
                return false;
            }
            if view.unit(hook.owner).is_none() {
                return false;
            }
            if let Some(&(caught_eid, _)) = meat_hook_caught.iter().find(|&&(_, o)| o == hook.owner)
            {
                let Some(victim) = view.unit(caught_eid) else {
                    return false;
                };
                hook.returning = true;
                hook.caught = Some(caught_eid);
                hook.was_caught = true;
                hook.head = victim.pos;
                return true;
            }
            if hook.was_caught {
                return false;
            }
            if !hook.returning {
                if let Some(shot) = hook.projectile.and_then(|id| {
                    let index = view.projectiles.binary_search_by_key(&id, |p| p.id).ok()?;
                    view.projectiles.get(index)
                }) {
                    hook.head = shot.pos;
                    return true;
                }
                hook.head = dotaoss_core::move_towards(hook.head, hook.aim, step);
                if hook.head == hook.aim {
                    hook.returning = true;
                }
                true
            } else {
                hook.head = dotaoss_core::move_towards(hook.head, hook.from, step);
                hook.head != hook.from
            }
        });
    }

    fn project_tethers(
        &self,
        view: &WorldView,
        point_seen: &dyn Fn(Vec2) -> SeenBy,
        out_tethers: &mut Vec<TetherView>,
    ) {
        let speed = Fixed::from_int(rules::HOOK_SPEED);
        for hook in &self.hooks {
            let Some(owner) = view.unit(hook.owner) else {
                continue;
            };
            let cast_direction = dotaoss_core::facing_towards(hook.from, hook.aim);
            let owner_seen = owner.seen_by.unwrap_or(SeenBy {
                radiant: true,
                dire: true,
            });
            let head_seen = point_seen(hook.head);
            for viewer in [Team::Radiant, Team::Dire] {
                let own = owner.team == viewer;
                let sees_source = own || owner_seen.by(viewer);
                let sees_head = own || head_seen.by(viewer);
                let caught_visible = hook.caught.filter(|&cid| {
                    view.unit(cid).is_some_and(|u| {
                        u.team == viewer || u.seen_by.is_some_and(|s| s.by(viewer))
                    })
                });
                let head = sees_head.then_some(TetherHead {
                    cast_direction,
                    speed,
                    returning: hook.returning,
                    caught: caught_visible,
                    origin: (own || (sees_source && owner.pos == hook.from)).then_some(hook.from),
                });
                let spans = if own {
                    vec![TetherSpan {
                        start: owner.pos,
                        end: hook.head,
                        reaches_source: true,
                        reaches_head: true,
                    }]
                } else {
                    dotaoss_core::vision::visible_tether_spans(
                        owner.pos,
                        hook.head,
                        sees_source,
                        sees_head,
                        |pos| point_seen(pos).by(viewer),
                    )
                };
                if !sees_source && head.is_none() && spans.is_empty() {
                    continue;
                }
                out_tethers.push(TetherView {
                    id: hook.id,
                    inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
                    viewer,
                    source: sees_source.then_some(hook.owner),
                    head,
                    spans,
                });
            }
        }
        out_tethers.sort_unstable_by_key(|t| t.id);
        out_tethers.truncate(MAX_TETHERS);
    }
}

fn hook_range(owner: &UnitView) -> i32 {
    owner
        .abilities
        .iter()
        .find(|ability| ability.id == AbilityId::MEAT_HOOK)
        .and_then(|ability| ability.range())
        .filter(|&range| range > 0)
        .map_or(rules::HOOK_RANGE, i32::from)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use dotaoss_proto::UnitKind;

    pub(in crate::convert) fn minimal_unit(id: EntityId) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            barriers: Vec::new(),
            id,
            kind: UnitKind::CreepMelee,
            team: Team::Radiant,
            pos: Vec2::from_ints(5000, 5000),
            facing: dotaoss_proto::Angle::default(),
            hp: 500,
            max_hp: 500,
            mana: 0,
            max_mana: 0,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: dotaoss_proto::GameSpan::from_millis(1700),
            attack_point: dotaoss_proto::GameSpan::from_millis(300),
            attack_speed: Fixed::from_int(100),
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            statuses: dotaoss_proto::StatusFlags::default(),
            attributes: dotaoss_proto::Attributes::ZERO,
            primary: None,
            hero: None,
            owner: None,
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            seen_by: Some(SeenBy {
                radiant: true,
                dire: true,
            }),
            hit_health: None,
            vision_grant: None,
            gathering: None,
            lit_for: None,
            forced: None,
            creep_tier: None,
            action: None,
            host: None,
            look: 0,
            upgrades: dotaoss_proto::UnitUpgrades::default(),
            is_illusion: false,
            neutral: None,
            template: None,
            summoned_by: None,
            own: Some(dotaoss_proto::OwnUnitView {
                vision_radius: Fixed::from_int(800),
                true_sight_radius: Fixed::ZERO,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn melee_attack_tracker_emits_attack_launched_in_entity_id_order() {
        let ids = [
            EntityId::new(30, 0),
            EntityId::new(5, 0),
            EntityId::new(100, 0),
            EntityId::new(12, 0),
            EntityId::new(1, 0),
        ];
        let mut view = WorldView::default();
        let mut sorted_units: Vec<UnitView> = ids.iter().copied().map(minimal_unit).collect();
        sorted_units.sort_unstable_by_key(|u| u.id);
        view.units = sorted_units;

        let aggro = AggroTracker::default();
        let mut tracker = MeleeAttackTracker::default();

        let mut initial = FxHashMap::default();
        for &id in &ids {
            initial.insert(id, 1.0_f32);
        }
        let mut events = Vec::new();
        tracker.detect(&mut view, &initial, |_| None, &aggro, &mut events);
        assert!(events.is_empty());

        let mut advanced = FxHashMap::default();
        for &id in &ids {
            advanced.insert(id, 2.0_f32);
        }
        tracker.detect(&mut view, &advanced, |_| None, &aggro, &mut events);

        let attackers: Vec<EntityId> = events
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::AttackLaunched { attacker, .. } => Some(attacker),
                _ => None,
            })
            .collect();
        let mut expected = ids.to_vec();
        expected.sort_unstable();
        assert_eq!(attackers, expected);
    }

    /// A strike of the tick before the view's.
    const STRUCK_BETWEEN_VIEWS: f32 = 1.97;

    /// The strikes told once `attacker` has struck again, among what else happened.
    fn strike_among(
        view: &mut WorldView,
        attacker: EntityId,
        struck: f32,
        mut events: Vec<EventKind>,
    ) -> Vec<EventKind> {
        let aggro = AggroTracker::default();
        let mut tracker = MeleeAttackTracker::default();
        let at = |secs: f32| FxHashMap::from_iter([(attacker, secs)]);
        let skipped_tick = |secs: f32| (secs == STRUCK_BETWEEN_VIEWS).then_some(59);
        tracker.detect(view, &at(1.0), skipped_tick, &aggro, &mut Vec::new());
        tracker.detect(view, &at(struck), skipped_tick, &aggro, &mut events);
        events
    }

    fn blow(source: EntityId, target: EntityId) -> EventKind {
        EventKind::Damaged {
            source: Some(source),
            inflictor: None,
            target,
            amount: 60,
            kind: DamageKind::Physical,
            removal: false,
            critical: false,
        }
    }

    #[test]
    fn a_strike_that_kills_is_told_at_the_unit_it_killed() {
        let (attacker, bystander, slain) = (
            EntityId::new(1, 0),
            EntityId::new(2, 0),
            EntityId::new(3, 0),
        );
        let mut other = minimal_unit(bystander);
        other.team = Team::Dire;
        // The slain unit is in the view no longer.
        let mut view = WorldView {
            units: vec![minimal_unit(attacker), other],
            ..WorldView::default()
        };
        assert_eq!(
            strike_among(&mut view, attacker, 2.0, vec![blow(attacker, slain)]),
            [
                EventKind::AttackLaunched {
                    attacker,
                    target: Some(slain)
                },
                blow(attacker, slain)
            ]
        );
    }

    #[test]
    fn a_strike_between_two_views_is_told_at_its_own_tick() {
        let (attacker, struck) = (EntityId::new(1, 0), EntityId::new(2, 0));
        let mut view = WorldView {
            units: vec![minimal_unit(attacker), minimal_unit(struck)],
            ..WorldView::default()
        };
        assert_eq!(
            strike_among(
                &mut view,
                attacker,
                STRUCK_BETWEEN_VIEWS,
                vec![blow(attacker, struck)]
            ),
            [blow(attacker, struck)]
        );
        assert_eq!(
            view.skipped_ticks,
            [dotaoss_proto::SkippedTick {
                tick: dotaoss_proto::Tick::new(59),
                events: vec![EventKind::AttackLaunched {
                    attacker,
                    target: Some(struck)
                }],
            }]
        );
    }

    #[test]
    fn a_miss_names_who_swung_and_dealt_no_blow() {
        let [first, second, evader] = [1, 2, 3].map(|index| EntityId::new(index, 0));
        let miss = |source| EventKind::Missed {
            source,
            target: evader,
        };
        let told = |swings: &[EntityId], mut events: Vec<EventKind>| {
            let swings = swings.iter().map(|&attacker| (attacker, evader));
            name_who_missed(swings, &mut events);
            events
        };
        assert_eq!(told(&[first], vec![miss(None)]), [miss(Some(first))]);
        let landed = blow(first, evader);
        assert_eq!(
            told(&[first, second], vec![landed.clone(), miss(None)]),
            [landed, miss(Some(second))]
        );
        // Either may be the one that missed.
        assert_eq!(told(&[first, second], vec![miss(None)]), [miss(None)]);
    }

    #[cfg(feature = "viewer")]
    #[test]
    fn lifecycle_tracker_emits_unit_death_pose_in_entity_id_order() {
        let ids = [
            EntityId::new(30, 0),
            EntityId::new(5, 0),
            EntityId::new(100, 0),
            EntityId::new(12, 0),
            EntityId::new(1, 0),
        ];
        let mut first = WorldView::default();
        let mut units: Vec<UnitView> = ids.iter().copied().map(minimal_unit).collect();
        units.sort_unstable_by_key(|u| u.id);
        first.units = units;

        let mut tracker = LifecycleAndJumpTracker::default();
        let mut events = Vec::new();
        tracker.step(&first, 1.0 / 30.0, |_| EntityFate::Dead, &mut events);
        assert!(events.is_empty());

        let empty = WorldView::default();
        events.extend(
            ids.iter()
                .copied()
                .map(|unit| EventKind::StructureDestroyed {
                    unit,
                    team: Team::Radiant,
                    kind: UnitKind::Tower,
                    lane: None,
                    tier: None,
                    ranged: None,
                }),
        );
        tracker.step(&empty, 1.0 / 30.0, |_| EntityFate::Dead, &mut events);

        let died: Vec<EntityId> = events
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::Died {
                    unit,
                    pose: Some(_),
                    ..
                } => Some(unit),
                _ => None,
            })
            .collect();
        let mut expected = ids.to_vec();
        expected.sort_unstable();
        assert_eq!(died, expected);
    }

    #[test]
    fn melee_targetable_skips_invisible_for_neutrals_and_ethereal_unless_pierce_the_veil() {
        let mut neutral = minimal_unit(EntityId::new(1, 0));
        neutral.kind = UnitKind::CreepNeutral;
        neutral.team = Team::Neutral;
        let mut invis = minimal_unit(EntityId::new(2, 0));
        invis.team = Team::Radiant;
        invis.statuses.bits = StatusFlags::INVISIBLE;
        assert!(!melee_targetable_by(&neutral, &invis));

        let mut melee_hero = minimal_unit(EntityId::new(3, 0));
        melee_hero.kind = UnitKind::Hero;
        melee_hero.team = Team::Radiant;
        let mut ethereal = minimal_unit(EntityId::new(4, 0));
        ethereal.team = Team::Dire;
        ethereal.statuses.bits = StatusFlags::ETHEREAL;
        assert!(!melee_targetable_by(&melee_hero, &ethereal));

        melee_hero.effects.push(dotaoss_proto::EffectView {
            id: EffectId::PIERCE_THE_VEIL,
            key: 1,
            time: None,
            stacks: None,
            caster: Some(melee_hero.id),
            inflictor: Some(Inflictor::Ability(AbilityId::PIERCE_THE_VEIL)),
            effective_controls: 0,
        });
        assert!(melee_targetable_by(&melee_hero, &ethereal));
    }
}

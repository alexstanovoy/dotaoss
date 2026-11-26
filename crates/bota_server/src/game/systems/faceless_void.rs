//! Faceless Void (`npc_dota_hero_faceless_void`):
//! - Q — Time Walk (`faceless_void_time_walk`) + Scepter Reverse Time Walk (`faceless_void_time_walk_reverse`)
//! - W — Time Dilation (`faceless_void_time_dilation`) + Shard self buff
//! - E — Time Lock (`faceless_void_time_lock`)
//! - Innate — Distortion Field (`faceless_void_distortion_field`)
//! - R — Chronosphere (`faceless_void_chronosphere`)

use bota_core::heroes::faceless_void::data::{
    FACELESS_VOID_CHRONOSPHERE, FACELESS_VOID_DISTORTION_FIELD, FACELESS_VOID_TIME_DILATION,
    FACELESS_VOID_TIME_LOCK, FACELESS_VOID_TIME_WALK, FACELESS_VOID_TIME_WALK_REVERSE,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, Odds, StatDelta, move_towards, point_ahead,
    point_along, rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, SlotId, Target,
    Team, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    Entity, InstantAttackSpec, Landed, PseudoRandom, Purpose, RemovalReason, World, wire_id,
};

/// PRD slot index for Time Lock (disjoint from Spirit Breaker's 241).
const TIME_LOCK_PRD_PLACE: usize = 242;
/// Bounded cap on concurrent Time Walk dashes.
const MAX_TIME_WALK_DASHES: usize = 16;
/// Bounded cap on Reverse Time Walk return anchors.
const MAX_REVERSE_ANCHORS: usize = 16;
/// Bounded cap on tracked Time Walk damage history entries across a match.
const MAX_DAMAGE_HISTORY: usize = 256;
/// Maximum ticks of damage history retained (2.5s L10L talent + 5 ticks margin).
const MAX_BACKTRACK_WINDOW_TICKS: u32 = 80;
/// Scepter Reverse Time Walk cast window (1.5s = 45 ticks per 7.42 live replays).
const REVERSE_WINDOW_TICKS: u32 = 45;
/// Bounded cap on pending delayed Time Lock follow-up attacks.
const MAX_DELAYED_TIME_LOCKS: usize = 32;
/// Maximum chained Time Lock proc depth to prevent unbounded recursion.
const MAX_TIME_LOCK_CHAIN_DEPTH: u8 = 4;
/// Bounded cap on active Chronosphere domes.
const MAX_CHRONOSPHERES: usize = 8;

/// One damage instance recorded for Time Walk backtracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeWalkDamage {
    pub unit: Entity,
    pub tick: u32,
    pub amount: i32,
}

state_hash!(TimeWalkDamage { unit, tick, amount });

/// An in-flight Time Walk or Reverse Time Walk invulnerable dash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeWalkDash {
    pub unit: Entity,
    pub origin: Vec2,
    pub dest: Vec2,
    pub speed_per_tick: Fixed,
    pub scepter_aoe: i32,
    pub grant_reverse: bool,
    pub reverse: bool,
}

state_hash!(TimeWalkDash {
    unit,
    origin,
    dest,
    speed_per_tick,
    scepter_aoe,
    grant_reverse,
    reverse
});

/// Stored origin for casting Scepter Reverse Time Walk within the return window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReverseTimeWalkAnchor {
    pub unit: Entity,
    pub origin: Vec2,
    pub expires_tick: u32,
}

state_hash!(ReverseTimeWalkAnchor {
    unit,
    origin,
    expires_tick
});

/// Per-unit cooldown recovery slowdown tracker for Time Dilation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeDilationTracker {
    unit: Entity,
    params: TimeDilationParams,
    accum: u16,
}

state_hash!(TimeDilationTracker {
    unit,
    params,
    accum
});

/// Pending delayed instant attack triggered by a Time Lock bash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DelayedTimeLock {
    pub attacker: Entity,
    pub target: Entity,
    pub trigger_tick: u32,
    pub depth: u8,
}

state_hash!(DelayedTimeLock {
    attacker,
    target,
    trigger_tick,
    depth
});

/// Active Chronosphere dome freezing all non-exempt units and hastening the caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChronosphereDome {
    pub caster: Entity,
    pub owner_slot: Option<SlotId>,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub vision_radius: i32,
    pub bonus_as: i16,
    pub expires_tick: u32,
}

state_hash!(ChronosphereDome {
    caster,
    owner_slot,
    team,
    center,
    radius,
    vision_radius,
    bonus_as,
    expires_tick
});

/// Match-scoped Faceless Void runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FacelessVoidState {
    pub damage_history: Vec<TimeWalkDamage>,
    pub dashes: Vec<TimeWalkDash>,
    pub reverse_anchors: Vec<ReverseTimeWalkAnchor>,
    pub dilations: Vec<TimeDilationTracker>,
    pub delayed_locks: Vec<DelayedTimeLock>,
    pub chronospheres: Vec<ChronosphereDome>,
}

impl FacelessVoidState {
    pub fn is_empty(&self) -> bool {
        self.damage_history.is_empty()
            && self.dashes.is_empty()
            && self.reverse_anchors.is_empty()
            && self.dilations.is_empty()
            && self.delayed_locks.is_empty()
            && self.chronospheres.is_empty()
    }
}

impl StateHash for FacelessVoidState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.is_empty() {
            return;
        }
        fnv.u8(0x71);
        self.damage_history.state_hash(fnv);
        self.dashes.state_hash(fnv);
        self.reverse_anchors.state_hash(fnv);
        self.dilations.state_hash(fnv);
        self.delayed_locks.state_hash(fnv);
        self.chronospheres.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for FacelessVoidState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            damage_history: vec![TimeWalkDamage {
                unit: crate::engine::Specimen::high(),
                tick: 10,
                amount: 120,
            }],
            dashes: vec![TimeWalkDash {
                unit: crate::engine::Specimen::high(),
                origin: Vec2::from_ints(100, 100),
                dest: Vec2::from_ints(700, 100),
                speed_per_tick: Fixed::from_int(100),
                scepter_aoe: 325,
                grant_reverse: true,
                reverse: false,
            }],
            reverse_anchors: vec![ReverseTimeWalkAnchor {
                unit: crate::engine::Specimen::high(),
                origin: Vec2::from_ints(100, 100),
                expires_tick: 60,
            }],
            dilations: vec![TimeDilationTracker {
                unit: crate::engine::Specimen::low(),
                params: TimeDilationParams {
                    dur: 180,
                    ms_slow_per: 7,
                    as_slow_per: 7,
                    cd_slow_pct: 60,
                    dps_per: 12,
                },
                accum: 40,
            }],
            delayed_locks: vec![DelayedTimeLock {
                attacker: crate::engine::Specimen::high(),
                target: crate::engine::Specimen::low(),
                trigger_tick: 22,
                depth: 1,
            }],
            chronospheres: vec![ChronosphereDome {
                caster: crate::engine::Specimen::high(),
                owner_slot: Some(SlotId(0)),
                team: Team::Radiant,
                center: Vec2::from_ints(500, 500),
                radius: 500,
                vision_radius: 475,
                bonus_as: 80,
                expires_tick: 150,
            }],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TimeDilationParams {
    dur: u32,
    ms_slow_per: i32,
    as_slow_per: i32,
    cd_slow_pct: u8,
    dps_per: i32,
}

state_hash!(TimeDilationParams {
    dur,
    ms_slow_per,
    as_slow_per,
    cd_slow_pct,
    dps_per
});

impl TimeDilationParams {
    fn delta(self, stacks: i32) -> StatDelta {
        StatDelta {
            move_speed_pct: -((self.ms_slow_per * stacks) as i16),
            attack_speed: -((self.as_slow_per * stacks) as i16),
            ..StatDelta::ZERO
        }
    }
}

impl World {
    /// Q — Time Walk: invulnerable directional dash backtracking damage taken in the last 2.0s
    /// (+0.5s with L10L talent). Aghanim's Scepter applies Time Lock in 325 AoE on landing and
    /// opens a 1.5s window to cast Reverse Time Walk.
    pub(crate) fn cast_time_walk(&mut self, fv: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, _side)) = self.validate_point_cast(fv, Ab::TIME_WALK, target, None)
        else {
            return false;
        };
        let d = &FACELESS_VOID_TIME_WALK;
        let max_range = self.reach_of(fv, self.ab_int(fv, d, "range", lvl));
        let speed = self.ab_int(fv, d, "speed", lvl).max(1);
        let backtrack_ticks = self.ab_ticks(fv, d, "backtrack_duration", lvl);
        let scepter_aoe = self.ab_int(fv, d, "radius", lvl);
        let grant_reverse = self.has_scepter(fv);

        let aim = if to == from {
            let facing = self
                .transform
                .get(fv)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, Fixed::from_int(max_range))
        } else if from.within(to, r::units(max_range)) {
            to
        } else {
            point_along(from, to, r::units(max_range))
        };
        let dest = self.resolve_landing_for(fv, aim).at;
        self.backtrack_time_walk_damage(fv, backtrack_ticks);
        self.start_time_walk_dash(
            fv,
            from,
            dest,
            speed,
            scepter_aoe,
            grant_reverse,
            false,
            Ab::TIME_WALK,
        );
        true
    }

    fn backtrack_time_walk_damage(&mut self, fv: Entity, backtrack_ticks: u32) {
        let cutoff = self.tick.saturating_sub(backtrack_ticks);
        let mut backtracked = 0i32;
        self.faceless_void.damage_history.retain(|entry| {
            if entry.unit == fv {
                if entry.tick >= cutoff {
                    backtracked = backtracked.saturating_add(entry.amount);
                }
                false
            } else {
                true
            }
        });
        if backtracked > 0
            && !self.has_effect(fv, Ef::ICE_BLAST)
            && let (Some(hp), Some(st)) = (self.health.get_mut(fv), self.stats.get(fv))
        {
            let before = hp.hp;
            hp.hp = (hp.hp + Fixed::from_int(backtracked)).min(st.max_hp);
            let restored = (hp.hp - before).to_int();
            if restored > 0 {
                self.tell_healed((fv, Inflictor::Ability(Ab::TIME_WALK)), fv, restored, 0);
            }
        }
    }

    /// D (Scepter) — Reverse Time Walk: dashes back to the previous Time Walk origin while
    /// invulnerable. Requires an active Reverse Time Walk window.
    pub(crate) fn cast_time_walk_reverse(&mut self, fv: Entity) -> bool {
        if !self.alive(fv) || !self.has_scepter(fv) {
            return false;
        }
        let Some(pos) = self
            .faceless_void
            .reverse_anchors
            .iter()
            .position(|a| a.unit == fv && a.expires_tick >= self.tick)
        else {
            return false;
        };
        let anchor = self.faceless_void.reverse_anchors.remove(pos);
        self.remove_modifiers_where(fv, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::TIME_WALK_REVERSE_READY
        });
        let Some(from) = self.pos(fv) else {
            return false;
        };
        let speed = self
            .ab_int(fv, &FACELESS_VOID_TIME_WALK_REVERSE, "speed", 0)
            .max(1);
        let dest = self.resolve_landing_for(fv, anchor.origin).at;
        self.start_time_walk_dash(fv, from, dest, speed, 0, false, true, Ab::TIME_WALK_REVERSE);
        true
    }

    pub(super) fn drop_reverse_time_walk(&mut self, unit: Entity) {
        if let Some(index) = self
            .faceless_void
            .reverse_anchors
            .iter()
            .position(|anchor| anchor.unit == unit)
        {
            self.faceless_void.reverse_anchors.remove(index);
            self.remove_modifiers_where(unit, RemovalReason::Expired, |held| {
                held.kind.effect_id() == Ef::TIME_WALK_REVERSE_READY
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_time_walk_dash(
        &mut self,
        fv: Entity,
        origin: Vec2,
        dest: Vec2,
        speed: i32,
        scepter_aoe: i32,
        grant_reverse: bool,
        reverse: bool,
        ability: Ab,
    ) {
        self.disjoint(fv);
        self.cancel_action(fv);
        self.order_cast_off(fv);
        let invuln = Mk::StatMod {
            effect: Ef::TIME_WALK,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::INVULNERABLE.and(ModFlags::PHASED),
        };
        self.apply_ability_mod(fv, invuln, Some(fv), ability, Some(60));
        self.faceless_void.dashes.retain(|d| d.unit != fv);
        if self.faceless_void.dashes.len() >= MAX_TIME_WALK_DASHES {
            self.faceless_void.dashes.remove(0);
        }
        self.faceless_void.dashes.push(TimeWalkDash {
            unit: fv,
            origin,
            dest,
            speed_per_tick: Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32),
            scepter_aoe,
            grant_reverse,
            reverse,
        });
        self.refresh_stats_of(fv);
    }

    /// W — Time Dilation: slows enemy ability cooldown recovery and deals Magical DoT + MS/AS
    /// slow scaling with each ability currently on cooldown. Aghanim's Shard grants the caster
    /// a self MS/AS buff for affected cooldowns.
    pub(crate) fn cast_time_dilation(&mut self, fv: Entity, lvl: usize) -> bool {
        let Some(origin) = self.pos(fv) else {
            return false;
        };
        if !self.alive(fv) {
            return false;
        }
        let d = &FACELESS_VOID_TIME_DILATION;
        let radius = self.ab_int(fv, d, "radius", lvl);
        let params = TimeDilationParams {
            dur: self.ab_ticks(fv, d, "duration", lvl),
            ms_slow_per: self.ab_int(fv, d, "slow", lvl).max(0),
            as_slow_per: self.ab_int(fv, d, "attack_slow", lvl).max(0),
            cd_slow_pct: self.ab_int(fv, d, "cooldown_percentage", lvl).clamp(0, 99) as u8,
            dps_per: self.ab_int(fv, d, "damage_per_stack", lvl).max(0),
        };
        let mut stacks = 0i32;
        for target in self.enemies_in_radius(fv, origin, radius, true) {
            stacks += self.apply_time_dilation_target(fv, target, params);
        }
        if self.ab_int(fv, d, "self_buff", lvl) > 0 && stacks > 0 {
            let self_ms = self.ab_int(fv, d, "self_movespeed_tooltip", lvl);
            let self_as = self.ab_int(fv, d, "self_attackspeed_tooltip", lvl);
            let self_buff = Mk::StatMod {
                effect: Ef::TIME_DILATION_SELFBUFF,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: (self_ms * stacks).min(i32::from(i16::MAX)) as i16,
                    attack_speed: (self_as * stacks).min(i32::from(i16::MAX)) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(fv, self_buff, Some(fv), Ab::TIME_DILATION, Some(params.dur));
            self.refresh_stats_of(fv);
        }
        true
    }

    fn time_dilation_stacks(&self, target: Entity) -> i32 {
        1 + self.abilities.get(target).map_or(0, |book| {
            book.slots
                .iter()
                .filter(|slot| slot.level > 0 && slot.cooldown > 0)
                .count() as i32
        })
    }

    fn apply_time_dilation_target(
        &mut self,
        caster: Entity,
        target: Entity,
        params: TimeDilationParams,
    ) -> i32 {
        let stacks = self.time_dilation_stacks(target);
        let debuff = Mk::Periodic {
            effect: Ef::TIME_DILATION_SLOW,
            dispel: CoreDispel::Basic,
            interval_ticks: r::TICKS_PER_SECOND as u16,
            amount: params.dps_per * stacks,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: params.delta(stacks),
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            target,
            debuff,
            Some(caster),
            Ab::TIME_DILATION,
            Some(params.dur),
        );
        self.faceless_void
            .dilations
            .retain(|tracker| tracker.unit != target);
        self.faceless_void.dilations.push(TimeDilationTracker {
            unit: target,
            params,
            accum: 0,
        });
        self.refresh_stats_of(target);
        stacks
    }

    /// Cooldown recovery is slowed only while the dispellable modifier is working.
    pub(crate) fn time_dilation_allows_cd_tick(&mut self, entity: Entity) -> bool {
        let Some(index) = self
            .faceless_void
            .dilations
            .iter()
            .position(|tracker| tracker.unit == entity)
        else {
            return true;
        };
        if !self.has_effect(entity, Ef::TIME_DILATION_SLOW) {
            self.faceless_void.dilations.remove(index);
            return true;
        }
        if self.is_debuff_immune(entity) {
            return true;
        }
        let tracker = &mut self.faceless_void.dilations[index];
        tracker.accum += 100 - u16::from(tracker.params.cd_slow_pct);
        if tracker.accum < 100 {
            return false;
        }
        tracker.accum -= 100;
        true
    }

    pub(crate) fn update_time_dilation(&mut self) {
        let mut trackers = std::mem::take(&mut self.faceless_void.dilations);
        trackers.retain(|tracker| {
            let stacks = self.time_dilation_stacks(tracker.unit);
            let Some(mods) = self.modifiers.get_mut(tracker.unit) else {
                return false;
            };
            for held in &mut mods.0 {
                if let Mk::Periodic {
                    effect: Ef::TIME_DILATION_SLOW,
                    amount,
                    delta,
                    ..
                } = &mut held.kind
                    && held.ticks_left != Some(0)
                {
                    *amount = tracker.params.dps_per * stacks;
                    *delta = tracker.params.delta(stacks);
                    return true;
                }
            }
            false
        });
        self.faceless_void.dilations = trackers;
    }

    /// R — Chronosphere: BKB-piercing dome freezing all non-exempt units, revealing invisible
    /// units, granting dome vision, and giving the caster + caster-owned units phased uncapped
    /// high move speed (plus L20R attack speed).
    pub(crate) fn cast_chronosphere(&mut self, fv: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, side)) = self.validate_point_cast(fv, Ab::CHRONOSPHERE, target, None)
        else {
            return false;
        };
        let d = &FACELESS_VOID_CHRONOSPHERE;
        let radius = self
            .widened_of(fv, self.ab_int(fv, d, "radius", lvl))
            .to_int();
        let vision_r = self
            .widened_of(fv, self.ab_int(fv, d, "vision_radius", lvl))
            .to_int();
        let dur = self.ab_ticks(fv, d, "duration", lvl);
        let bonus_as = self.ab_int(fv, d, "bonus_attack_speed", lvl) as i16;
        let owner_slot = self.owner.get(fv).copied();

        if self.faceless_void.chronospheres.len() >= MAX_CHRONOSPHERES {
            self.faceless_void.chronospheres.remove(0);
        }
        let dome = ChronosphereDome {
            caster: fv,
            owner_slot,
            team: side,
            center: to,
            radius,
            vision_radius: vision_r,
            bonus_as,
            expires_tick: self.tick.saturating_add(dur),
        };
        self.faceless_void.chronospheres.push(dome);
        self.apply_chronosphere_dome(dome);
        true
    }

    fn apply_chronosphere_dome(&mut self, dome: ChronosphereDome) {
        let reach = r::units(dome.radius);
        let freeze = Mk::StatMod {
            effect: Ef::CHRONOSPHERE_FREEZE,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::STUNNED,
        };
        let self_buff = Mk::StatMod {
            effect: Ef::CHRONOSPHERE_SELFBUFF,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed: 1000,
                attack_speed: dome.bonus_as,
                ..StatDelta::ZERO
            },
            flags: ModFlags::PHASED.and(ModFlags::UNBOUNDED_SPEED),
        };
        let units: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && !self.is_out_of_world(e)
                    && self.stats.get(e).is_none_or(|s| !s.invulnerable)
                    && self.pos(e).is_some_and(|p| p.within(dome.center, reach))
            })
            .collect();
        for u in units {
            let kind = if self.owns_chronosphere_unit(dome, u) {
                self_buff
            } else if self.carried_level(u, Ab::DISTORTION_FIELD) > 0 {
                continue;
            } else {
                freeze
            };
            self.apply_ability_mod(u, kind, Some(dome.caster), Ab::CHRONOSPHERE, Some(2));
            self.refresh_stats_of(u);
        }
    }

    fn owns_chronosphere_unit(&self, dome: ChronosphereDome, unit: Entity) -> bool {
        unit == dome.caster
            || (dome.owner_slot.is_some() && self.owner.get(unit) == dome.owner_slot.as_ref())
    }

    pub(crate) fn time_dilation_paused(&self, unit: Entity) -> bool {
        self.has_effect(unit, Ef::TIME_DILATION_SLOW)
            && self.pos(unit).is_some_and(|at| {
                self.faceless_void.chronospheres.iter().any(|&dome| {
                    self.tick < dome.expires_tick && at.within(dome.center, r::units(dome.radius))
                })
            })
    }

    pub(crate) fn chronosphere_sights(
        &self,
    ) -> impl Iterator<Item = (Team, Vec2, i32, i32, bool)> + '_ {
        self.faceless_void.chronospheres.iter().map(|dome| {
            (
                dome.team,
                dome.center,
                dome.vision_radius,
                dome.radius,
                true,
            )
        })
    }

    /// E — Time Lock: deterministic PRNG bash dealing bonus Magical damage, BKB-piercing Stun,
    /// and scheduling a delayed second instant attack.
    pub(crate) fn on_attack_landed_faceless_void(&mut self, by: Entity, on: Entity, depth: u8) {
        if depth >= MAX_TIME_LOCK_CHAIN_DEPTH
            || self.wears_illusion(by)
            || self.broken(by)
            || !self.alive(on)
        {
            return;
        }
        let lvl = self.carried_level(by, Ab::TIME_LOCK);
        if lvl == 0 || self.team.get(by) == self.team.get(on) {
            return;
        }
        let Some(&k) = self.kind.get(on) else {
            return;
        };
        if bota_core::kind_def(k).structure || matches!(k, UnitKind::Ward | UnitKind::Courier) {
            return;
        }
        let idx = usize::from(lvl - 1).min(3);
        let chance = self
            .ab_int(by, &FACELESS_VOID_TIME_LOCK, "chance_pct", idx)
            .clamp(0, 100) as u8;
        let odds = Odds::percent(chance);
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(by, Default::default);
        let prd = bank.crit.at(TIME_LOCK_PRD_PLACE, || {
            PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(by), 242))
        });
        if prd.roll(odds) {
            self.trigger_time_lock(by, on, idx, depth);
        }
    }

    fn trigger_time_lock(&mut self, by: Entity, on: Entity, idx: usize, depth: u8) {
        if !self.alive(on) {
            return;
        }
        let d = &FACELESS_VOID_TIME_LOCK;
        let stun_ticks = self.ab_ticks(by, d, "duration", idx);
        let bonus_dmg = self.ab_int(by, d, "bonus_damage", idx);
        let delay_ticks = self.ab_ticks(by, d, "delay", idx).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(by), Dk::Magical);

        let stun = Mk::StatMod {
            effect: Ef::TIME_LOCK_FREEZE,
            dispel: CoreDispel::Strong,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::STUNNED,
        };
        self.apply_ability_mod(on, stun, Some(by), Ab::TIME_LOCK, Some(stun_ticks));
        if bonus_dmg > 0 {
            self.push_piercing_spell_hit(Some(by), Ab::TIME_LOCK, on, bonus_dmg, Dk::Magical, amp);
        }
        self.refresh_stats_of(on);

        if self.faceless_void.delayed_locks.len() >= MAX_DELAYED_TIME_LOCKS {
            self.faceless_void.delayed_locks.remove(0);
        }
        self.faceless_void.delayed_locks.push(DelayedTimeLock {
            attacker: by,
            target: on,
            trigger_tick: self.tick.saturating_add(delay_ticks),
            depth: depth + 1,
        });
    }

    /// Records non-removal damage taken by any hero carrying Time Walk for backtracking.
    pub(crate) fn on_damage_faceless_void(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal || blow.amount <= 0 || blow.fatal {
                continue;
            }
            if self.carried_level(blow.target, Ab::TIME_WALK) == 0 {
                continue;
            }
            if self.faceless_void.damage_history.len() >= MAX_DAMAGE_HISTORY {
                self.faceless_void.damage_history.remove(0);
            }
            self.faceless_void.damage_history.push(TimeWalkDamage {
                unit: blow.target,
                tick: self.tick,
                amount: blow.amount,
            });
        }
    }

    /// Collects active Distortion Fields from hero seats.
    pub(crate) fn active_distortion_fields(&self) -> Vec<super::missile::DistortionField> {
        let mut out = Vec::new();
        for seat in &self.seats {
            let Some(e) = seat.unit else {
                continue;
            };
            if !self.alive(e)
                || self.wears_illusion(e)
                || self.broken(e)
                || self.carried_level(e, Ab::DISTORTION_FIELD) == 0
            {
                continue;
            }
            let (Some(pos), Some(&team)) = (self.pos(e), self.team.get(e)) else {
                continue;
            };
            let d = &FACELESS_VOID_DISTORTION_FIELD;
            out.push(super::missile::DistortionField {
                center: pos,
                team,
                ally_radius: r::units(self.ab_int(e, d, "friendly_hero_distance", 0)),
                target_radius: self.widened_of(e, self.ab_int(e, d, "slow_distance_max", 0)),
                speed_pct: 100 - self.ab_int(e, d, "attack_projectile_slow", 0),
            });
        }
        out
    }

    /// Per-tick update for Time Walk dashes, Reverse anchors, Time Dilation trackers,
    /// delayed Time Lock follow-up attacks, and Chronosphere domes.
    pub(crate) fn tick_faceless_void(&mut self) {
        if self.faceless_void.is_empty() {
            return;
        }
        let now = self.tick;
        let history_cutoff = now.saturating_sub(MAX_BACKTRACK_WINDOW_TICKS);
        let (entities, health) = (&self.entities, &self.health);
        let is_alive =
            |u: Entity| entities.contains(u) && health.get(u).is_some_and(|h| h.hp > Fixed::ZERO);
        self.faceless_void
            .damage_history
            .retain(|e| e.tick >= history_cutoff && is_alive(e.unit));
        self.faceless_void
            .reverse_anchors
            .retain(|a| a.expires_tick >= now && is_alive(a.unit));

        self.tick_time_walk_dashes(now);
        self.tick_delayed_time_locks(now);
        self.tick_chronospheres(now);
    }

    fn tick_time_walk_dashes(&mut self, now: u32) {
        if self.faceless_void.dashes.is_empty() {
            return;
        }
        let mut dashes = std::mem::take(&mut self.faceless_void.dashes);
        let mut finished = Vec::new();
        dashes.retain(|dash| {
            if !self.alive(dash.unit) {
                return false;
            }
            let Some(cur) = self.pos(dash.unit) else {
                return false;
            };
            let next = move_towards(cur, dash.dest, dash.speed_per_tick);
            if let Some(tr) = self.transform.get_mut(dash.unit) {
                tr.pos = next;
            }
            if next == dash.dest {
                finished.push(*dash);
                false
            } else {
                true
            }
        });
        self.faceless_void.dashes = dashes;
        for dash in finished {
            self.finish_time_walk_dash(dash, now);
        }
    }

    fn finish_time_walk_dash(&mut self, dash: TimeWalkDash, now: u32) {
        let land = self.resolve_landing_for(dash.unit, dash.dest).at;
        if let Some(tr) = self.transform.get_mut(dash.unit) {
            tr.pos = land;
        }
        self.remove_modifiers_where(dash.unit, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::TIME_WALK
        });
        self.refresh_stats_of(dash.unit);
        if dash.reverse {
            return;
        }
        if dash.scepter_aoe > 0 {
            let tl_lvl = self.carried_level(dash.unit, Ab::TIME_LOCK);
            if tl_lvl > 0 {
                let idx = usize::from(tl_lvl - 1).min(3);
                for v in self.enemies_in_radius(dash.unit, land, dash.scepter_aoe, true) {
                    self.trigger_time_lock(dash.unit, v, idx, 0);
                }
            }
        }
        if dash.grant_reverse && self.has_scepter(dash.unit) {
            self.faceless_void
                .reverse_anchors
                .retain(|a| a.unit != dash.unit);
            if self.faceless_void.reverse_anchors.len() >= MAX_REVERSE_ANCHORS {
                self.faceless_void.reverse_anchors.remove(0);
            }
            self.faceless_void
                .reverse_anchors
                .push(ReverseTimeWalkAnchor {
                    unit: dash.unit,
                    origin: dash.origin,
                    expires_tick: now.saturating_add(REVERSE_WINDOW_TICKS),
                });
            let ready = Mk::StatMod {
                effect: Ef::TIME_WALK_REVERSE_READY,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(
                dash.unit,
                ready,
                Some(dash.unit),
                Ab::TIME_WALK_REVERSE,
                Some(REVERSE_WINDOW_TICKS),
            );
        }
    }

    fn tick_delayed_time_locks(&mut self, now: u32) {
        if self.faceless_void.delayed_locks.is_empty() {
            return;
        }
        let mut due_locks = Vec::new();
        let (entities, health) = (&self.entities, &self.health);
        let is_alive =
            |u: Entity| entities.contains(u) && health.get(u).is_some_and(|h| h.hp > Fixed::ZERO);
        self.faceless_void.delayed_locks.retain(|dl| {
            if dl.trigger_tick <= now {
                due_locks.push(*dl);
                false
            } else {
                is_alive(dl.attacker) && is_alive(dl.target)
            }
        });
        for dl in due_locks {
            if self.alive(dl.attacker)
                && self.alive(dl.target)
                && !self.is_out_of_world(dl.target)
                && self.stats.get(dl.target).is_none_or(|s| !s.invulnerable)
            {
                let mut spec = InstantAttackSpec::with_procs(dl.attacker, dl.target);
                spec.true_strike = true;
                spec.can_miss = false;
                self.perform_instant_attack(InstantAttackSpec {
                    hit_effect: crate::game::HitEffect::TimeLockFollowUp { depth: dl.depth },
                    ..spec
                });
            }
        }
    }

    fn tick_chronospheres(&mut self, now: u32) {
        if self.faceless_void.chronospheres.is_empty() {
            return;
        }
        self.faceless_void
            .chronospheres
            .retain(|c| c.expires_tick > now);
        let domes = self.faceless_void.chronospheres.clone();
        for dome in domes {
            self.apply_chronosphere_dome(dome);
        }
    }

    /// Cleans up Faceless Void state on death, reincarnation, ResetHero, or despawn.
    pub(crate) fn teardown_faceless_void(&mut self, entity: Entity, full: bool) {
        self.faceless_void
            .damage_history
            .retain(|e| e.unit != entity);
        self.faceless_void.dashes.retain(|d| d.unit != entity);
        self.faceless_void
            .reverse_anchors
            .retain(|a| a.unit != entity);
        self.faceless_void.dilations.retain(|t| t.unit != entity);
        self.faceless_void
            .delayed_locks
            .retain(|l| l.attacker != entity && l.target != entity);
        if full {
            self.faceless_void
                .chronospheres
                .retain(|c| c.caster != entity);
        }
    }
}

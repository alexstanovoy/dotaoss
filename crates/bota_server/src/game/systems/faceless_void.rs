//! Faceless Void (`npc_dota_hero_faceless_void`):
//! - Q — Time Walk (`faceless_void_time_walk`) + Scepter Reverse Time Walk (`faceless_void_time_walk_reverse`)
//! - W — Time Dilation (`faceless_void_time_dilation`) + Shard self buff
//! - E — Time Lock (`faceless_void_time_lock`)
//! - Innate — Distortion Field (`faceless_void_distortion_field`)
//! - R — Chronosphere (`faceless_void_chronosphere`)

use bota_core::{
    ModFlags, ModifierKind as Mk, Odds, StatDelta, move_towards, point_ahead, point_along,
    rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use crate::engine::{Specimen, StateHash};
use crate::game::{
    Entity, GroundZone, InstantAttackSpec, Landed, Modifier, ModifierExtra, ModifierRuntime,
    PseudoRandom, Purpose, RemovalReason, World, wire_id,
};
use bota_core::heroes::faceless_void::data::{
    FACELESS_VOID_CHRONOSPHERE_V, FACELESS_VOID_DISTORTION_FIELD_V, FACELESS_VOID_TIME_DILATION_V,
    FACELESS_VOID_TIME_LOCK_V, FACELESS_VOID_TIME_WALK_REVERSE_V, FACELESS_VOID_TIME_WALK_V,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeWalkDamage {
    pub unit: Entity,
    pub tick: u32,
    pub amount: Fixed,
}

/// An in-flight Time Walk or Reverse Time Walk invulnerable dash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeWalkDash {
    pub unit: Entity,
    pub origin: Vec2,
    pub dest: Vec2,
    pub speed_per_tick: Fixed,
    pub scepter_aoe: i32,
    pub grant_reverse: bool,
    pub reverse: bool,
}

/// Stored origin for casting Scepter Reverse Time Walk within the return window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ReverseTimeWalkAnchor {
    pub unit: Entity,
    pub origin: Vec2,
    pub expires_tick: u32,
}

/// Fractional recovery of a victim's shared ability and charge clocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeDilationClock {
    unit: Entity,
    accum_bp: u16,
    clock_tick: u32,
    clock_allowed: bool,
}

/// Pending delayed instant attack triggered by a Time Lock bash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DelayedTimeLock {
    pub attacker: Entity,
    pub target: Entity,
    pub trigger_tick: u32,
    pub depth: u8,
}

/// Match-scoped Faceless Void runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x71)]
pub struct FacelessVoidState {
    pub damage_history: Vec<TimeWalkDamage>,
    pub dashes: Vec<TimeWalkDash>,
    pub reverse_anchors: Vec<ReverseTimeWalkAnchor>,
    pub dilations: Vec<TimeDilationClock>,
    pub delayed_locks: Vec<DelayedTimeLock>,
}

impl FacelessVoidState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    pub fn is_idle(&self) -> bool {
        let Self {
            damage_history,
            dashes,
            reverse_anchors,
            dilations,
            delayed_locks,
        } = self;
        damage_history.is_empty()
            && dashes.is_empty()
            && reverse_anchors.is_empty()
            && dilations.is_empty()
            && delayed_locks.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct TimeDilationParams {
    ms_slow_per: i32,
    as_slow_per: i32,
    cd_slow_pct: u8,
    dps_per: i32,
}

impl TimeDilationParams {
    fn delta(self, stacks: i32) -> bota_core::PeriodicStats {
        bota_core::PeriodicStats {
            move_speed_pct: -((self.ms_slow_per * stacks) as i16),
            attack_speed: -((self.as_slow_per * stacks) as i16),
            ..bota_core::PeriodicStats::ZERO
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
        let d = &FACELESS_VOID_TIME_WALK_V;
        let max_range = self.reach_of(fv, self.lv_int(fv, &d.range, lvl));
        let speed = self.lv_int(fv, &d.speed, lvl).max(1);
        let backtrack_ticks = self.lv_ticks(fv, &d.backtrack_duration, lvl);
        let scepter_aoe = self.lv_int(fv, &d.radius, lvl);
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
        let mut backtracked = Fixed::ZERO;
        self.faceless_void.damage_history.retain(|entry| {
            if entry.unit == fv {
                if entry.tick >= cutoff {
                    backtracked += entry.amount;
                }
                false
            } else {
                true
            }
        });
        if backtracked > Fixed::ZERO
            && !self.has_effect(fv, Ef::ICE_BLAST)
            && let (Some(hp), Some(st)) = (self.health.get_mut(fv), self.stats.get(fv))
        {
            let before = hp.hp;
            hp.hp = (hp.hp + backtracked).min(st.max_hp);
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
            .lv_int(fv, &FACELESS_VOID_TIME_WALK_REVERSE_V.speed, 0)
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
        let invuln = Mk::state(Ef::TIME_WALK, ModFlags::INVULNERABLE.and(ModFlags::PHASED));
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
        self.ensure_stats(fv);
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
        let d = &FACELESS_VOID_TIME_DILATION_V;
        let radius = self.lv_int(fv, &d.radius, lvl);
        let duration = self.lv_ticks(fv, &d.duration, lvl);
        let params = TimeDilationParams {
            ms_slow_per: self.lv_int(fv, &d.slow, lvl).max(0),
            as_slow_per: self.lv_int(fv, &d.attack_slow, lvl).max(0),
            cd_slow_pct: self.lv_int(fv, &d.cooldown_percentage, lvl).clamp(0, 99) as u8,
            dps_per: self.lv_int(fv, &d.damage_per_stack, lvl).max(0),
        };
        let mut stacks = 0i32;
        for target in self.enemy_area_targets(fv, origin, crate::game::Radius::aoe(radius), true) {
            stacks += self.apply_time_dilation_target(fv, target, duration, params);
        }
        if self.lv_int(fv, &d.self_buff, lvl) > 0 && stacks > 0 {
            let self_ms = self.lv_int(fv, &d.self_movespeed_tooltip, lvl);
            let self_as = self.lv_int(fv, &d.self_attackspeed_tooltip, lvl);
            let self_buff = Mk::stat_mod(
                Ef::TIME_DILATION_SELFBUFF,
                StatDelta {
                    move_speed_pct: (self_ms * stacks).min(i32::from(i16::MAX)) as i16,
                    attack_speed: (self_as * stacks).min(i32::from(i16::MAX)) as i16,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            );
            self.apply_ability_stat_mod(fv, self_buff, Some(fv), Ab::TIME_DILATION, Some(duration));
        }
        true
    }

    fn time_dilation_stacks(&self, target: Entity) -> i32 {
        1 + self.abilities.get(target).map_or(0, |book| {
            book.slots
                .iter()
                .filter(|slot| slot.level > 0 && self.ability_clock_active(target, slot))
                .count() as i32
        })
    }

    fn apply_time_dilation_target(
        &mut self,
        caster: Entity,
        target: Entity,
        duration: u32,
        params: TimeDilationParams,
    ) -> i32 {
        let stacks = self.time_dilation_stacks(target);
        let debuff = Mk::Periodic {
            effect: Ef::TIME_DILATION_SLOW,
            interval_ticks: r::TICKS_PER_SECOND as u16,
            amount: params.dps_per * stacks,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: params.delta(stacks),
            flags: ModFlags::NONE,
        };
        self.put_modifier(
            target,
            Modifier::new(
                debuff,
                Some(caster),
                Some(Inflictor::Ability(Ab::TIME_DILATION)),
                Some(duration),
            )
            .with_extra(ModifierExtra {
                runtime: Some(ModifierRuntime::TimeDilation(params)),
                ..ModifierExtra::default()
            }),
        );
        if !self
            .faceless_void
            .dilations
            .iter()
            .any(|clock| clock.unit == target)
        {
            self.faceless_void.dilations.push(TimeDilationClock {
                unit: target,
                accum_bp: 0,
                clock_tick: u32::MAX,
                clock_allowed: true,
            });
        }
        self.ensure_stats(target);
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
        if self.faceless_void.dilations[index].clock_tick == self.tick {
            return self.faceless_void.dilations[index].clock_allowed;
        }
        if !self.has_effect(entity, Ef::TIME_DILATION_SLOW) {
            self.faceless_void.dilations.remove(index);
            return true;
        }
        let speed = if self.is_debuff_immune(entity) {
            10_000
        } else {
            self.modifiers
                .get(entity)
                .into_iter()
                .flat_map(|mods| mods.active())
                .filter_map(|held| match self.modifiers.runtime(held) {
                    Some(ModifierRuntime::TimeDilation(params)) => Some(params.cd_slow_pct),
                    _ => None,
                })
                .fold(10_000u16, |speed, slow| {
                    (u32::from(speed) * u32::from(100 - slow) / 100) as u16
                })
        };
        let clock = &mut self.faceless_void.dilations[index];
        clock.clock_tick = self.tick;
        clock.accum_bp += speed;
        clock.clock_allowed = clock.accum_bp >= 10_000;
        if clock.clock_allowed {
            clock.accum_bp -= 10_000;
        }
        clock.clock_allowed
    }

    pub(crate) fn update_time_dilation(&mut self) {
        let mut clocks = std::mem::take(&mut self.faceless_void.dilations);
        clocks.retain(|clock| {
            let unit = clock.unit;
            if !self.has_effect(unit, Ef::TIME_DILATION_SLOW) {
                return false;
            }
            let stacks = self.time_dilation_stacks(unit);
            self.modifiers.edit_matching(
                unit,
                |held| {
                    held.ticks_left != Some(0) && held.kind.effect_id() == Ef::TIME_DILATION_SLOW
                },
                |held, extra| {
                    if let (
                        Mk::Periodic { amount, delta, .. },
                        Some(ModifierRuntime::TimeDilation(params)),
                    ) = (&mut held.kind, extra.runtime)
                    {
                        *amount = params.dps_per * stacks;
                        *delta = params.delta(stacks);
                    }
                },
            );
            true
        });
        self.faceless_void.dilations = clocks;
    }

    /// R — Chronosphere: BKB-piercing dome freezing all non-exempt units, revealing invisible
    /// units, granting dome vision, and giving the caster + caster-owned units phased uncapped
    /// high move speed (plus L20R attack speed).
    pub(crate) fn cast_chronosphere(&mut self, fv: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, side)) = self.validate_point_cast(fv, Ab::CHRONOSPHERE, target, None)
        else {
            return false;
        };
        let d = &FACELESS_VOID_CHRONOSPHERE_V;
        let radius = self
            .widened_of(fv, self.lv_int(fv, &d.radius, lvl))
            .to_int();
        let vision_r = self
            .widened_of(fv, self.lv_int(fv, &d.vision_radius, lvl))
            .to_int();
        let dur = self.lv_ticks(fv, &d.duration, lvl);
        let bonus_as = self.lv_int(fv, &d.bonus_attack_speed, lvl) as i16;
        self.owned_effects
            .records
            .ground_zones
            .trim_matches(MAX_CHRONOSPHERES - 1, |zone| {
                zone.ability == Ab::CHRONOSPHERE
            });
        let zone = GroundZone {
            vision_radius: vision_r,
            true_sight_radius: radius,
            modifier: Some(Mk::stat_mod(
                Ef::CHRONOSPHERE_SELFBUFF,
                StatDelta {
                    move_speed: 1000,
                    attack_speed: bonus_as,
                    ..StatDelta::ZERO
                },
                ModFlags::PHASED.and(ModFlags::UNBOUNDED_SPEED),
            )),
            ..GroundZone::new(fv, side, Ab::CHRONOSPHERE, to, radius, dur)
        };
        self.apply_chronosphere(&zone);
        self.spawn_ground_zone(zone);
        true
    }

    pub(super) fn apply_chronosphere(&mut self, zone: &GroundZone) {
        let reach = r::units(zone.radius);
        let freeze = Mk::state(Ef::CHRONOSPHERE_FREEZE, ModFlags::STUNNED);
        let buff = zone.modifier.expect("chronosphere caster buff");
        let owner_slot = self.owner.get(zone.owner).copied();
        let units: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && !self.is_out_of_world(e)
                    && self.stats.get(e).is_none_or(|s| !s.invulnerable)
                    && self.pos(e).is_some_and(|p| p.within(zone.center, reach))
            })
            .collect();
        for u in units {
            let kind = if u == zone.owner
                || (owner_slot.is_some()
                    && self.owner.get(u) == owner_slot.as_ref()
                    && !matches!(self.kind.get(u), Some(UnitKind::Courier | UnitKind::Ward)))
            {
                buff
            } else if self.carried_level(u, Ab::DISTORTION_FIELD) > 0 {
                continue;
            } else {
                freeze
            };
            self.apply_ability_stat_mod(u, kind, Some(zone.owner), Ab::CHRONOSPHERE, Some(2));
        }
    }

    pub(crate) fn time_dilation_paused(&self, unit: Entity) -> bool {
        (self.has_effect(unit, Ef::TIME_DILATION_SLOW)
            || self.has_effect(unit, Ef::TIME_DILATION_SELFBUFF))
            && self.pos(unit).is_some_and(|at| {
                self.owned_effects.records.ground_zones.iter().any(|zone| {
                    // Modifier clocks run before the ground zone spends this tick.
                    zone.ability == Ab::CHRONOSPHERE
                        && zone.remaining_ticks > 1
                        && at.within(zone.center, r::units(zone.radius))
                })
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
            .lv_int(by, &FACELESS_VOID_TIME_LOCK_V.chance_pct, idx)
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
        let d = &FACELESS_VOID_TIME_LOCK_V;
        let stun_ticks = self.lv_ticks(by, &d.duration, idx);
        let bonus_dmg = self.lv_int(by, &d.bonus_damage, idx);
        let delay_ticks = self.lv_ticks(by, &d.delay, idx).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(by), Dk::Magical);

        let stun = Mk::state(Ef::TIME_LOCK_FREEZE, ModFlags::STUNNED);
        self.apply_ability_mod(on, stun, Some(by), Ab::TIME_LOCK, Some(stun_ticks));
        if bonus_dmg > 0 {
            self.push_piercing_spell_hit(Some(by), Ab::TIME_LOCK, on, bonus_dmg, Dk::Magical, amp);
        }
        self.ensure_stats(on);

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
                amount: blow.health_lost,
            });
        }
    }

    /// Collects active Distortion Fields from hero seats.
    pub(crate) fn active_distortion_fields(&mut self) -> Vec<super::missile::DistortionField> {
        self.sync_carriers();
        if !self.carriers.any(crate::game::carriers::Carrier::Ability(
            Ab::DISTORTION_FIELD,
        )) {
            return Vec::new();
        }
        let holders = self.snapshot_carrier(
            crate::game::carriers::Carrier::Ability(Ab::DISTORTION_FIELD),
            false,
        );
        let mut out = Vec::new();
        for &e in &holders {
            if !self.alive(e)
                || !self.is_non_illusion_hero(e)
                || self.broken(e)
                || self.carried_level(e, Ab::DISTORTION_FIELD) == 0
            {
                continue;
            }
            let (Some(pos), Some(&team)) = (self.pos(e), self.team.get(e)) else {
                continue;
            };
            let d = &FACELESS_VOID_DISTORTION_FIELD_V;
            out.push(super::missile::DistortionField {
                center: pos,
                team,
                ally_radius: r::units(self.lv_int(e, &d.friendly_hero_distance, 0)),
                target_radius: self.widened_of(e, self.lv_int(e, &d.slow_distance_max, 0)),
                speed_pct: 100 - self.lv_int(e, &d.attack_projectile_slow, 0),
            });
        }
        self.entity_scratch.recycle(holders);
        out
    }

    /// Per-tick update for Time Walk dashes, Reverse anchors, Time Dilation trackers,
    /// delayed Time Lock follow-up attacks, and Chronosphere domes.
    pub(crate) fn tick_faceless_void(&mut self) {
        if self.faceless_void.is_idle() {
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
                tr.step_to(next);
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
            tr.step_to(land);
        }
        self.remove_stat_modifiers_where(dash.unit, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::TIME_WALK
        });
        if dash.reverse {
            return;
        }
        if dash.scepter_aoe > 0 {
            let tl_lvl = self.carried_level(dash.unit, Ab::TIME_LOCK);
            if tl_lvl > 0 {
                let idx = usize::from(tl_lvl - 1).min(3);
                for v in self.enemy_area_targets(
                    dash.unit,
                    land,
                    crate::game::Radius::aoe(dash.scepter_aoe),
                    true,
                ) {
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
            let ready = Mk::state(Ef::TIME_WALK_REVERSE_READY, ModFlags::NONE);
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

    /// Cleans up Faceless Void state on death, reincarnation, ResetHero, or despawn.
    pub(crate) fn teardown_faceless_void(&mut self, entity: Entity) {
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
    }
}

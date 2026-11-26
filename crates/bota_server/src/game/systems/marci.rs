//! Marci (`npc_dota_hero_marci`):
//! - Q — Dispose (`marci_grapple`)
//! - W — Rebound (`marci_companion_run`)
//! - E — Bodyguard (`marci_bodyguard`)
//! - Innate — Special Delivery (`marci_special_delivery`)
//! - R — Unleash (`marci_unleash`)

use bota_core::heroes::marci::data::{
    MARCI_BODYGUARD, MARCI_COMPANION_RUN, MARCI_GRAPPLE, MARCI_UNLEASH,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64,
    move_towards, point_ahead, point_along, rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    Dispel, DispelPower, Entity, Errand, InstantAttackSpec, Landed, Landing, Push, PushPhase,
    RemovalReason, World,
};

const MAX_MARCI_RECORDS: usize = 16;

/// Active Unleash Fury combo tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnleashState {
    pub unit: Entity,
    pub level: u8,
    pub charges_left: u8,
    pub last_hit_tick: u32,
    pub cd_until: u32,
}

state_hash!(UnleashState {
    unit,
    level,
    charges_left,
    last_hit_tick,
    cd_until
});

/// Per-unit Bodyguard counter-attack cooldown tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyguardCounterCd {
    pub unit: Entity,
    pub ready_tick: u32,
}

state_hash!(BodyguardCounterCd { unit, ready_tick });

/// A single barrier shared by the caster and the guarded ally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyguardBarrier {
    pub caster: Entity,
    pub ally: Entity,
    pub remaining: i32,
    pub capacity: i32,
    pub replenish_pct: i32,
}

state_hash!(BodyguardBarrier {
    caster,
    ally,
    remaining,
    capacity,
    replenish_pct
});

impl BodyguardBarrier {
    pub(super) fn absorb(
        barriers: &mut [Self],
        caster: Option<Entity>,
        target: Entity,
        damage: i32,
    ) -> i32 {
        let Some(barrier) = barriers.iter_mut().find(|barrier| {
            Some(barrier.caster) == caster && [barrier.caster, barrier.ally].contains(&target)
        }) else {
            return damage;
        };
        let soaked = damage.min(barrier.remaining / 100);
        barrier.remaining -= soaked * 100;
        damage - soaked
    }

    pub(super) fn replenish(&mut self, damage: i32) {
        self.remaining = self
            .remaining
            .saturating_add(damage.saturating_mul(self.replenish_pct))
            .min(self.capacity);
    }
}

/// Match-scoped Marci runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarciState {
    pub unleashes: Vec<UnleashState>,
    pub bodyguard_cds: Vec<BodyguardCounterCd>,
    pub barriers: Vec<BodyguardBarrier>,
}

impl StateHash for MarciState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.unleashes.is_empty() && self.bodyguard_cds.is_empty() && self.barriers.is_empty() {
            return;
        }
        fnv.u8(0x35);
        self.unleashes.state_hash(fnv);
        self.bodyguard_cds.state_hash(fnv);
        self.barriers.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MarciState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            unleashes: vec![UnleashState {
                unit: crate::engine::Specimen::high(),
                level: 2,
                charges_left: 3,
                last_hit_tick: 22,
                cd_until: 42,
            }],
            bodyguard_cds: vec![BodyguardCounterCd {
                unit: crate::engine::Specimen::high(),
                ready_tick: 25,
            }],
            barriers: vec![BodyguardBarrier {
                caster: crate::engine::Specimen::high(),
                ally: crate::engine::Specimen::low(),
                remaining: 19000,
                capacity: 24000,
                replenish_pct: 30,
            }],
        }
    }
}

impl World {
    fn dispose_landing_pos(&self, marci: Entity, from: Vec2, to: Vec2, dist: i32) -> Vec2 {
        if from == to {
            let facing = self
                .transform
                .get(marci)
                .map_or(Angle::default(), |t| t.facing);
            let opp = Angle {
                brads: facing.brads.wrapping_add(32_768),
            };
            clamp_to_map(point_ahead(from, opp, r::units(dist)))
        } else {
            let dir_back = from - to;
            clamp_to_map(point_along(from, from + dir_back, r::units(dist)))
        }
    }

    pub(crate) fn marci_unit_target_allowed(
        &self,
        caster: Entity,
        ability: Ab,
        on: Entity,
    ) -> bool {
        match ability {
            Ab::MARCI_BODYGUARD => {
                on != caster && self.is_hero(on) && self.team.get(caster) == self.team.get(on)
            }
            Ab::MARCI_DISPOSE | Ab::MARCI_REBOUND => {
                on != caster
                    && self.kind.get(on).is_some_and(|&kind| {
                        !bota_core::kind_def(kind).structure
                            && !matches!(kind, UnitKind::Ward | UnitKind::Courier)
                    })
                    && (ability != Ab::MARCI_REBOUND
                        || self.team.get(caster) == self.team.get(on)
                        || self.has_shard(caster))
            }
            _ => true,
        }
    }

    fn can_start_marci_motion(&self, on: Entity) -> bool {
        self.alive(on)
            && !self.push.contains(on)
            && !self.held_by_hook(on)
            && !self.is_out_of_world(on)
            && self.stats.get(on).is_some_and(|s| !s.forced_move_immune)
    }

    pub(crate) fn cast_marci_dispose(&mut self, marci: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(marci, Ab::MARCI_DISPOSE, target, None, false)
        else {
            return false;
        };
        if !self.can_start_marci_motion(uc.target) {
            return false;
        }
        if self.foes(marci, uc.target) && self.is_debuff_immune(uc.target) {
            return true;
        }
        let d = &MARCI_GRAPPLE;
        let dist = self.ab_int(marci, d, "throw_distance_behind", lvl).max(0);
        let duration = self.ab_ticks(marci, d, "air_duration", lvl).max(1);
        let aim = self.dispose_landing_pos(marci, uc.from, uc.to, dist);
        let mut push = self.marci_arc(marci, Ab::MARCI_DISPOSE, uc.to, aim, duration, Some(lvl));
        push.effect = Some(Ef::MARCI_DISPOSE_MOTION);
        self.cancel_action(uc.target);
        self.forget_walk(uc.target);
        self.push.insert(uc.target, push);
        true
    }

    pub(crate) fn cast_marci_rebound(&mut self, marci: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(marci, Ab::MARCI_REBOUND, target, None, false)
        else {
            return false;
        };
        if !self.can_start_marci_motion(marci) || self.rooted(marci) || self.leashed(marci) {
            return false;
        }
        if self.foes(marci, uc.target)
            && (self.is_debuff_immune(uc.target) || self.try_spell_block(uc.target, uc.side))
        {
            return true;
        }
        let max_jump = r::units(self.ab_int(marci, &MARCI_COMPANION_RUN, "max_jump_distance", lvl));
        let aim = match target {
            Target::VectorUnit { end, .. } => move_towards(uc.to, clamp_to_map(end), max_jump),
            _ if uc.from == uc.to => point_ahead(uc.to, self.facing_of(marci), max_jump),
            _ => point_along(uc.to, uc.to + (uc.to - uc.from), max_jump),
        };
        let carry = self.ability_auto_cast(marci, Ab::MARCI_REBOUND)
            && self.team.get(marci) == self.team.get(uc.target);
        self.forget_walk(marci);
        self.push.insert(
            marci,
            Push {
                source: marci,
                inflictor: Inflictor::Ability(Ab::MARCI_REBOUND),
                team: uc.side,
                aim: uc.to,
                speed: r::units(self.ab_int(marci, &MARCI_COMPANION_RUN, "move_speed", lvl)),
                clear: uc.from,
                effect: None,
                stuns: true,
                phase: PushPhase::ReboundDash {
                    anchor: uc.target,
                    origin: uc.to,
                    offset: aim - uc.to,
                    level: lvl as u8,
                    carry,
                },
            },
        );
        true
    }

    fn marci_arc(
        &self,
        source: Entity,
        ability: Ab,
        from: Vec2,
        aim: Vec2,
        duration: u32,
        level: Option<usize>,
    ) -> Push {
        Push {
            source,
            inflictor: Inflictor::Ability(ability),
            team: self.team.get(source).copied().unwrap_or(Team::Neutral),
            aim: clamp_to_map(aim),
            speed: Fixed::ZERO,
            clear: from,
            effect: None,
            stuns: true,
            phase: PushPhase::Arc {
                from,
                started: self.tick,
                duration,
                height: 250,
                tree_radius: 0,
                landing: level.map(|level| Landing {
                    damage: 0,
                    health_growth: None,
                    level: level as u8,
                    kind: Dk::Magical,
                    stun: 0,
                    damage_amp_bp: self.outgoing_spell_amp_bp(Some(source), Dk::Magical),
                    leap: None,
                }),
            },
        }
    }

    pub(super) fn tick_rebound_dash(&mut self, marci: Entity, at: Vec2, mut push: Push) {
        let PushPhase::ReboundDash {
            anchor,
            origin,
            offset,
            level,
            carry,
        } = push.phase
        else {
            unreachable!();
        };
        let lvl = usize::from(level);
        let abort = self.ab_int(marci, &MARCI_COMPANION_RUN, "target_abort_distance", lvl);
        let Some(to) = self.pos(anchor).filter(|&to| {
            self.alive(anchor)
                && self
                    .stats
                    .get(anchor)
                    .is_some_and(|stat| !stat.out_of_world && !stat.invulnerable)
                && (self.team.get(marci) == self.team.get(anchor) || !self.is_debuff_immune(anchor))
                && to.within(origin, r::units(abort))
        }) else {
            self.finish_push_position(marci, at);
            return;
        };
        let next = move_towards(
            at,
            to,
            push.speed / Fixed::from_int(r::TICKS_PER_SECOND as i32),
        );
        if next != to {
            push.aim = to;
            self.move_pushed_unit(marci, next);
            self.push.insert(marci, push);
            return;
        }
        self.grant_rebound_speed(marci, anchor, lvl);
        let aim = to + offset;
        let duration = self.rebound_lob_ticks(marci, offset, lvl);
        self.move_pushed_unit(marci, to);
        self.push.insert(
            marci,
            self.marci_arc(marci, Ab::MARCI_REBOUND, to, aim, duration, Some(lvl)),
        );
        if carry
            && self.can_start_marci_motion(anchor)
            && !self.rooted(anchor)
            && !self.leashed(anchor)
        {
            self.cancel_action(anchor);
            self.forget_walk(anchor);
            self.push.insert(
                anchor,
                self.marci_arc(marci, Ab::MARCI_REBOUND, to, aim, duration, None),
            );
        }
    }

    fn rebound_lob_ticks(&self, marci: Entity, offset: Vec2, lvl: usize) -> u32 {
        let d = &MARCI_COMPANION_RUN;
        let dist = isqrt64(offset.distance_squared(Vec2::ZERO));
        let max_dist = i64::from(r::units(self.ab_int(marci, d, "max_jump_distance", lvl)).raw);
        let min = self.ab_ticks(marci, d, "min_lob_travel_time", lvl).max(1);
        let max = self.ab_ticks(marci, d, "max_lob_travel_time", lvl).max(min);
        min + (i64::from(max - min) * dist.min(max_dist) / max_dist.max(1)) as u32
    }

    /// E — Bodyguard: shares 75% of passive lifesteal & damage with an allied hero, grants a
    /// shared all-damage barrier, and enables counter-attacks against enemies attacking the ally.
    pub(crate) fn cast_marci_bodyguard(
        &mut self,
        marci: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(marci, Ab::MARCI_BODYGUARD, target, None, false)
        else {
            return false;
        };
        let d = &MARCI_BODYGUARD;
        let dur = self.ab_ticks(marci, d, "bodyguard_duration", lvl);
        let bonus_dmg = self.ab_int(marci, d, "bonus_damage", lvl);
        let share_pct = self.ab_int(marci, d, "max_partner_penalty", lvl);
        if self.ab_int(marci, d, "strong_dispel", lvl) > 0 {
            self.dispel(uc.target, Dispel::Debuffs, DispelPower::Strong);
            self.dispel(marci, Dispel::Debuffs, DispelPower::Strong);
        }
        let guarded = Mk::StatMod {
            effect: Ef::MARCI_BODYGUARDED,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                damage_pct: (bonus_dmg * share_pct / 100) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.start_bodyguard_barrier(marci, uc.target, lvl, dur);
        self.apply_ability_mod(
            uc.target,
            guarded,
            Some(marci),
            Ab::MARCI_BODYGUARD,
            Some(dur),
        );
        self.refresh_stats_of(uc.target);
        true
    }

    fn start_bodyguard_barrier(&mut self, caster: Entity, ally: Entity, lvl: usize, duration: u32) {
        for index in (0..self.marci.barriers.len()).rev() {
            if self.marci.barriers[index].caster == caster {
                self.remove_bodyguard_barrier(index);
            }
        }
        if self.marci.barriers.len() == MAX_MARCI_RECORDS {
            self.remove_bodyguard_barrier(0);
        }
        let d = &MARCI_BODYGUARD;
        let capacity = self.ab_int(caster, d, "shared_barrier", lvl) * 100;
        self.marci.barriers.push(BodyguardBarrier {
            caster,
            ally,
            remaining: capacity,
            capacity,
            replenish_pct: self.ab_int(caster, d, "shared_barrier_replenish_amount", lvl),
        });
        for on in [caster, ally] {
            self.apply_ability_mod(
                on,
                Mk::StatMod {
                    effect: Ef::MARCI_BODYGUARD_BARRIER,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::MARCI_BODYGUARD,
                Some(duration),
            );
        }
    }

    fn remove_bodyguard_barrier(&mut self, index: usize) {
        let pool = self.marci.barriers.remove(index);
        self.remove_modifiers_where(pool.ally, RemovalReason::Expired, |modifier| {
            modifier.kind.effect_id() == Ef::MARCI_BODYGUARDED
                && modifier.source == Some(pool.caster)
        });
        for on in [pool.caster, pool.ally] {
            self.remove_modifiers_where(on, RemovalReason::Expired, |modifier| {
                modifier.kind.effect_id() == Ef::MARCI_BODYGUARD_BARRIER
                    && modifier.source == Some(pool.caster)
            });
        }
        self.refresh_stats_of(pool.ally);
    }

    /// Innate — Special Delivery: instantly summons Marci's living courier to her position,
    /// pulling items from stash first if the courier started in the fountain.
    pub(crate) fn cast_marci_special_delivery(&mut self, marci: Entity) -> bool {
        let Some(pos) = self.alive(marci).then(|| self.pos(marci)).flatten() else {
            return false;
        };
        let Some(seat_idx) = self.seats.iter().position(|s| s.unit == Some(marci)) else {
            return false;
        };
        let Some(courier) = self.seats[seat_idx].courier.filter(|&c| self.alive(c)) else {
            return false;
        };
        if self.at_shop(courier) {
            self.transfer_courier_stash(seat_idx, courier);
        }
        let dest = self.resolve_landing_for(courier, pos).at;
        if let Some(tr) = self.transform.get_mut(courier) {
            tr.pos = dest;
        }
        self.forget_walk(courier);
        self.set_order(courier, crate::game::UnitOrder::Stand);
        self.errand.insert(courier, Errand::Whistled);
        true
    }

    /// R — Unleash: grants Fury attack speed bursts, bonus MS, and AoE slowing pulses on each
    /// combo's final strike (plus Basic Dispel, CD reduction, and Silence pulses with Scepter).
    pub(crate) fn cast_marci_unleash(&mut self, marci: Entity, lvl: usize) -> bool {
        if !self.alive(marci) {
            return false;
        }
        let d = &MARCI_UNLEASH;
        let dur = self.ab_ticks(marci, d, "duration", lvl);
        let bonus_ms = self.ab_int(marci, d, "bonus_movespeed", lvl);
        let charges = self.ab_int(marci, d, "charges_per_flurry", lvl).max(1) as u8;
        if self.ab_int(marci, d, "dispel", lvl) > 0 {
            self.dispel(marci, Dispel::Debuffs, DispelPower::Basic);
        }
        let unleash_mod = Mk::StatMod {
            effect: Ef::MARCI_UNLEASH,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: bonus_ms as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.remove_modifiers_where(marci, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::MARCI_UNLEASH_FLURRY_CD
        });
        self.apply_ability_mod(
            marci,
            unleash_mod,
            Some(marci),
            Ab::MARCI_UNLEASH,
            Some(dur),
        );
        self.apply_unleash_flurry(marci, lvl, dur);
        self.marci.unleashes.retain(|u| u.unit != marci);
        if self.marci.unleashes.len() >= MAX_MARCI_RECORDS {
            let old = self.marci.unleashes.remove(0);
            self.clear_unleash_flurry(old.unit);
        }
        self.marci.unleashes.push(UnleashState {
            unit: marci,
            level: lvl as u8,
            charges_left: charges,
            last_hit_tick: 0,
            cd_until: 0,
        });
        self.refresh_stats_of(marci);
        true
    }

    fn apply_unleash_flurry(&mut self, unit: Entity, level: usize, duration: u32) {
        let speed = self.ab_int(unit, &MARCI_UNLEASH, "flurry_bonus_attack_speed", level);
        let flurry = Mk::StatMod {
            effect: Ef::MARCI_UNLEASH_FLURRY,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                attack_speed: speed as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(unit, flurry, Some(unit), Ab::MARCI_UNLEASH, Some(duration));
        self.refresh_stats_of(unit);
    }

    fn emit_unleash_pulse(&mut self, marci: Entity, lvl: usize, center: Vec2) {
        let d = &MARCI_UNLEASH;
        let radius = self.ab_int(marci, d, "pulse_radius", lvl);
        let dmg = self.ab_int(marci, d, "pulse_damage", lvl);
        let debuff_dur = self.ab_ticks(marci, d, "pulse_debuff_duration", lvl);
        let ms_slow = self.ab_int(marci, d, "pulse_move_slow_pct", lvl).abs();
        let as_slow = self.ab_int(marci, d, "pulse_attack_slow_pct", lvl).abs();
        let silence_dur = self.ab_ticks(marci, d, "pulse_silence_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(marci), Dk::Magical);
        let slow_mod = Mk::StatMod {
            effect: Ef::MARCI_UNLEASH_PULSE_DEBUFF,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(ms_slow as i16),
                attack_speed: -(as_slow as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let silence_mod = (silence_dur > 0).then_some(Mk::StatMod {
            effect: Ef::MARCI_UNLEASH_PULSE_SILENCE,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::SILENCED,
        });
        for v in self.enemies_in_radius(marci, center, radius, true) {
            self.apply_ability_mod(
                v,
                slow_mod,
                Some(marci),
                Ab::MARCI_UNLEASH,
                Some(debuff_dur),
            );
            if let Some(sil) = silence_mod {
                self.apply_ability_mod(v, sil, Some(marci), Ab::MARCI_UNLEASH, Some(silence_dur));
            }
            self.push_piercing_spell_hit(Some(marci), Ab::MARCI_UNLEASH, v, dmg, Dk::Magical, amp);
            self.refresh_stats_of(v);
        }
    }

    fn start_unleash_flurry_cd(&mut self, unit: Entity, lvl: usize) -> u32 {
        let cd_ticks = self
            .ab_ticks(unit, &MARCI_UNLEASH, "time_between_flurries", lvl)
            .max(1);
        let cd_until = self.tick.saturating_add(cd_ticks);
        self.remove_modifiers_where(unit, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::MARCI_UNLEASH_FLURRY
        });
        let cd_mod = Mk::StatMod {
            effect: Ef::MARCI_UNLEASH_FLURRY_CD,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(unit, cd_mod, Some(unit), Ab::MARCI_UNLEASH, Some(cd_ticks));
        self.refresh_stats_of(unit);
        cd_until
    }

    pub(crate) fn tick_marci(&mut self) {
        self.tick_marci_unleashes();
        let tick = self.tick;
        let entities = &self.entities;
        let health = &self.health;
        self.marci.bodyguard_cds.retain(|c| {
            c.ready_tick > tick
                && entities.contains(c.unit)
                && health.get(c.unit).is_some_and(|h| h.hp > Fixed::ZERO)
        });
        for index in (0..self.marci.barriers.len()).rev() {
            let pool = self.marci.barriers[index];
            if ![pool.caster, pool.ally].into_iter().any(|on| {
                self.modifiers.get(on).is_some_and(|mods| {
                    mods.active().any(|modifier| {
                        modifier.kind.effect_id() == Ef::MARCI_BODYGUARD_BARRIER
                            && modifier.source == Some(pool.caster)
                    })
                })
            }) {
                self.marci.barriers.remove(index);
            }
        }
    }

    pub(super) fn land_marci_motion(
        &mut self,
        on: Entity,
        push: Push,
        landing: Vec2,
        data: Landing,
    ) {
        let Inflictor::Ability(ability) = push.inflictor else {
            return;
        };
        let level = usize::from(data.level);
        let d = if ability == Ab::MARCI_DISPOSE {
            &MARCI_GRAPPLE
        } else {
            &MARCI_COMPANION_RUN
        };
        let radius = self.ab_int(push.source, d, "landing_radius", level);
        let damage = self.ab_int(push.source, d, "impact_damage", level);
        let duration = self.ab_ticks(push.source, d, "debuff_duration", level);
        let effect = if ability == Ab::MARCI_DISPOSE {
            let slow = self
                .ab_int(push.source, d, "movement_slow_pct", level)
                .abs();
            Mk::StatMod {
                effect: Ef::MARCI_DISPOSE_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -(slow as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            }
        } else {
            Mk::Stunned
        };
        let mut targets = self.enemies_in_radius(push.source, landing, radius, true);
        if ability == Ab::MARCI_DISPOSE
            && self.valid_area_enemy(push.team, on, false)
            && !targets.contains(&on)
        {
            targets.push(on);
        }
        for target in targets {
            self.apply_ability_mod(target, effect, Some(push.source), ability, Some(duration));
            self.push_spell_hit(
                Some(push.source),
                ability,
                target,
                damage,
                Dk::Magical,
                data.damage_amp_bp,
            );
            self.refresh_stats_of(target);
        }
    }

    fn grant_rebound_speed(&mut self, caster: Entity, anchor: Entity, lvl: usize) {
        let d = &MARCI_COMPANION_RUN;
        let buff_dur = self.ab_ticks(caster, d, "ally_buff_duration", lvl);
        let ms_pct = self.ab_int(caster, d, "ally_movespeed_pct", lvl);
        let ms_mod = Mk::StatMod {
            effect: Ef::MARCI_REBOUND_SPEED,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: ms_pct as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        if self.team.get(caster) == self.team.get(anchor) {
            self.apply_ability_mod(
                anchor,
                ms_mod,
                Some(caster),
                Ab::MARCI_REBOUND,
                Some(buff_dur),
            );
            self.refresh_stats_of(anchor);
        }
        if self.has_shard(caster) {
            self.apply_ability_mod(
                caster,
                ms_mod,
                Some(caster),
                Ab::MARCI_REBOUND,
                Some(buff_dur),
            );
            self.refresh_stats_of(caster);
        }
    }

    fn tick_marci_unleashes(&mut self) {
        let mut unleashes = std::mem::take(&mut self.marci.unleashes);
        unleashes.retain_mut(|state| self.advance_unleash(state));
        self.marci.unleashes = unleashes;
    }

    fn advance_unleash(&mut self, state: &mut UnleashState) -> bool {
        let remaining = self
            .modifiers
            .get(state.unit)
            .and_then(|modifiers| {
                modifiers
                    .active()
                    .find(|held| held.kind.effect_id() == Ef::MARCI_UNLEASH)
                    .and_then(|held| held.ticks_left)
            })
            .unwrap_or(0);
        if !self.alive(state.unit) || remaining == 0 {
            self.clear_unleash_flurry(state.unit);
            return false;
        }
        let level = usize::from(state.level);
        let max_charges =
            self.ab_int(state.unit, &MARCI_UNLEASH, "charges_per_flurry", level) as u8;
        if state.cd_until != 0 {
            if self.tick >= state.cd_until {
                state.cd_until = 0;
                state.charges_left = max_charges;
                state.last_hit_tick = 0;
                self.apply_unleash_flurry(state.unit, level, remaining);
            }
        } else if state.charges_left < max_charges {
            let window =
                self.ab_ticks(state.unit, &MARCI_UNLEASH, "max_time_window_per_hit", level);
            if self.tick >= state.last_hit_tick.saturating_add(window) {
                state.charges_left = 0;
                state.cd_until = self.start_unleash_flurry_cd(state.unit, level);
            }
        }
        true
    }

    fn clear_unleash_flurry(&mut self, unit: Entity) {
        self.remove_modifiers_where(unit, RemovalReason::Expired, |held| {
            matches!(
                held.kind.effect_id(),
                Ef::MARCI_UNLEASH | Ef::MARCI_UNLEASH_FLURRY | Ef::MARCI_UNLEASH_FLURRY_CD
            )
        });
        self.refresh_stats_of(unit);
    }

    pub(super) fn unleash_recovering(&self, unit: Entity) -> bool {
        self.marci
            .unleashes
            .iter()
            .any(|state| state.unit == unit && state.cd_until > self.tick)
    }

    pub(crate) fn on_attack_landed_marci(&mut self, by: Entity, on: Entity, blow: &Landed) {
        self.on_unleash_attack(by, on, blow.at);
        self.try_bodyguard_counter(by, on);
    }

    fn on_unleash_attack(&mut self, by: Entity, on: Entity, at: Vec2) {
        let Some(pos) = self.marci.unleashes.iter().position(|u| u.unit == by) else {
            return;
        };
        let st = self.marci.unleashes[pos];
        if st.cd_until != 0 || st.charges_left == 0 {
            return;
        }
        let lvl = usize::from(st.level);
        let d = &MARCI_UNLEASH;
        let debuff_dur = self.ab_ticks(by, d, "pulse_debuff_duration", lvl);
        let ms_slow = self.ab_int(by, d, "pulse_move_slow_pct", lvl).abs();
        let as_slow = self.ab_int(by, d, "pulse_attack_slow_pct", lvl).abs();
        if self.alive(on) && self.foes(by, on) {
            let slow_mod = Mk::StatMod {
                effect: Ef::MARCI_UNLEASH_PULSE_DEBUFF,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -(ms_slow as i16),
                    attack_speed: -(as_slow as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(on, slow_mod, Some(by), Ab::MARCI_UNLEASH, Some(debuff_dur));
            self.refresh_stats_of(on);
        }
        let next_charges = st.charges_left - 1;
        self.marci.unleashes[pos].charges_left = next_charges;
        self.marci.unleashes[pos].last_hit_tick = self.tick;
        if next_charges == 0 {
            self.emit_unleash_pulse(by, lvl, at);
            let cd_until = self.start_unleash_flurry_cd(by, lvl);
            if let Some(slot) = self.marci.unleashes.iter_mut().find(|u| u.unit == by) {
                slot.cd_until = cd_until;
            }
        }
    }

    fn try_bodyguard_counter(&mut self, by: Entity, on: Entity) {
        let guardian = self.modifiers.get(on).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == Ef::MARCI_BODYGUARDED)
                .and_then(|h| h.source)
        });
        let Some(marci) = guardian else {
            return;
        };
        if marci == by
            || !self.alive(marci)
            || !self.alive(by)
            || !self.foes(marci, by)
            || self.held(marci)
            || self.disarmed(marci)
            || self.hexed(marci)
            || self.feared(marci)
            || self
                .marci
                .bodyguard_cds
                .iter()
                .any(|c| c.unit == marci && c.ready_tick > self.tick)
        {
            return;
        }
        let (Some(mp), Some(ap), Some(st)) = (self.pos(marci), self.pos(by), self.stats.get(marci))
        else {
            return;
        };
        let buf = self.ab_int(marci, &MARCI_BODYGUARD, "bodyguard_attack_range_buffer", 0);
        let reach = st.attack_range.to_int() + buf;
        let dist = (isqrt64(mp.distance_squared(ap)) >> Fixed::FRAC_BITS) as i32;
        if dist > reach {
            return;
        }
        let cd_ticks = self
            .ab_ticks(marci, &MARCI_BODYGUARD, "counter_cooldown", 0)
            .max(1);
        self.marci.bodyguard_cds.retain(|c| c.unit != marci);
        if self.marci.bodyguard_cds.len() >= MAX_MARCI_RECORDS {
            self.marci.bodyguard_cds.remove(0);
        }
        self.marci.bodyguard_cds.push(BodyguardCounterCd {
            unit: marci,
            ready_tick: self.tick.saturating_add(cd_ticks),
        });
        self.perform_instant_attack(InstantAttackSpec::with_procs(marci, by));
    }

    /// Scepter Unleash: casting any other ability while Unleash is active emits an Unleash pulse.
    pub(crate) fn on_ability_cast_marci(&mut self, caster: Entity, ability: Ab) {
        if ability == Ab::MARCI_UNLEASH || !self.has_scepter(caster) {
            return;
        }
        if let Some(lvl) = self
            .marci
            .unleashes
            .iter()
            .find(|u| u.unit == caster)
            .map(|u| usize::from(u.level))
            && let Some(at) = self.pos(caster)
        {
            self.emit_unleash_pulse(caster, lvl, at);
        }
    }

    /// L25R Talent: extends active Unleash duration by `extend_duration` (6s) on hero kill.
    pub(crate) fn on_kill_marci(&mut self, killer: Entity, victim: Entity) {
        if !self.is_real_hero(victim) {
            return;
        }
        let Some(lvl) = self
            .marci
            .unleashes
            .iter()
            .find(|u| u.unit == killer)
            .map(|u| usize::from(u.level))
        else {
            return;
        };
        let extend = self.ab_ticks(killer, &MARCI_UNLEASH, "extend_duration", lvl);
        if extend == 0 {
            return;
        }
        if let Some(mods) = self.modifiers.get_mut(killer) {
            for h in &mut mods.0 {
                if matches!(
                    h.kind.effect_id(),
                    Ef::MARCI_UNLEASH | Ef::MARCI_UNLEASH_FLURRY
                ) && let Some(rem) = &mut h.ticks_left
                {
                    *rem = rem.saturating_add(extend);
                }
            }
        }
    }

    pub(super) fn interrupt_marci_motion(&mut self, on: Entity) {
        if self.push.get(on).is_some_and(|push| push.is_marci_motion())
            && let Some(at) = self.pos(on)
        {
            self.finish_push_position(on, at);
        }
    }

    /// Cleans up Marci runtime state across Death, Reincarnation, Reset, and Despawn.
    pub(crate) fn teardown_marci(&mut self, entity: Entity, full: bool) {
        self.interrupt_marci_motion(entity);
        if !self.push.is_empty() {
            let carried: Vec<_> = self
                .entities
                .iter()
                .filter(|&unit| {
                    self.push.get(unit).is_some_and(|push| {
                        push.source == entity
                            && push.is_marci_motion()
                            && (full || push.inflictor == Inflictor::Ability(Ab::MARCI_REBOUND))
                    })
                })
                .collect();
            for unit in carried {
                self.interrupt_marci_motion(unit);
            }
        }
        for index in (0..self.marci.barriers.len()).rev() {
            let pool = self.marci.barriers[index];
            if pool.caster == entity || pool.ally == entity {
                self.remove_bodyguard_barrier(index);
            }
        }
        self.marci.unleashes.retain(|u| u.unit != entity);
        self.marci.bodyguard_cds.retain(|c| c.unit != entity);
    }
}

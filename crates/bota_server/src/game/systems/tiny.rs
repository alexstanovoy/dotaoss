//! Tiny (`npc_dota_hero_tiny`) abilities: Avalanche, Toss, Tree Grab / Tree Throw,
//! Tree Volley (Aghanim's Scepter), Grow, and Insurmountable (innate).

use bota_core::heroes::tiny::data::{
    TINY_AVALANCHE, TINY_GROW, TINY_TOSS, TINY_TOSS_TREE, TINY_TREE_CHANNEL, TINY_TREE_GRAB,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64, kind_def,
    move_towards, per_tick, rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind,
    Vec2,
};

use super::ground_wave::unit_dir_milli;
use super::modifiers::resisted_ticks;
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Hit, Modifier, RemovalReason, World};

const MAX_AVALANCHES: usize = 32;
const MAX_TOSSES: usize = 16;
const MAX_TREE_THROWS: usize = 32;
const MAX_TREE_CHANNELS: usize = 16;
const MAX_TOSS_CHARGES: usize = 32;

/// Active Avalanche zone delivering multi-wave Magical damage and micro-stuns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvalancheWave {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub wave_damage: i32,
    pub stun_ticks: u16,
    pub interval_ticks: u16,
    pub waves_left: u8,
    pub next_tick: u32,
}

state_hash!(AvalancheWave {
    caster,
    team,
    center,
    radius,
    wave_damage,
    stun_ticks,
    interval_ticks,
    waves_left,
    next_tick
});

/// Active Toss airborne trajectory carrying a grabbed unit to a target unit or point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TossFlight {
    pub caster: Entity,
    pub grabbed: Entity,
    pub target_unit: Option<Entity>,
    pub from: Vec2,
    pub dest: Vec2,
    pub started_tick: u32,
    pub duration_ticks: u16,
    pub level: u8,
}

state_hash!(TossFlight {
    caster,
    grabbed,
    target_unit,
    from,
    dest,
    started_tick,
    duration_ticks,
    level
});

/// Active Tree Throw or Tree Volley projectile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeThrowProj {
    pub caster: Entity,
    pub target_unit: Option<Entity>,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed: i32,
    pub splash_radius: i32,
    pub bonus_damage: i32,
    pub ability: Ab,
    pub apply_shard_slow: bool,
    pub ticks_left: u16,
}

state_hash!(TreeThrowProj {
    caster,
    target_unit,
    pos,
    dest,
    speed,
    splash_radius,
    bonus_damage,
    ability,
    apply_shard_slow,
    ticks_left
});

/// Active Tree Volley channel state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeChannelEntry {
    pub caster: Entity,
    pub target_pos: Vec2,
    pub next_throw_tick: u32,
}

state_hash!(TreeChannelEntry {
    caster,
    target_pos,
    next_throw_tick
});

/// Per-unit Toss charge tracker (active when L25L `+2 Toss Charges` is learned).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TossCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(TossCharges {
    unit,
    charges,
    restore_ticks
});

/// Match-scoped Tiny runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TinyState {
    pub avalanches: Vec<AvalancheWave>,
    pub tosses: Vec<TossFlight>,
    pub tree_throws: Vec<TreeThrowProj>,
    pub channels: Vec<TreeChannelEntry>,
    pub toss_charges: Vec<TossCharges>,
}

impl StateHash for TinyState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.avalanches.is_empty()
            && self.tosses.is_empty()
            && self.tree_throws.is_empty()
            && self.channels.is_empty()
            && self.toss_charges.is_empty()
        {
            return;
        }
        fnv.u8(0x8e);
        self.avalanches.state_hash(fnv);
        self.tosses.state_hash(fnv);
        self.tree_throws.state_hash(fnv);
        self.channels.state_hash(fnv);
        self.toss_charges.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TinyState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            avalanches: vec![AvalancheWave {
                caster: crate::engine::Specimen::low(),
                team: Team::Radiant,
                center: Vec2::from_ints(100, 200),
                radius: 325,
                wave_damage: 18,
                stun_ticks: 9,
                interval_ticks: 9,
                waves_left: 5,
                next_tick: 10,
            }],
            tosses: Vec::new(),
            tree_throws: Vec::new(),
            channels: Vec::new(),
            toss_charges: Vec::new(),
        }
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

#[inline]
fn is_tossable_kind(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::Hero
            | UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
            | UnitKind::CreepNeutral
    )
}

impl World {
    /// Whether `unit` is currently airborne from Tiny's Toss.
    pub(crate) fn is_tossed(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::TINY_TOSS))
    }

    /// Q — Avalanche: launches a rockslide to target point dealing 5 waves of Magical damage
    /// and micro-stunning non-debuff-immune enemies.
    pub(crate) fn cast_tiny_avalanche(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let idx = lvl.min(3);
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::TINY_AVALANCHE, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, &TINY_AVALANCHE, "radius", idx);
        let total_dmg = self.ab_int(caster, &TINY_AVALANCHE, "avalanche_damage", idx);
        let tick_count = self
            .ab_int(caster, &TINY_AVALANCHE, "tick_count", idx)
            .clamp(1, 16) as u8;
        let interval = self
            .ab_ticks(caster, &TINY_AVALANCHE, "tick_interval", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stun_ticks = self
            .ab_ticks(caster, &TINY_AVALANCHE, "stun_duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let speed = self
            .ab_int(caster, &TINY_AVALANCHE, "projectile_speed", idx)
            .max(1);
        let dist = dist_units(from, to);
        let travel_ticks =
            ((i64::from(dist) * i64::from(rules::TICKS_PER_SECOND)) / i64::from(speed)) as u32;
        let wave_damage = (total_dmg / i32::from(tick_count)).max(1);
        if self.tiny.avalanches.len() >= MAX_AVALANCHES {
            self.tiny.avalanches.remove(0);
        }
        self.tiny.avalanches.push(AvalancheWave {
            caster,
            team: side,
            center: to,
            radius,
            wave_damage,
            stun_ticks,
            interval_ticks: interval,
            waves_left: tick_count,
            next_tick: self.tick.saturating_add(travel_ticks),
        });
        if travel_ticks == 0 {
            self.tick_tiny_avalanches();
        }
        true
    }

    fn tick_tiny_avalanches(&mut self) {
        let mut idx = 0;
        while idx < self.tiny.avalanches.len() {
            let wave = self.tiny.avalanches[idx];
            if self.tick < wave.next_tick {
                idx += 1;
                continue;
            }
            let amp = self.outgoing_spell_amp_bp(Some(wave.caster), Dk::Magical);
            let stun_mod = Mk::StatMod {
                effect: Ef::TINY_AVALANCHE_STUN,
                dispel: CoreDispel::Strong,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            };
            // 7.42 BKB rule: pass `true` so Magical damage hits BKB'd enemies (mitigated by +60% MR),
            // while stun stays guarded by `!self.is_debuff_immune(enemy)`.
            for enemy in self.enemies_in_radius(wave.caster, wave.center, wave.radius, true) {
                self.hits.push_back(Hit::spell(
                    Some(wave.caster),
                    Some(Inflictor::Ability(Ab::TINY_AVALANCHE)),
                    enemy,
                    wave.wave_damage,
                    Dk::Magical,
                    amp,
                ));
                if !self.is_debuff_immune(enemy) {
                    let dur =
                        resisted_ticks(&self.stats, enemy, stun_mod, u32::from(wave.stun_ticks));
                    self.apply_ability_mod(
                        enemy,
                        stun_mod,
                        Some(wave.caster),
                        Ab::TINY_AVALANCHE,
                        Some(dur.max(1)),
                    );
                }
            }
            if wave.waves_left <= 1 {
                self.tiny.avalanches.remove(idx);
            } else {
                let entry = &mut self.tiny.avalanches[idx];
                entry.waves_left -= 1;
                entry.next_tick = self.tick.saturating_add(u32::from(entry.interval_ticks));
                idx += 1;
            }
        }
    }

    /// W — Toss: grabs the nearest living unit within `grab_radius` and throws it to the target
    /// unit (or ground point with L20L `special_bonus_unique_tiny_5`), dealing landing AoE
    /// Magical damage (+ Grow bonus, + Shard bonus & slow) and 33% damage to buildings.
    pub(crate) fn cast_tiny_toss(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let idx = lvl.min(3);
        let from = self.pos(caster)?;
        let side = self.team.get(caster).copied()?;
        let range = TINY_TOSS.cast_range[idx.min(TINY_TOSS.cast_range.len() - 1)];

        let (target_unit, dest) = self.tiny_toss_destination(caster, target, from, range)?;
        let grabbed = self.tiny_toss_grab(caster, from, idx)?;
        // Charge handling for L25L `+2 Toss Charges`.
        let max_charges = self.ab_int(caster, &TINY_TOSS, "AbilityCharges", idx);
        let adjust = if max_charges > 0 {
            let max_c = max_charges.clamp(1, i32::from(u8::MAX)) as u8;
            let raw_cd = self.ability_cooldown(caster, Ab::TINY_TOSS, (idx + 1) as u8);
            let restore = raw_cd.clamp(1, u32::from(u16::MAX)) as u16;
            let slot_cd = self.spend_toss_charge(caster, max_c, restore)?;
            CooldownAdjust::Set(slot_cd)
        } else {
            CooldownAdjust::None
        };

        // Linken's / Lotus only when targeting an enemy unit.
        if let Some(on) = target_unit
            && self.team.get(on) != Some(&side)
            && !self.resolve_unit_spell_target(
                caster,
                on,
                Ab::TINY_TOSS,
                self.item_wave_c.reflecting,
            )
        {
            return Some(adjust);
        }

        self.start_tiny_toss(caster, grabbed, target_unit, dest, from, idx);
        Some(adjust)
    }

    fn tiny_toss_destination(
        &self,
        caster: Entity,
        target: Target,
        from: Vec2,
        range: i32,
    ) -> Option<(Option<Entity>, Vec2)> {
        Some(match target {
            Target::Unit(id) => {
                let on = self.of_wire(id).filter(|&u| self.alive(u) && u != caster)?;
                if !self.item_wave_c.reflecting && !self.can_see_of(caster, on) {
                    return None;
                }
                let kind = self.kind.get(on).copied()?;
                if !is_tossable_kind(kind) {
                    return None;
                }
                if self
                    .stats
                    .get(on)
                    .is_none_or(|s| s.out_of_world || s.invulnerable)
                {
                    return None;
                }
                if !self.item_wave_c.reflecting
                    && !self.within_reach(
                        caster,
                        on,
                        rules::units(
                            self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER,
                        ),
                    )
                {
                    return None;
                }
                let to = self.pos(on)?;
                (Some(on), to)
            }
            Target::Pos(raw_to) => {
                let has_no_target = self
                    .abilities
                    .get(caster)
                    .is_some_and(|b| b.has_talent_key("special_bonus_unique_tiny_5"));
                if !has_no_target {
                    return None;
                }
                let to = clamp_to_map(raw_to);
                if !self.item_wave_c.reflecting
                    && !from.within(to, rules::units(self.reach_of(caster, range)))
                {
                    return None;
                }
                (None, to)
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        })
    }

    fn tiny_toss_grab(&self, caster: Entity, from: Vec2, idx: usize) -> Option<Entity> {
        // Find nearest grab candidate around caster within `grab_radius`.
        let grab_radius = self.ab_int(caster, &TINY_TOSS, "grab_radius", idx);
        let reach = rules::units(grab_radius);
        self.entities
            .iter()
            .filter(|&u| {
                u != caster
                    && self.alive(u)
                    && !self.is_tossed(u)
                    && self.kind.get(u).is_some_and(|&k| is_tossable_kind(k))
                    && (!self.foes(caster, u) || !self.is_debuff_immune(u))
                    && self.stats.get(u).is_some_and(|s| {
                        !s.out_of_world && !s.invulnerable && !s.forced_move_immune
                    })
                    && self.pos(u).is_some_and(|p| p.within(from, reach))
            })
            .min_by_key(|&u| self.pos(u).map_or(i64::MAX, |p| p.distance_squared(from)))
    }

    fn start_tiny_toss(
        &mut self,
        caster: Entity,
        grabbed: Entity,
        target_unit: Option<Entity>,
        dest: Vec2,
        from: Vec2,
        idx: usize,
    ) {
        let dur = self
            .ab_ticks(caster, &TINY_TOSS, "duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let grab_from = self.pos(grabbed).unwrap_or(from);
        if self.tiny.tosses.len() >= MAX_TOSSES {
            let old = self.tiny.tosses.remove(0);
            let at = self.pos(old.grabbed).unwrap_or(old.from);
            self.finish_toss_motion(old.grabbed, at);
        }
        self.tiny.tosses.push(TossFlight {
            caster,
            grabbed,
            target_unit,
            from: grab_from,
            dest,
            started_tick: self.tick,
            duration_ticks: dur,
            level: idx as u8,
        });
        self.apply_ability_mod(
            grabbed,
            Mk::StatMod {
                effect: Ef::TINY_TOSS,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED.and(ModFlags::FLYING),
            },
            Some(caster),
            Ab::TINY_TOSS,
            Some(u32::from(dur).saturating_add(1)),
        );
        self.forget_walk(grabbed);
    }

    fn spend_toss_charge(&mut self, unit: Entity, max_c: u8, restore: u16) -> Option<u32> {
        let pos = self
            .tiny
            .toss_charges
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                if self.tiny.toss_charges.len() >= MAX_TOSS_CHARGES {
                    self.tiny.toss_charges.remove(0);
                }
                self.tiny.toss_charges.push(TossCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.tiny.toss_charges.len() - 1
            });
        let entry = &mut self.tiny.toss_charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 {
            entry.restore_ticks = restore;
        }
        if entry.charges > 0 {
            Some(0)
        } else {
            Some(u32::from(entry.restore_ticks))
        }
    }

    fn tick_tiny_tosses(&mut self) {
        let mut idx = 0;
        while idx < self.tiny.tosses.len() {
            let mut flight = self.tiny.tosses[idx];
            if !self.entities.contains(flight.grabbed) || !self.alive(flight.grabbed) {
                self.tiny.tosses.remove(idx);
                continue;
            }
            if let Some(tu) = flight.target_unit
                && self.alive(tu)
                && let Some(p) = self.pos(tu)
            {
                flight.dest = p;
                self.tiny.tosses[idx].dest = p;
            }
            let age = self
                .tick
                .saturating_sub(flight.started_tick)
                .min(u32::from(flight.duration_ticks));
            let dur = u32::from(flight.duration_ticks).max(1);
            let interp = |a: Fixed, b: Fixed| Fixed {
                raw: (i64::from(a.raw)
                    + (i64::from(b.raw) - i64::from(a.raw)) * i64::from(age) / i64::from(dur))
                    as i32,
            };
            let next = Vec2 {
                x: interp(flight.from.x, flight.dest.x),
                y: interp(flight.from.y, flight.dest.y),
            };
            if age >= dur {
                self.tiny.tosses.remove(idx);
                let landed = self.finish_toss_motion(flight.grabbed, flight.dest);
                self.land_tiny_toss(flight.caster, landed, usize::from(flight.level));
            } else {
                if let Some(tr) = self.transform.get_mut(flight.grabbed) {
                    tr.pos = next;
                }
                self.forget_walk(flight.grabbed);
                idx += 1;
            }
        }
    }

    fn finish_toss_motion(&mut self, grabbed: Entity, at: Vec2) -> Vec2 {
        self.remove_modifiers_where(grabbed, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::TINY_TOSS
        });
        self.refresh_stats_of(grabbed);
        let landed = self.resolve_landing_for(grabbed, at).at;
        if let Some(transform) = self.transform.get_mut(grabbed) {
            transform.pos = landed;
        }
        self.forget_walk(grabbed);
        landed
    }

    fn land_tiny_toss(&mut self, caster: Entity, landing: Vec2, lvl: usize) {
        let idx = lvl.min(3);
        let radius = self.ab_int(caster, &TINY_TOSS, "radius", idx);
        let mut dmg = self.ab_int(caster, &TINY_TOSS, "toss_damage", idx);
        let grow_lvl = self.carried_level(caster, Ab::TINY_GROW);
        if grow_lvl > 0 && !self.broken(caster) {
            dmg = dmg.saturating_add(self.ab_int(
                caster,
                &TINY_GROW,
                "toss_bonus_damage",
                usize::from(grow_lvl - 1).min(2),
            ));
        }
        let land_pct = self.ab_int(caster, &TINY_TOSS, "toss_land_damage_pct", idx);
        if land_pct > 0 {
            dmg = (i64::from(dmg) * i64::from(100 + land_pct) / 100) as i32;
        }
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let slow_ms = self.ab_int(caster, &TINY_GROW, "land_movement_slow", 0);
        let slow_as = self.ab_int(caster, &TINY_GROW, "land_attack_slow", 0);
        let slow_ticks = self.ab_ticks(caster, &TINY_GROW, "land_debuff_duration", 0);
        let slow_mod = Mk::StatMod {
            effect: Ef::TINY_GROW_LAND_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(slow_ms as i16),
                attack_speed: -(slow_as as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };

        for enemy in self.enemies_in_radius(caster, landing, radius, true) {
            self.hits.push_back(Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(Ab::TINY_TOSS)),
                enemy,
                dmg,
                Dk::Magical,
                amp,
            ));
            if slow_ticks > 0 && !self.is_debuff_immune(enemy) {
                let dur = resisted_ticks(&self.stats, enemy, slow_mod, slow_ticks);
                self.apply_ability_mod(
                    enemy,
                    slow_mod,
                    Some(caster),
                    Ab::TINY_TOSS,
                    Some(dur.max(1)),
                );
            }
        }
        self.toss_damage_buildings(caster, landing, radius, dmg, amp);
    }

    fn toss_damage_buildings(
        &mut self,
        caster: Entity,
        landing: Vec2,
        radius: i32,
        dmg: i32,
        amp: i32,
    ) {
        // 33% Magical damage to enemy buildings in radius.
        if let Some(side) = self.team.get(caster).copied() {
            let reach = self.widened_of(caster, radius);
            let bldg_dmg = (dmg / 3).max(1);
            let buildings: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&u| {
                    self.alive(u)
                        && self.team.get(u).is_some_and(|&t| t != side)
                        && self.kind.get(u).is_some_and(|&k| kind_def(k).structure)
                        && !self.stats.get(u).is_some_and(|s| s.invulnerable)
                        && self.pos(u).is_some_and(|p| {
                            let hull = self.hull.get(u).map_or(Fixed::ZERO, |h| h.bound);
                            p.within(landing, reach + hull)
                        })
                })
                .collect();
            for bldg in buildings {
                self.hits.push_back(Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(Ab::TINY_TOSS)),
                    bldg,
                    bldg_dmg,
                    Dk::Magical,
                    amp,
                ));
            }
        }
    }

    /// E — Tree Grab: fells a targeted standing tree within cast range and grants `attack_count`
    /// charges of `Ef::TINY_TREE_GRAB` (bonus damage, bonus attack range, cleave, building damage).
    pub(crate) fn cast_tiny_tree_grab(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = lvl.min(3);
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let range = self.reach_of(caster, TINY_TREE_GRAB.cast_range[0]);
        let search_at = match target {
            Target::Pos(p) => p,
            Target::Unit(id) => self.of_wire(id).and_then(|u| self.pos(u)).unwrap_or(from),
            Target::None => from,
            Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        let tree = self
            .trees
            .nearest(search_at, rules::units(rules::TREE_RADIUS.max(128)))
            .filter(|&t| {
                self.trees
                    .spot(t)
                    .is_some_and(|spot| from.within(spot, rules::units(range)))
            })
            .or_else(|| self.trees.nearest(from, rules::units(range)));
        let Some(tree) = tree else {
            return false;
        };
        self.fell_tree(tree, caster);
        let count = self
            .ab_int(caster, &TINY_TREE_GRAB, "attack_count", idx)
            .clamp(1, 20) as u16;
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::TINY_TREE_GRAB
        });
        self.put_modifier(
            caster,
            Modifier::new(
                Mk::Stacks {
                    effect: Ef::TINY_TREE_GRAB,
                    dispel: CoreDispel::No,
                    stacks: count,
                    max_stacks: 20,
                    per_stack: StatDelta::ZERO,
                },
                Some(caster),
                Some(Inflictor::Ability(Ab::TINY_TREE_GRAB)),
                None,
            ),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// Sub-ability — Tree Throw (`tiny_toss_tree`): hurls the held tree at a target unit or point,
    /// consuming `Ef::TINY_TREE_GRAB` and splashing attack damage + bonus damage on impact.
    pub(crate) fn cast_tiny_toss_tree(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        if !self.alive(caster) || !self.has_effect(caster, Ef::TINY_TREE_GRAB) {
            return false;
        }
        let idx = lvl.min(3);
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::TINY_TOSS_TREE, target, None)
        else {
            return false;
        };
        let target_unit = match target {
            Target::Unit(id) => self.of_wire(id).filter(|&u| self.alive(u)),
            _ => None,
        };
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::TINY_TREE_GRAB
        });
        self.refresh_stats_of(caster);

        let speed = self.ab_int(caster, &TINY_TOSS_TREE, "speed", idx).max(1);
        let splash = self.ab_int(caster, &TINY_TOSS_TREE, "splash_radius", idx);
        let bonus = self.ab_int(caster, &TINY_TOSS_TREE, "bonus_damage", idx);
        let has_shard = self.has_shard(caster);
        self.spawn_tree_throw(
            caster,
            target_unit,
            from,
            to,
            speed,
            splash,
            bonus,
            Ab::TINY_TOSS_TREE,
            has_shard,
        );
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_tree_throw(
        &mut self,
        caster: Entity,
        target_unit: Option<Entity>,
        from: Vec2,
        dest: Vec2,
        speed: i32,
        splash_radius: i32,
        bonus_damage: i32,
        ability: Ab,
        apply_shard_slow: bool,
    ) {
        if self.tiny.tree_throws.len() >= MAX_TREE_THROWS {
            self.tiny.tree_throws.remove(0);
        }
        self.tiny.tree_throws.push(TreeThrowProj {
            caster,
            target_unit,
            pos: from,
            dest,
            speed,
            splash_radius,
            bonus_damage,
            ability,
            apply_shard_slow,
            ticks_left: 90,
        });
    }

    /// Scepter — Tree Volley (`tiny_tree_channel`): channels up to 2.5s throwing nearby trees
    /// every 0.5s toward the target area.
    pub(crate) fn tiny_tree_channel_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let (_, to, _) = self.validate_point_cast(caster, Ab::TINY_TREE_CHANNEL, target, None)?;
        if !self.throw_one_volley_tree(caster, to) {
            return None;
        }
        let interval = self
            .ab_ticks(caster, &TINY_TREE_CHANNEL, "interval", 0)
            .max(1);
        self.tiny.channels.retain(|c| c.caster != caster);
        if self.tiny.channels.len() >= MAX_TREE_CHANNELS {
            self.tiny.channels.remove(0);
        }
        self.tiny.channels.push(TreeChannelEntry {
            caster,
            target_pos: to,
            next_throw_tick: self.tick.saturating_add(interval),
        });
        Some(CooldownAdjust::None)
    }

    pub(crate) fn tiny_tree_channel_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(pos) = self.tiny.channels.iter().position(|c| c.caster == caster) else {
            return false;
        };
        let entry = self.tiny.channels[pos];
        if self.tick < entry.next_throw_tick {
            return true;
        }
        if !self.throw_one_volley_tree(caster, entry.target_pos) {
            self.tiny.channels.remove(pos);
            return false;
        }
        let interval = self
            .ab_ticks(caster, &TINY_TREE_CHANNEL, "interval", 0)
            .max(1);
        self.tiny.channels[pos].next_throw_tick = self.tick.saturating_add(interval);
        true
    }

    pub(crate) fn tiny_tree_channel_ends(&mut self, caster: Entity, _target: Target) {
        self.tiny.channels.retain(|c| c.caster != caster);
    }

    fn throw_one_volley_tree(&mut self, caster: Entity, to: Vec2) -> bool {
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let grab_r = self.ab_aoe(caster, &TINY_TREE_CHANNEL, "tree_grab_radius", 0);
        let Some(tree) = self.trees.nearest(from, rules::units(grab_r)) else {
            return false;
        };
        let tree_spot = self.trees.spot(tree).unwrap_or(from);
        self.fell_tree(tree, caster);
        let speed = self.ab_int(caster, &TINY_TREE_CHANNEL, "speed", 0).max(1);
        let splash = self.ab_int(caster, &TINY_TREE_CHANNEL, "splash_radius", 0);
        let tg_lvl = self.carried_level(caster, Ab::TINY_TREE_GRAB);
        let bonus = if tg_lvl > 0 {
            self.ab_int(
                caster,
                &TINY_TREE_GRAB,
                "bonus_damage",
                usize::from(tg_lvl - 1).min(3),
            )
        } else {
            0
        };
        self.spawn_tree_throw(
            caster,
            None,
            tree_spot,
            to,
            speed,
            splash,
            bonus,
            Ab::TINY_TREE_CHANNEL,
            false,
        );
        true
    }

    fn tick_tiny_tree_throws(&mut self) {
        let mut idx = 0;
        while idx < self.tiny.tree_throws.len() {
            let mut proj = self.tiny.tree_throws[idx];
            if let Some(tu) = proj.target_unit
                && self.alive(tu)
                && let Some(p) = self.pos(tu)
            {
                proj.dest = p;
            }
            let step = per_tick(Fixed::from_int(proj.speed));
            let next = move_towards(proj.pos, proj.dest, step);
            let arrived = next == proj.dest || proj.ticks_left <= 1;
            if arrived {
                self.tiny.tree_throws.remove(idx);
                self.impact_tree_throw(proj);
            } else {
                proj.pos = next;
                proj.ticks_left -= 1;
                self.tiny.tree_throws[idx] = proj;
                idx += 1;
            }
        }
    }

    fn impact_tree_throw(&mut self, proj: TreeThrowProj) {
        let base_atk = self.stats.get(proj.caster).map_or(60, |s| s.damage);
        let bonus_damage = if proj.ability == Ab::TINY_TREE_CHANNEL
            && self.has_effect(proj.caster, Ef::TINY_TREE_GRAB)
            && self.carried_level(proj.caster, Ab::TINY_TREE_GRAB) > 0
        {
            0
        } else {
            proj.bonus_damage
        };
        let total_dmg = base_atk.saturating_add(bonus_damage).max(1);
        let slow_ms = self.ab_int(proj.caster, &TINY_GROW, "land_movement_slow", 0);
        let slow_as = self.ab_int(proj.caster, &TINY_GROW, "land_attack_slow", 0);
        let slow_ticks = self.ab_ticks(proj.caster, &TINY_GROW, "land_debuff_duration", 0);
        let slow_mod = Mk::StatMod {
            effect: Ef::TINY_GROW_LAND_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(slow_ms as i16),
                attack_speed: -(slow_as as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };

        for enemy in self.enemies_in_radius(proj.caster, proj.dest, proj.splash_radius, true) {
            self.hits.push_back(Hit::spell(
                Some(proj.caster),
                Some(Inflictor::Ability(proj.ability)),
                enemy,
                total_dmg,
                Dk::Physical,
                rules::NOMINAL_BP,
            ));
            if proj.apply_shard_slow && slow_ticks > 0 && !self.is_debuff_immune(enemy) {
                let dur = resisted_ticks(&self.stats, enemy, slow_mod, slow_ticks);
                self.apply_ability_mod(
                    enemy,
                    slow_mod,
                    Some(proj.caster),
                    proj.ability,
                    Some(dur.max(1)),
                );
            }
        }
    }

    /// On-attack-landed hook for Tree Grab: bonus building damage, directional splash/cleave,
    /// and charge consumption.
    pub(crate) fn on_attack_landed_tiny(&mut self, attacker: Entity, victim: Entity, dealt: i32) {
        if !self.has_effect(attacker, Ef::TINY_TREE_GRAB) || self.wears_illusion(attacker) {
            return;
        }
        let tg_lvl = self.carried_level(attacker, Ab::TINY_TREE_GRAB);
        let idx = usize::from(tg_lvl.saturating_sub(1)).min(3);

        // Bonus building damage (`bonus_damage_buildings` % of attack damage).
        if self
            .kind
            .get(victim)
            .is_some_and(|&k| kind_def(k).structure)
        {
            let bldg_pct = self.ab_int(attacker, &TINY_TREE_GRAB, "bonus_damage_buildings", idx);
            let bonus_dmg = (i64::from(dealt.max(0)) * i64::from(bldg_pct) / 100) as i32;
            if bonus_dmg > 0 {
                self.hits.push_back(Hit::spell(
                    Some(attacker),
                    Some(Inflictor::Ability(Ab::TINY_TREE_GRAB)),
                    victim,
                    bonus_dmg,
                    Dk::Physical,
                    rules::NOMINAL_BP,
                ));
            }
        } else if let (Some(from), Some(vpos)) = (self.pos(attacker), self.pos(victim)) {
            // Directional cleave/splash behind victim.
            let splash_pct = self.ab_int(attacker, &TINY_TREE_GRAB, "splash_pct", idx);
            let splash_range = self.ab_aoe(attacker, &TINY_TREE_GRAB, "splash_range", idx);
            let splash_width = self.ab_int(attacker, &TINY_TREE_GRAB, "splash_width", idx);
            let splash_dmg = (i64::from(dealt.max(0)) * i64::from(splash_pct) / 100) as i32;
            if splash_dmg > 0 {
                let fallback = self
                    .transform
                    .get(attacker)
                    .map_or(bota_proto::Angle::default(), |t| t.facing);
                let (dx, dy, _) = unit_dir_milli(from, vpos, fallback);
                let dir = Vec2::from_ints(dx, dy);
                for other in self.enemies_in_cone(
                    attacker,
                    from,
                    dir,
                    splash_range,
                    splash_width / 2,
                    splash_width,
                    true,
                ) {
                    if other == victim {
                        continue;
                    }
                    self.hits.push_back(Hit::spell(
                        Some(attacker),
                        Some(Inflictor::Ability(Ab::TINY_TREE_GRAB)),
                        other,
                        splash_dmg,
                        Dk::Physical,
                        rules::NOMINAL_BP,
                    ));
                }
            }
        }

        self.spend_tree_grab_charge(attacker);
    }

    fn spend_tree_grab_charge(&mut self, attacker: Entity) {
        // Decrement Tree Grab charge; remove when depleted.
        let mut depleted = false;
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in &mut mods.0 {
                if let Mk::Stacks {
                    effect: Ef::TINY_TREE_GRAB,
                    stacks,
                    ..
                } = &mut m.kind
                {
                    if *stacks <= 1 {
                        depleted = true;
                    } else {
                        *stacks -= 1;
                    }
                    break;
                }
            }
        }
        if depleted {
            self.remove_modifiers_where(attacker, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == Ef::TINY_TREE_GRAB
            });
            self.refresh_stats_of(attacker);
        }
    }

    fn tick_tiny_charges(&mut self) {
        for i in 0..self.tiny.toss_charges.len() {
            let unit = self.tiny.toss_charges[i].unit;
            let lvl = self.carried_level(unit, Ab::TINY_TOSS);
            let max_c = if lvl > 0 {
                self.ab_int(unit, &TINY_TOSS, "AbilityCharges", usize::from(lvl - 1))
                    .clamp(0, i32::from(u8::MAX)) as u8
            } else {
                0
            };
            if max_c == 0 {
                continue;
            }
            let entry = &mut self.tiny.toss_charges[i];
            if entry.charges < max_c && entry.restore_ticks > 0 {
                entry.restore_ticks -= 1;
                if entry.restore_ticks == 0 {
                    entry.charges += 1;
                    if entry.charges < max_c {
                        let raw_cd = self.ability_cooldown(unit, Ab::TINY_TOSS, lvl);
                        self.tiny.toss_charges[i].restore_ticks =
                            raw_cd.clamp(1, u32::from(u16::MAX)) as u16;
                    }
                }
            }
        }
    }

    /// Per-tick Tiny state update.
    pub(crate) fn tick_tiny(&mut self) {
        if self.tiny.avalanches.is_empty()
            && self.tiny.tosses.is_empty()
            && self.tiny.tree_throws.is_empty()
            && self.tiny.toss_charges.is_empty()
        {
            return;
        }
        self.tick_tiny_avalanches();
        self.tick_tiny_tosses();
        self.tick_tiny_tree_throws();
        self.tick_tiny_charges();
    }

    /// Refreshes L25L Toss charges to full (called by `refresh_cooldowns`).
    pub(crate) fn refresh_tiny_charges(&mut self, unit: Entity) {
        let lvl = self.carried_level(unit, Ab::TINY_TOSS);
        let max_c = if lvl > 0 {
            self.ab_int(unit, &TINY_TOSS, "AbilityCharges", usize::from(lvl - 1))
                .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        for entry in &mut self.tiny.toss_charges {
            if entry.unit == unit {
                entry.charges = max_c;
                entry.restore_ticks = 0;
            }
        }
    }

    /// Cleans Tiny per-unit state on death, reincarnation, or hero reset.
    pub(crate) fn teardown_tiny(&mut self, entity: Entity, full: bool) {
        self.tiny.channels.retain(|c| c.caster != entity);
        self.tiny.tosses.retain(|t| t.grabbed != entity);
        if full {
            self.tiny.avalanches.retain(|a| a.caster != entity);
            let mut tosses = std::mem::take(&mut self.tiny.tosses);
            tosses.retain(|toss| {
                if toss.caster != entity {
                    return true;
                }
                let at = self.pos(toss.grabbed).unwrap_or(toss.from);
                self.finish_toss_motion(toss.grabbed, at);
                false
            });
            self.tiny.tosses = tosses;
            self.tiny.tree_throws.retain(|t| t.caster != entity);
            self.tiny.toss_charges.retain(|c| c.unit != entity);
        }
    }
}

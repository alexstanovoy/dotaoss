//! Hoodwink (`npc_dota_hero_hoodwink`) abilities: Acorn Shot, Bushwhack, Scurry,
//! Decoy (Aghanim's Scepter), Hunter's Boomerang (Aghanim's Shard), Sharpshooter / Release,
//! and Mistwoods Wayfarer (innate).

use bota_core::heroes::hoodwink::data::{
    HOODWINK_ACORN_SHOT, HOODWINK_BUSHWHACK, HOODWINK_DECOY, HOODWINK_HUNTERS_BOOMERANG,
    HOODWINK_MISTWOODS_WAYFARER, HOODWINK_SCURRY, HOODWINK_SHARPSHOOTER,
};
use bota_core::{
    Buff, Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, Stat, StatDelta,
    clamp_to_map, isqrt64, kind_def, move_towards, per_tick, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::ground_wave::unit_dir_milli;
use super::illusion::{IllusionLifetime, IllusionSpec};
use super::modifiers::resisted_ticks;
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Hit, InstantAttackSpec, Landed, Missed, Purpose, RemovalReason, World, wire_id,
};

const MAX_ACORNS: usize = 32;
const MAX_NETS: usize = 32;
const MAX_TRAPS: usize = 32;
const MAX_DECOYS: usize = 16;
const MAX_BOOMERANGS: usize = 16;
const MAX_SHARPSHOOTERS: usize = 16;
const MAX_BOLTS: usize = 16;
const MAX_RECOILS: usize = 16;
const MAX_HW_CHARGES: usize = 32;
const ACORN_TREE_DURATION_TICKS: u32 = 20 * rules::TICKS_PER_SECOND;

/// Active Acorn Shot projectile or pending bounce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcornProj {
    pub caster: Entity,
    pub target_unit: Option<Entity>,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed: i32,
    pub bounces_left: u8,
    pub level: u8,
    pub delay_ticks: u8,
    pub plant_tree: bool,
    pub last_hit: Option<Entity>,
    pub ticks_left: u16,
}

state_hash!(AcornProj {
    caster,
    target_unit,
    pos,
    dest,
    speed,
    bounces_left,
    level,
    delay_ticks,
    plant_tree,
    last_hit,
    ticks_left
});

/// Active Bushwhack net projectile in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BushwhackNet {
    pub caster: Entity,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed: i32,
    pub radius: i32,
    pub level: u8,
    pub ticks_left: u16,
}

state_hash!(BushwhackNet {
    caster,
    pos,
    dest,
    speed,
    radius,
    level,
    ticks_left
});

/// Active Bushwhack trap binding a victim to a standing tree spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BushwhackTrap {
    pub victim: Entity,
    pub tree_pos: Vec2,
}

state_hash!(BushwhackTrap { victim, tree_pos });

/// Active Decoy illusion waiting to counter-Bushwhack attackers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecoyEntry {
    pub owner: Entity,
    pub illusion: Entity,
    pub detonate_radius: i32,
    pub stun_ticks: u16,
}

state_hash!(DecoyEntry {
    owner,
    illusion,
    detonate_radius,
    stun_ticks
});

/// Active Hunter's Boomerang curved projectile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoomerangProj {
    pub caster: Entity,
    pub start: Vec2,
    pub apex: Vec2,
    pub control: Vec2,
    pub returning: bool,
    pub elapsed: u16,
    pub leg_ticks: u16,
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub spell_amp: i16,
    pub mark_ticks: u16,
    pub hit: Vec<Entity>,
}

state_hash!(BoomerangProj {
    caster,
    start,
    apex,
    control,
    returning,
    elapsed,
    leg_ticks,
    radius,
    damage,
    slow_pct,
    spell_amp,
    mark_ticks,
    hit
});

/// Active Sharpshooter windup state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharpshooterCharge {
    pub caster: Entity,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub started_tick: u32,
    pub max_charge_ticks: u16,
    pub misfire_ticks: u16,
    pub level: u8,
}

state_hash!(SharpshooterCharge {
    caster,
    dir_x_milli,
    dir_y_milli,
    started_tick,
    max_charge_ticks,
    misfire_ticks,
    level
});

/// Active Sharpshooter high-speed bolt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharpshooterBolt {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed: i32,
    pub width: i32,
    pub vision: i32,
    pub remaining_dist: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub debuff_ticks: u16,
    pub hit_creeps: Vec<Entity>,
}

state_hash!(SharpshooterBolt {
    caster,
    team,
    pos,
    dir_x_milli,
    dir_y_milli,
    speed,
    width,
    vision,
    remaining_dist,
    damage,
    slow_pct,
    debuff_ticks,
    hit_creeps
});

/// Active Sharpshooter backward recoil movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharpshooterRecoil {
    pub caster: Entity,
    pub from: Vec2,
    pub dest: Vec2,
    pub elapsed: u16,
    pub total_ticks: u16,
}

state_hash!(SharpshooterRecoil {
    caster,
    from,
    dest,
    elapsed,
    total_ticks
});

/// Per-unit charge tracker for Scurry and L25L Acorn Shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HwCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(HwCharges {
    unit,
    charges,
    restore_ticks
});

/// Match-scoped Hoodwink runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HoodwinkState {
    pub acorns: Vec<AcornProj>,
    pub nets: Vec<BushwhackNet>,
    pub traps: Vec<BushwhackTrap>,
    pub decoys: Vec<DecoyEntry>,
    pub boomerangs: Vec<BoomerangProj>,
    pub sharpshooters: Vec<SharpshooterCharge>,
    pub bolts: Vec<SharpshooterBolt>,
    pub recoils: Vec<SharpshooterRecoil>,
    pub scurry_charges: Vec<HwCharges>,
    pub acorn_charges: Vec<HwCharges>,
}

impl StateHash for HoodwinkState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.acorns.is_empty()
            && self.nets.is_empty()
            && self.traps.is_empty()
            && self.decoys.is_empty()
            && self.boomerangs.is_empty()
            && self.sharpshooters.is_empty()
            && self.bolts.is_empty()
            && self.recoils.is_empty()
            && self.scurry_charges.is_empty()
            && self.acorn_charges.is_empty()
        {
            return;
        }
        fnv.u8(0x8f);
        self.acorns.state_hash(fnv);
        self.nets.state_hash(fnv);
        self.traps.state_hash(fnv);
        self.decoys.state_hash(fnv);
        self.boomerangs.state_hash(fnv);
        self.sharpshooters.state_hash(fnv);
        self.bolts.state_hash(fnv);
        self.recoils.state_hash(fnv);
        self.scurry_charges.state_hash(fnv);
        self.acorn_charges.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for HoodwinkState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            traps: vec![BushwhackTrap {
                victim: crate::engine::Specimen::low(),
                tree_pos: Vec2::from_ints(50, 60),
            }],
            ..Self::default()
        }
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

fn quad_bezier(p0: Vec2, p1: Vec2, p2: Vec2, num: i64, den: i64) -> Vec2 {
    let u = den - num;
    let d2 = (den * den).max(1);
    let x = (u * u * i64::from(p0.x.raw)
        + 2 * u * num * i64::from(p1.x.raw)
        + num * num * i64::from(p2.x.raw))
        / d2;
    let y = (u * u * i64::from(p0.y.raw)
        + 2 * u * num * i64::from(p1.y.raw)
        + num * num * i64::from(p2.y.raw))
        / d2;
    Vec2 {
        x: Fixed { raw: x as i32 },
        y: Fixed { raw: y as i32 },
    }
}

impl World {
    /// Innate — Mistwoods Wayfarer: deterministically redirects enemy attacks onto nearby trees
    /// when the defender owns `HOODWINK_MISTWOODS_WAYFARER` (not broken, not illusion).
    pub(crate) fn filter_mistwoods_wayfarer_hits(&mut self) {
        if self.hits.is_empty() {
            return;
        }
        let mut i = 0;
        let mut roll_idx = 0u32;
        while i < self.hits.len() {
            let hit = self.hits[i];
            if !hit.attack {
                i += 1;
                continue;
            }
            let victim = hit.target;
            if !self.alive(victim)
                || self.broken(victim)
                || self.wears_illusion(victim)
                || !self.has_ability_or_innate(victim, Ab::HOODWINK_MISTWOODS_WAYFARER)
            {
                i += 1;
                continue;
            }
            let Some(vpos) = self.pos(victim) else {
                i += 1;
                continue;
            };
            let radius = self.ab_aoe(victim, &HOODWINK_MISTWOODS_WAYFARER, "radius", 0);
            let Some(tree) = self.trees.nearest(vpos, rules::units(radius)) else {
                i += 1;
                continue;
            };
            let base_chance =
                self.ab_int(victim, &HOODWINK_MISTWOODS_WAYFARER, "redirect_chance", 0);
            let hero_lvl = i32::from(self.level.get(victim).map_or(1, |l| l.0.max(1)));
            let chance = (base_chance + hero_lvl).clamp(0, 100) as u32;
            roll_idx += 1;
            let mut rng = self.rng.for_unit(
                Purpose::Evasion,
                wire_id(victim),
                (self.tick.wrapping_mul(31).wrapping_add(roll_idx) & 0xff) as u8,
            );
            if rng.below(100) < chance {
                self.fell_tree(tree, hit.source.unwrap_or(victim));
                self.missed.push_back(Missed {
                    source: hit.source,
                    target: victim,
                });
                self.hits.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Q — Acorn Shot: unit- or point-targeted bouncing instant attack. Point casts plant a
    /// temporary tree at the landing spot and bounce from it.
    pub(crate) fn cast_acorn_shot(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let idx = lvl.min(3);
        let (from, to, _side) =
            self.validate_point_cast(caster, Ab::HOODWINK_ACORN_SHOT, target, None)?;
        let target_unit = match target {
            Target::Unit(id) if !self.ability_auto_cast(caster, Ab::HOODWINK_ACORN_SHOT) => {
                Some(self.of_wire(id).filter(|&u| self.alive(u))?)
            }
            _ => None,
        };

        // L25L `+2 Acorn Shot Charges`.
        let max_charges = self.ab_int(caster, &HOODWINK_ACORN_SHOT, "AbilityCharges", idx);
        let adjust = if max_charges > 0 {
            let max_c = max_charges.clamp(1, i32::from(u8::MAX)) as u8;
            let raw_cd = self.ability_cooldown(caster, Ab::HOODWINK_ACORN_SHOT, (idx + 1) as u8);
            let restore = raw_cd.clamp(1, u32::from(u16::MAX)) as u16;
            let slot_cd = self.spend_hw_charge(false, caster, max_c, restore)?;
            CooldownAdjust::Set(slot_cd)
        } else {
            CooldownAdjust::None
        };

        if let Some(on) = target_unit
            && self.foes(caster, on)
            && !self.resolve_unit_spell_target(
                caster,
                on,
                Ab::HOODWINK_ACORN_SHOT,
                self.item_wave_c.reflecting,
            )
        {
            return Some(adjust);
        }

        let speed = self
            .ab_int(caster, &HOODWINK_ACORN_SHOT, "projectile_speed", idx)
            .max(1);
        let bounces = self
            .ab_int(caster, &HOODWINK_ACORN_SHOT, "bounce_count", idx)
            .clamp(0, i32::from(u8::MAX)) as u8;
        if self.hoodwink.acorns.len() >= MAX_ACORNS {
            self.hoodwink.acorns.remove(0);
        }
        self.hoodwink.acorns.push(AcornProj {
            caster,
            target_unit,
            pos: from,
            dest: to,
            speed,
            bounces_left: bounces,
            level: idx as u8,
            delay_ticks: 0,
            plant_tree: target_unit.is_none(),
            last_hit: None,
            ticks_left: 90,
        });
        Some(adjust)
    }

    fn tick_acorns(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.acorns.len() {
            let mut acorn = self.hoodwink.acorns[idx];
            if acorn.delay_ticks > 0 {
                acorn.delay_ticks -= 1;
                self.hoodwink.acorns[idx] = acorn;
                idx += 1;
                continue;
            }
            if let Some(tu) = acorn.target_unit
                && self.alive(tu)
                && let Some(p) = self.pos(tu)
            {
                acorn.dest = p;
            }
            let step = per_tick(Fixed::from_int(acorn.speed));
            let next = move_towards(acorn.pos, acorn.dest, step);
            let arrived = next == acorn.dest || acorn.ticks_left <= 1;
            if !arrived {
                acorn.pos = next;
                acorn.ticks_left -= 1;
                self.hoodwink.acorns[idx] = acorn;
                idx += 1;
                continue;
            }

            if let Some(bounce) = self.bounce_acorn(acorn) {
                self.hoodwink.acorns[idx] = bounce;
                idx += 1;
            } else {
                self.hoodwink.acorns.remove(idx);
            }
        }
    }

    fn bounce_acorn(&mut self, acorn: AcornProj) -> Option<AcornProj> {
        let lvl = usize::from(acorn.level);
        let impact_pos = acorn.dest;
        let mut hit_unit = None;
        if acorn.plant_tree {
            self.trees.plant(
                impact_pos,
                self.tick.saturating_add(ACORN_TREE_DURATION_TICKS),
            );
            self.lay_sight_block();
            self.lay_passability();
        } else if let Some(victim) = acorn.target_unit
            && self.alive(victim)
            && self.foes(acorn.caster, victim)
        {
            self.apply_acorn_hit(acorn.caster, victim, lvl);
            hit_unit = Some(victim);
        }

        if acorn.bounces_left == 0 {
            return None;
        }
        let bounce_r = self.ab_int(acorn.caster, &HOODWINK_ACORN_SHOT, "bounce_range", lvl);
        let mut candidates: Vec<Entity> = self
            .enemies_in_radius(acorn.caster, impact_pos, bounce_r, true)
            .into_iter()
            .filter(|&e| Some(e) != hit_unit)
            .collect();
        if candidates.is_empty() {
            return None;
        }
        candidates.sort_by_key(|&e| {
            self.pos(e)
                .map_or(i64::MAX, |p| p.distance_squared(impact_pos))
        });
        let mut rng =
            self.rng
                .for_unit(Purpose::SeedShot, wire_id(acorn.caster), acorn.bounces_left);
        let chosen = candidates[rng.below(candidates.len() as u32) as usize];
        let next_dest = self.pos(chosen).unwrap_or(impact_pos);
        let delay = self
            .ab_ticks(acorn.caster, &HOODWINK_ACORN_SHOT, "bounce_delay", lvl)
            .clamp(1, u32::from(u8::MAX)) as u8;
        Some(AcornProj {
            caster: acorn.caster,
            target_unit: Some(chosen),
            pos: impact_pos,
            dest: next_dest,
            speed: acorn.speed,
            bounces_left: acorn.bounces_left - 1,
            level: acorn.level,
            delay_ticks: delay,
            plant_tree: false,
            last_hit: hit_unit,
            ticks_left: 60,
        })
    }

    fn apply_acorn_hit(&mut self, caster: Entity, victim: Entity, lvl: usize) {
        let bonus = self.ab_int(caster, &HOODWINK_ACORN_SHOT, "acorn_shot_damage", lvl);
        let pct = self.ab_int(caster, &HOODWINK_ACORN_SHOT, "base_damage_pct", lvl);
        let scale_bp = ((i64::from(pct) * i64::from(rules::NOMINAL_BP)) / 100)
            .clamp(0, i64::from(u16::MAX)) as u16;
        let mut spec = InstantAttackSpec::with_procs(caster, victim);
        spec.bonus_flat_damage = bonus;
        spec.damage_scale_bp = scale_bp;
        spec.can_miss = false;
        spec.true_strike = true;
        self.perform_instant_attack(spec);

        if !self.is_debuff_immune(victim) {
            let slow = self.ab_int(caster, &HOODWINK_ACORN_SHOT, "slow", lvl) as i16;
            let dur = self.ab_ticks(caster, &HOODWINK_ACORN_SHOT, "debuff_duration", lvl);
            let slow_mod = Mk::StatMod {
                effect: Ef::HOODWINK_ACORN_SHOT_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            let res_dur = resisted_ticks(&self.stats, victim, slow_mod, dur);
            self.apply_ability_mod(
                victim,
                slow_mod,
                Some(caster),
                Ab::HOODWINK_ACORN_SHOT,
                Some(res_dur.max(1)),
            );
        }
    }

    /// W — Bushwhack: throws a net to target point; if a tree stands in the radius, pulls enemies
    /// to the nearest tree, stunning and dealing Magical DoT (BKB takes damage without stun).
    pub(crate) fn cast_bushwhack(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let idx = lvl.min(3);
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::HOODWINK_BUSHWHACK, target, None)
        else {
            return false;
        };
        let speed = self
            .ab_int(caster, &HOODWINK_BUSHWHACK, "projectile_speed", idx)
            .max(1);
        let radius = self.ab_int(caster, &HOODWINK_BUSHWHACK, "trap_radius", idx);
        if self.hoodwink.nets.len() >= MAX_NETS {
            self.hoodwink.nets.remove(0);
        }
        self.hoodwink.nets.push(BushwhackNet {
            caster,
            pos: from,
            dest: to,
            speed,
            radius,
            level: idx as u8,
            ticks_left: 90,
        });
        true
    }

    fn tick_nets(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.nets.len() {
            let mut net = self.hoodwink.nets[idx];
            let step = per_tick(Fixed::from_int(net.speed));
            let next = move_towards(net.pos, net.dest, step);
            let arrived = next == net.dest || net.ticks_left <= 1;
            if arrived {
                self.hoodwink.nets.remove(idx);
                self.detonate_bushwhack(
                    net.caster,
                    net.dest,
                    net.radius,
                    usize::from(net.level),
                    None,
                );
            } else {
                net.pos = next;
                net.ticks_left -= 1;
                self.hoodwink.nets[idx] = net;
                idx += 1;
            }
        }
    }

    fn detonate_bushwhack(
        &mut self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        lvl: usize,
        stun_override: Option<u32>,
    ) {
        let widened_r = self.widened_of(caster, radius);
        let Some(tree) = self.trees.nearest(center, widened_r) else {
            return;
        };
        let Some(tree_pos) = self.trees.spot(tree) else {
            return;
        };
        let total_dmg = self.ab_int(caster, &HOODWINK_BUSHWHACK, "total_damage", lvl);
        let base_dur = stun_override
            .unwrap_or_else(|| self.ab_ticks(caster, &HOODWINK_BUSHWHACK, "debuff_duration", lvl));
        let interval = 9u16; // 0.3s beats
        let beats = (base_dur / u32::from(interval)).max(1) as i32;
        let per_beat = (total_dmg / beats).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let trap_mod = Mk::Periodic {
            effect: Ef::HOODWINK_BUSHWHACK_TRAP,
            dispel: CoreDispel::Strong,
            interval_ticks: interval,
            amount: per_beat,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::STUNNED,
        };

        for enemy in self.enemies_in_radius(caster, center, radius, true) {
            if !self.is_debuff_immune(enemy) {
                self.trap_bushwhack_enemy(caster, enemy, tree_pos, trap_mod, base_dur);
            } else if stun_override.is_none() {
                // 7.42 BKB rule: Magical damage still hits BKB'd enemies (mitigated by +60% MR),
                // without stun or pull.
                self.hits.push_back(Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(Ab::HOODWINK_BUSHWHACK)),
                    enemy,
                    total_dmg,
                    Dk::Magical,
                    amp,
                ));
            }
        }
    }

    fn trap_bushwhack_enemy(
        &mut self,
        caster: Entity,
        enemy: Entity,
        tree_pos: Vec2,
        trap_mod: Mk,
        base_dur: u32,
    ) {
        let landed = self.resolve_landing_for(enemy, tree_pos).at;
        if let Some(tr) = self.transform.get_mut(enemy) {
            tr.pos = landed;
        }
        self.forget_walk(enemy);
        let dur = resisted_ticks(&self.stats, enemy, trap_mod, base_dur).max(1);
        self.apply_ability_mod(
            enemy,
            trap_mod,
            Some(caster),
            Ab::HOODWINK_BUSHWHACK,
            Some(dur),
        );
        self.hoodwink.traps.retain(|t| t.victim != enemy);
        if self.hoodwink.traps.len() >= MAX_TRAPS {
            self.hoodwink.traps.remove(0);
        }
        self.hoodwink.traps.push(BushwhackTrap {
            victim: enemy,
            tree_pos,
        });
    }

    fn tick_traps(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.traps.len() {
            let trap = self.hoodwink.traps[idx];
            if !self.alive(trap.victim)
                || !self.has_effect(trap.victim, Ef::HOODWINK_BUSHWHACK_TRAP)
            {
                self.hoodwink.traps.remove(idx);
                continue;
            }
            // If the bound tree was felled, release the trap immediately.
            let still_stands = self
                .trees
                .nearest(trap.tree_pos, rules::units(rules::TREE_RADIUS))
                .is_some();
            if !still_stands {
                self.remove_modifiers_where(trap.victim, RemovalReason::Replaced, |h| {
                    h.kind.effect_id() == Ef::HOODWINK_BUSHWHACK_TRAP
                });
                self.hoodwink.traps.remove(idx);
            } else {
                idx += 1;
            }
        }
    }

    /// E — Scurry: spends a charge to grant bonus movement speed and tree-walking (`FREE_PATHING`).
    pub(crate) fn cast_scurry(&mut self, caster: Entity, lvl: usize) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let idx = lvl.min(3);
        let max_c = self
            .ab_int(caster, &HOODWINK_SCURRY, "AbilityCharges", idx)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let raw_restore = self.ab_ticks(caster, &HOODWINK_SCURRY, "AbilityChargeRestoreTime", idx);
        let restore = self
            .cooldown_after_rate(caster, raw_restore)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let slot_cd = self.spend_hw_charge(true, caster, max_c, restore)?;

        let ms_pct = self.ab_int(caster, &HOODWINK_SCURRY, "movement_speed_pct", idx) as i16;
        let dur = self.ab_ticks(caster, &HOODWINK_SCURRY, "duration", idx);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::HOODWINK_SCURRY_ACTIVE,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: ms_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::PHASED.and(ModFlags::FREE_PATHING),
            },
            Some(caster),
            Ab::HOODWINK_SCURRY,
            Some(dur.max(1)),
        );
        self.refresh_stats_of(caster);
        Some(CooldownAdjust::Set(slot_cd))
    }

    fn spend_hw_charge(
        &mut self,
        is_scurry: bool,
        unit: Entity,
        max_c: u8,
        restore: u16,
    ) -> Option<u32> {
        let table = if is_scurry {
            &mut self.hoodwink.scurry_charges
        } else {
            &mut self.hoodwink.acorn_charges
        };
        let pos = table
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                if table.len() >= MAX_HW_CHARGES {
                    table.remove(0);
                }
                table.push(HwCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                table.len() - 1
            });
        let entry = &mut table[pos];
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

    /// Scepter — Decoy: turns caster invisible with bonus movement speed and spawns a decoy
    /// illusion that counter-Bushwhacks attackers when damaged.
    pub(crate) fn cast_decoy(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(tr) = self.transform.get(caster).copied() else {
            return false;
        };
        let dur = self.ab_ticks(caster, &HOODWINK_DECOY, "duration", 0).max(1);
        let ms = self.ab_int(caster, &HOODWINK_DECOY, "movement_speed", 0) as i16;
        let radius = self.ab_int(caster, &HOODWINK_DECOY, "decoy_detonate_radius", 0);
        let stun_ticks = self
            .ab_ticks(caster, &HOODWINK_DECOY, "decoy_stun_duration", 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let taken_pct = self.ab_int(caster, &HOODWINK_DECOY, "images_take_damage_percent", 0);
        let taken_bp = ((i64::from(taken_pct) * i64::from(rules::NOMINAL_BP)) / 100) as i32;

        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::HOODWINK_DECOY_INVIS,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: ms,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::INVISIBLE.and(ModFlags::PHASED),
            },
            Some(caster),
            Ab::HOODWINK_DECOY,
            Some(dur),
        );
        if let Some(illusion) = self.spawn_illusion(IllusionSpec {
            owner: caster,
            template_unit: caster,
            pos: tr.pos,
            facing: tr.facing,
            dealt_bp: 0,
            taken_bp: taken_bp.max(rules::NOMINAL_BP),
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(Ab::HOODWINK_DECOY)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: Some((0, 0)),
            copy_hp_mana: true,
        }) {
            self.apply_ability_mod(
                illusion,
                Mk::StatMod {
                    effect: Ef::HOODWINK_DECOY_ILLUSION,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::HOODWINK_DECOY,
                Some(dur),
            );
            if self.hoodwink.decoys.len() >= MAX_DECOYS {
                self.hoodwink.decoys.remove(0);
            }
            self.hoodwink.decoys.push(DecoyEntry {
                owner: caster,
                illusion,
                detonate_radius: radius,
                stun_ticks,
            });
        }
        true
    }

    /// On-damage hook: when an enemy damages a Decoy illusion, detonate it into a tree +
    /// counter-Bushwhack!
    pub(crate) fn on_damage_hoodwink(&mut self, felt: &[Landed]) {
        if self.hoodwink.decoys.is_empty() {
            return;
        }
        let mut to_detonate = Vec::new();
        for blow in felt {
            if blow.dealt <= 0 {
                continue;
            }
            let matched = self
                .hoodwink
                .decoys
                .iter()
                .position(|d| d.illusion == blow.target)
                .filter(|&pos| {
                    let owner = self.hoodwink.decoys[pos].owner;
                    blow.source.is_some_and(|src| self.foes(owner, src))
                });
            if let Some(pos) = matched {
                let entry = self.hoodwink.decoys.remove(pos);
                to_detonate.push(entry);
            }
        }
        for decoy in to_detonate {
            let Some(pos) = self.pos(decoy.illusion) else {
                continue;
            };
            self.despawn(decoy.illusion);
            self.trees
                .plant(pos, self.tick.saturating_add(ACORN_TREE_DURATION_TICKS));
            self.lay_sight_block();
            self.lay_passability();
            let bw_lvl = self
                .carried_level(decoy.owner, Ab::HOODWINK_BUSHWHACK)
                .saturating_sub(1);
            self.detonate_bushwhack(
                decoy.owner,
                pos,
                decoy.detonate_radius,
                usize::from(bw_lvl),
                Some(u32::from(decoy.stun_ticks)),
            );
        }
    }

    /// Shard — Hunter's Boomerang: throws a curved returning boomerang dealing Magical damage
    /// and applying slow + incoming spell damage vulnerability mark.
    pub(crate) fn cast_hunters_boomerang(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::HOODWINK_HUNTERS_BOOMERANG, target, None)
        else {
            return false;
        };
        let speed = self
            .ab_int(caster, &HOODWINK_HUNTERS_BOOMERANG, "speed", 0)
            .max(1);
        let radius = self.ab_int(caster, &HOODWINK_HUNTERS_BOOMERANG, "radius", 0);
        let damage = self.ab_int(caster, &HOODWINK_HUNTERS_BOOMERANG, "damage", 0);
        let slow_pct = self.ab_int(caster, &HOODWINK_HUNTERS_BOOMERANG, "slow_pct", 0) as i16;
        let spell_amp = self.ab_int(caster, &HOODWINK_HUNTERS_BOOMERANG, "spell_amp", 0) as i16;
        let mark_ticks = self
            .ab_ticks(caster, &HOODWINK_HUNTERS_BOOMERANG, "mark_duration", 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let spread = self.ab_aoe(caster, &HOODWINK_HUNTERS_BOOMERANG, "spread", 0);
        let min_t = self
            .ab_ticks(caster, &HOODWINK_HUNTERS_BOOMERANG, "min_throw_duration", 0)
            .max(1);
        let max_t = self
            .ab_ticks(caster, &HOODWINK_HUNTERS_BOOMERANG, "max_throw_duration", 0)
            .max(min_t);
        let dist = dist_units(from, to);
        let raw_t =
            ((i64::from(dist) * i64::from(rules::TICKS_PER_SECOND)) / i64::from(speed)) as u32;
        let leg_ticks = raw_t.clamp(min_t, max_t).min(u32::from(u16::MAX)) as u16;

        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx, dy, _) = unit_dir_milli(from, to, fallback);
        let mid = Vec2 {
            x: Fixed {
                raw: ((i64::from(from.x.raw) + i64::from(to.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(from.y.raw) + i64::from(to.y.raw)) / 2) as i32,
            },
        };
        let off = i64::from(rules::units(spread / 2).raw);
        let control = Vec2 {
            x: Fixed {
                raw: (i64::from(mid.x.raw) - i64::from(dy) * off / 1000) as i32,
            },
            y: Fixed {
                raw: (i64::from(mid.y.raw) + i64::from(dx) * off / 1000) as i32,
            },
        };
        if self.hoodwink.boomerangs.len() >= MAX_BOOMERANGS {
            self.hoodwink.boomerangs.remove(0);
        }
        self.hoodwink.boomerangs.push(BoomerangProj {
            caster,
            start: from,
            apex: to,
            control,
            returning: false,
            elapsed: 0,
            leg_ticks,
            radius,
            damage,
            slow_pct,
            spell_amp,
            mark_ticks,
            hit: Vec::new(),
        });
        true
    }

    fn tick_boomerangs(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.boomerangs.len() {
            let b = &mut self.hoodwink.boomerangs[idx];
            b.elapsed += 1;
            let (caster, returning, elapsed, leg_ticks, start, apex, control) = (
                b.caster,
                b.returning,
                b.elapsed,
                b.leg_ticks,
                b.start,
                b.apex,
                b.control,
            );
            let (from, dest) = if returning {
                (apex, self.pos(caster).unwrap_or(start))
            } else {
                (start, apex)
            };
            let cur = quad_bezier(
                from,
                control,
                dest,
                i64::from(elapsed),
                i64::from(leg_ticks.max(1)),
            );
            self.hit_boomerang_enemies(idx, cur);
            if elapsed >= leg_ticks {
                if returning {
                    self.hoodwink.boomerangs.remove(idx);
                    continue;
                }
                self.start_boomerang_return(idx);
            }
            idx += 1;
        }
    }

    fn hit_boomerang_enemies(&mut self, idx: usize, cur: Vec2) {
        let b = &self.hoodwink.boomerangs[idx];
        let (caster, radius, damage, slow, amp_pct, mark_ticks) = (
            b.caster,
            b.radius,
            b.damage,
            b.slow_pct,
            b.spell_amp,
            b.mark_ticks,
        );
        let spell_amp_bp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let mark_mod = Mk::StatBuff {
            effect: Ef::HOODWINK_BOOMERANG_MARK,
            buff: Buff::flat(&[
                (Stat::MovePct, -i32::from(slow)),
                (Stat::SpellAmpTakenPct, i32::from(amp_pct)),
            ]),
            undispellable: false,
        };
        for enemy in self.enemies_in_radius(caster, cur, radius, true) {
            if self.hoodwink.boomerangs[idx].hit.contains(&enemy) {
                continue;
            }
            self.hoodwink.boomerangs[idx].hit.push(enemy);
            self.hits.push_back(Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(Ab::HOODWINK_HUNTERS_BOOMERANG)),
                enemy,
                damage,
                Dk::Magical,
                spell_amp_bp,
            ));
            if !self.is_debuff_immune(enemy) {
                let dur =
                    resisted_ticks(&self.stats, enemy, mark_mod, u32::from(mark_ticks)).max(1);
                self.apply_ability_mod(
                    enemy,
                    mark_mod,
                    Some(caster),
                    Ab::HOODWINK_HUNTERS_BOOMERANG,
                    Some(dur),
                );
            }
        }
    }

    fn start_boomerang_return(&mut self, idx: usize) {
        let b = &self.hoodwink.boomerangs[idx];
        let (caster, start, apex, control) = (b.caster, b.start, b.apex, b.control);
        // Flip to return leg curving on the opposite side.
        let cur_caster = self.pos(caster).unwrap_or(start);
        let mid = Vec2 {
            x: Fixed {
                raw: ((i64::from(apex.x.raw) + i64::from(cur_caster.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(apex.y.raw) + i64::from(cur_caster.y.raw)) / 2) as i32,
            },
        };
        let mirror = Vec2 {
            x: Fixed {
                raw: (2 * i64::from(mid.x.raw) - i64::from(control.x.raw)) as i32,
            },
            y: Fixed {
                raw: (2 * i64::from(mid.y.raw) - i64::from(control.y.raw)) as i32,
            },
        };
        let b = &mut self.hoodwink.boomerangs[idx];
        b.returning = true;
        b.elapsed = 0;
        b.control = mirror;
    }

    /// R — Sharpshooter: begins charging a high-speed bolt along the aimed direction.
    pub(crate) fn cast_sharpshooter(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let idx = lvl.min(2);
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::HOODWINK_SHARPSHOOTER, target, None)
        else {
            return false;
        };
        if self
            .hoodwink
            .sharpshooters
            .iter()
            .any(|s| s.caster == caster)
        {
            return false;
        }
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx, dy, _) = unit_dir_milli(from, to, fallback);
        let max_charge = self
            .ab_ticks(caster, &HOODWINK_SHARPSHOOTER, "max_charge_time", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let misfire = self
            .ab_ticks(caster, &HOODWINK_SHARPSHOOTER, "misfire_time", idx)
            .clamp(u32::from(max_charge), u32::from(u16::MAX)) as u16;

        if self.hoodwink.sharpshooters.len() >= MAX_SHARPSHOOTERS {
            self.hoodwink.sharpshooters.remove(0);
        }
        self.hoodwink.sharpshooters.push(SharpshooterCharge {
            caster,
            dir_x_milli: dx as i16,
            dir_y_milli: dy as i16,
            started_tick: self.tick,
            max_charge_ticks: max_charge,
            misfire_ticks: misfire,
            level: idx as u8,
        });
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::HOODWINK_SHARPSHOOTER_WINDUP,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED.and(ModFlags::ROOTED),
            },
            Some(caster),
            Ab::HOODWINK_SHARPSHOOTER,
            Some(u32::from(misfire).saturating_add(1)),
        );
        self.forget_walk(caster);
        true
    }

    /// Sub-ability — Sharpshooter Release: fires the charged Sharpshooter bolt immediately.
    pub(crate) fn cast_sharpshooter_release(&mut self, caster: Entity) -> bool {
        let Some(pos) = self
            .hoodwink
            .sharpshooters
            .iter()
            .position(|s| s.caster == caster)
        else {
            return false;
        };
        let charge = self.hoodwink.sharpshooters.remove(pos);
        self.fire_sharpshooter_bolt(charge);
        true
    }

    fn fire_sharpshooter_bolt(&mut self, charge: SharpshooterCharge) {
        self.remove_modifiers_where(charge.caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::HOODWINK_SHARPSHOOTER_WINDUP
        });
        let Some(from) = self.pos(charge.caster) else {
            return;
        };
        let Some(team) = self.team.get(charge.caster).copied() else {
            return;
        };
        let lvl = usize::from(charge.level);
        let elapsed = self
            .tick
            .saturating_sub(charge.started_tick)
            .min(u32::from(charge.max_charge_ticks));
        let base_power_milli = self
            .ab_val(charge.caster, &HOODWINK_SHARPSHOOTER, "base_power", lvl)
            .0
            .clamp(0, 1000);
        let power_milli = base_power_milli
            + ((1000 - base_power_milli) * elapsed as i32
                / i32::from(charge.max_charge_ticks.max(1)));
        let max_dmg = self.ab_int(charge.caster, &HOODWINK_SHARPSHOOTER, "max_damage", lvl);
        let damage = (i64::from(max_dmg) * i64::from(power_milli) / 1000).max(1) as i32;
        let max_debuff = self.ab_ticks(
            charge.caster,
            &HOODWINK_SHARPSHOOTER,
            "max_slow_debuff_duration",
            lvl,
        );
        let debuff_ticks = ((i64::from(max_debuff) * i64::from(power_milli)) / 1000)
            .clamp(1, i64::from(u16::MAX)) as u16;
        let speed = self
            .ab_int(charge.caster, &HOODWINK_SHARPSHOOTER, "arrow_speed", lvl)
            .max(1);
        let width = self.ab_aoe(charge.caster, &HOODWINK_SHARPSHOOTER, "arrow_width", lvl);
        let range = self.ab_int(charge.caster, &HOODWINK_SHARPSHOOTER, "arrow_range", lvl);
        let vision = self.ab_aoe(charge.caster, &HOODWINK_SHARPSHOOTER, "arrow_vision", lvl);
        let slow_pct =
            self.ab_int(charge.caster, &HOODWINK_SHARPSHOOTER, "slow_move_pct", lvl) as i16;

        if self.hoodwink.bolts.len() >= MAX_BOLTS {
            self.hoodwink.bolts.remove(0);
        }
        self.hoodwink.bolts.push(SharpshooterBolt {
            caster: charge.caster,
            team,
            pos: from,
            dir_x_milli: charge.dir_x_milli,
            dir_y_milli: charge.dir_y_milli,
            speed,
            width,
            vision,
            remaining_dist: range,
            damage,
            slow_pct,
            debuff_ticks,
            hit_creeps: Vec::new(),
        });

        self.recoil_from_sharpshooter(charge, from, lvl);
    }

    fn recoil_from_sharpshooter(&mut self, charge: SharpshooterCharge, from: Vec2, lvl: usize) {
        // Backward recoil.
        if self.alive(charge.caster) && !self.rooted(charge.caster) {
            let recoil_dist = self.ab_int(
                charge.caster,
                &HOODWINK_SHARPSHOOTER,
                "recoil_distance",
                lvl,
            );
            let recoil_ticks = self
                .ab_ticks(
                    charge.caster,
                    &HOODWINK_SHARPSHOOTER,
                    "recoil_duration",
                    lvl,
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            let raw_dist = i64::from(rules::units(recoil_dist).raw);
            let dest = clamp_to_map(Vec2 {
                x: Fixed {
                    raw: (i64::from(from.x.raw) - i64::from(charge.dir_x_milli) * raw_dist / 1000)
                        as i32,
                },
                y: Fixed {
                    raw: (i64::from(from.y.raw) - i64::from(charge.dir_y_milli) * raw_dist / 1000)
                        as i32,
                },
            });
            self.hoodwink.recoils.retain(|r| r.caster != charge.caster);
            if self.hoodwink.recoils.len() >= MAX_RECOILS {
                self.hoodwink.recoils.remove(0);
            }
            self.hoodwink.recoils.push(SharpshooterRecoil {
                caster: charge.caster,
                from,
                dest,
                elapsed: 0,
                total_ticks: recoil_ticks,
            });
            self.apply_ability_mod(
                charge.caster,
                Mk::StatMod {
                    effect: Ef::HOODWINK_SHARPSHOOTER_RECOIL,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::FLYING,
                },
                Some(charge.caster),
                Ab::HOODWINK_SHARPSHOOTER,
                Some(u32::from(recoil_ticks).saturating_add(1)),
            );
        }
    }

    fn tick_sharpshooters(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.sharpshooters.len() {
            let charge = self.hoodwink.sharpshooters[idx];
            let age = self.tick.saturating_sub(charge.started_tick);
            let interrupted = !self.alive(charge.caster)
                || self.held(charge.caster)
                || self.silenced(charge.caster)
                || self.hexed(charge.caster)
                || self.feared(charge.caster);
            if interrupted || age >= u32::from(charge.misfire_ticks) {
                self.hoodwink.sharpshooters.remove(idx);
                self.fire_sharpshooter_bolt(charge);
            } else {
                idx += 1;
            }
        }
    }

    fn tick_bolts(&mut self) {
        let mut bolts = std::mem::take(&mut self.hoodwink.bolts);
        bolts.retain_mut(|bolt| self.advance_sharpshooter_bolt(bolt));
        self.hoodwink.bolts = bolts;
    }

    fn advance_sharpshooter_bolt(&mut self, bolt: &mut SharpshooterBolt) -> bool {
        let step_units = (bolt.speed / rules::TICKS_PER_SECOND as i32).max(1);
        let move_units = step_units.min(bolt.remaining_dist);
        let raw_step = i64::from(rules::units(move_units).raw);
        let next = Vec2 {
            x: Fixed {
                raw: (i64::from(bolt.pos.x.raw) + i64::from(bolt.dir_x_milli) * raw_step / 1000)
                    as i32,
            },
            y: Fixed {
                raw: (i64::from(bolt.pos.y.raw) + i64::from(bolt.dir_y_milli) * raw_step / 1000)
                    as i32,
            },
        };

        let pad = rules::units(bolt.width);
        let mut contacts: Vec<_> = self
            .entities
            .iter()
            .filter_map(|unit| {
                let kind = *self.kind.get(unit)?;
                let hero = kind == UnitKind::Hero;
                if !(hero || kind_def(kind).creep)
                    || !self.alive(unit)
                    || !self.team.get(unit).is_some_and(|&team| team != bolt.team)
                    || self
                        .stats
                        .get(unit)
                        .is_some_and(|stats| stats.out_of_world || stats.invulnerable)
                {
                    return None;
                }
                let pos = self.pos(unit)?;
                let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
                (bota_core::segment_distance_squared(pos, bolt.pos, next)
                    <= (pad + hull).squared_raw())
                .then_some((pos.distance_squared(bolt.pos), unit, hero))
            })
            .collect();
        contacts.sort_unstable();
        for (_, victim, hero) in contacts {
            if hero {
                self.apply_sharpshooter_hit(bolt, victim, bolt.damage);
                return false;
            }
            if !bolt.hit_creeps.contains(&victim) {
                bolt.hit_creeps.push(victim);
                self.apply_sharpshooter_hit(bolt, victim, bolt.damage / 2);
            }
        }
        bolt.pos = next;
        bolt.remaining_dist -= move_units;
        bolt.remaining_dist > 0
    }

    fn apply_sharpshooter_hit(&mut self, bolt: &SharpshooterBolt, victim: Entity, damage: i32) {
        let amp = self.outgoing_spell_amp_bp(Some(bolt.caster), Dk::Magical);
        self.hits.push_back(Hit::spell(
            Some(bolt.caster),
            Some(Inflictor::Ability(Ab::HOODWINK_SHARPSHOOTER)),
            victim,
            damage,
            Dk::Magical,
            amp,
        ));
        if self.is_debuff_immune(victim) {
            return;
        }
        let debuff = Mk::StatMod {
            effect: Ef::HOODWINK_SHARPSHOOTER_DEBUFF,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -bolt.slow_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::BROKEN,
        };
        let duration = resisted_ticks(&self.stats, victim, debuff, u32::from(bolt.debuff_ticks));
        self.apply_ability_mod(
            victim,
            debuff,
            Some(bolt.caster),
            Ab::HOODWINK_SHARPSHOOTER,
            Some(duration.max(1)),
        );
    }

    fn tick_recoils(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.recoils.len() {
            let mut r = self.hoodwink.recoils[idx];
            if !self.alive(r.caster) {
                self.hoodwink.recoils.remove(idx);
                continue;
            }
            r.elapsed += 1;
            let dur = i64::from(r.total_ticks.max(1));
            let el = i64::from(r.elapsed.min(r.total_ticks));
            let before = self.pos(r.caster).unwrap_or(r.from);
            let next = Vec2 {
                x: Fixed {
                    raw: (i64::from(r.from.x.raw)
                        + (i64::from(r.dest.x.raw) - i64::from(r.from.x.raw)) * el / dur)
                        as i32,
                },
                y: Fixed {
                    raw: (i64::from(r.from.y.raw)
                        + (i64::from(r.dest.y.raw) - i64::from(r.from.y.raw)) * el / dur)
                        as i32,
                },
            };
            self.fell_trees_along(before, next, 100, r.caster);
            if r.elapsed >= r.total_ticks {
                self.hoodwink.recoils.remove(idx);
                self.remove_modifiers_where(r.caster, RemovalReason::Replaced, |h| {
                    h.kind.effect_id() == Ef::HOODWINK_SHARPSHOOTER_RECOIL
                });
                let landed = self.resolve_landing_for(r.caster, r.dest).at;
                if let Some(tr) = self.transform.get_mut(r.caster) {
                    tr.pos = landed;
                }
                self.forget_walk(r.caster);
            } else {
                if let Some(tr) = self.transform.get_mut(r.caster) {
                    tr.pos = next;
                }
                self.forget_walk(r.caster);
                self.hoodwink.recoils[idx] = r;
                idx += 1;
            }
        }
    }

    fn tick_hw_charges(&mut self) {
        for i in 0..self.hoodwink.scurry_charges.len() {
            let unit = self.hoodwink.scurry_charges[i].unit;
            let lvl = self.carried_level(unit, Ab::HOODWINK_SCURRY);
            let max_c = if lvl > 0 {
                self.ab_int(
                    unit,
                    &HOODWINK_SCURRY,
                    "AbilityCharges",
                    usize::from(lvl - 1),
                )
                .clamp(0, i32::from(u8::MAX)) as u8
            } else {
                0
            };
            if max_c == 0 {
                continue;
            }
            let entry = &mut self.hoodwink.scurry_charges[i];
            if entry.charges < max_c && entry.restore_ticks > 0 {
                entry.restore_ticks -= 1;
                if entry.restore_ticks == 0 {
                    entry.charges += 1;
                    if entry.charges < max_c {
                        let raw = self.ab_ticks(
                            unit,
                            &HOODWINK_SCURRY,
                            "AbilityChargeRestoreTime",
                            usize::from(lvl - 1),
                        );
                        self.hoodwink.scurry_charges[i].restore_ticks =
                            self.cooldown_after_rate(unit, raw)
                                .clamp(1, u32::from(u16::MAX)) as u16;
                    }
                }
            }
        }
        for i in 0..self.hoodwink.acorn_charges.len() {
            let unit = self.hoodwink.acorn_charges[i].unit;
            let lvl = self.carried_level(unit, Ab::HOODWINK_ACORN_SHOT);
            let max_c = if lvl > 0 {
                self.ab_int(
                    unit,
                    &HOODWINK_ACORN_SHOT,
                    "AbilityCharges",
                    usize::from(lvl - 1),
                )
                .clamp(0, i32::from(u8::MAX)) as u8
            } else {
                0
            };
            if max_c == 0 {
                continue;
            }
            let entry = &mut self.hoodwink.acorn_charges[i];
            if entry.charges < max_c && entry.restore_ticks > 0 {
                entry.restore_ticks -= 1;
                if entry.restore_ticks == 0 {
                    entry.charges += 1;
                    if entry.charges < max_c {
                        let raw_cd = self.ability_cooldown(unit, Ab::HOODWINK_ACORN_SHOT, lvl);
                        self.hoodwink.acorn_charges[i].restore_ticks =
                            raw_cd.clamp(1, u32::from(u16::MAX)) as u16;
                    }
                }
            }
        }
    }

    /// Flying vision points granted by active Sharpshooter bolts and L20R indicator vision.
    pub(crate) fn hoodwink_sights(&self) -> Vec<(Team, Vec2, i32, bool)> {
        let mut out = Vec::new();
        for bolt in &self.hoodwink.bolts {
            if bolt.vision > 0 {
                out.push((bolt.team, bolt.pos, bolt.vision, true));
            }
        }
        for charge in &self.hoodwink.sharpshooters {
            let lvl = usize::from(charge.level);
            if self.ab_int(
                charge.caster,
                &HOODWINK_SHARPSHOOTER,
                "vision_along_indicator",
                lvl,
            ) > 0
                && let (Some(team), Some(from)) = (
                    self.team.get(charge.caster).copied(),
                    self.pos(charge.caster),
                )
            {
                let vis = self.ab_aoe(charge.caster, &HOODWINK_SHARPSHOOTER, "arrow_vision", lvl)
                    + self.ab_int(
                        charge.caster,
                        &HOODWINK_SHARPSHOOTER,
                        "vision_radius_buffer",
                        lvl,
                    );
                let step_raw = i64::from(rules::units(600).raw);
                for k in 1..=5i64 {
                    let pt = Vec2 {
                        x: Fixed {
                            raw: (i64::from(from.x.raw)
                                + i64::from(charge.dir_x_milli) * step_raw * k / 1000)
                                as i32,
                        },
                        y: Fixed {
                            raw: (i64::from(from.y.raw)
                                + i64::from(charge.dir_y_milli) * step_raw * k / 1000)
                                as i32,
                        },
                    };
                    out.push((team, clamp_to_map(pt), vis, true));
                }
            }
        }
        out
    }

    /// Per-tick Hoodwink state update.
    pub(crate) fn tick_hoodwink(&mut self) {
        if self.hoodwink.acorns.is_empty()
            && self.hoodwink.nets.is_empty()
            && self.hoodwink.traps.is_empty()
            && self.hoodwink.decoys.is_empty()
            && self.hoodwink.boomerangs.is_empty()
            && self.hoodwink.sharpshooters.is_empty()
            && self.hoodwink.bolts.is_empty()
            && self.hoodwink.recoils.is_empty()
            && self.hoodwink.scurry_charges.is_empty()
            && self.hoodwink.acorn_charges.is_empty()
        {
            return;
        }
        self.tick_acorns();
        self.tick_nets();
        self.tick_traps();
        let decoys = std::mem::take(&mut self.hoodwink.decoys);
        self.hoodwink.decoys = decoys
            .into_iter()
            .filter(|d| self.entities.contains(d.illusion) && self.alive(d.illusion))
            .collect();
        self.tick_boomerangs();
        self.tick_sharpshooters();
        self.tick_bolts();
        self.tick_recoils();
        self.tick_hw_charges();
    }

    /// Refreshes Scurry and L25L Acorn Shot charges to full (called by `refresh_cooldowns`).
    pub(crate) fn refresh_hoodwink_charges(&mut self, unit: Entity) {
        let sc_lvl = self.carried_level(unit, Ab::HOODWINK_SCURRY);
        let sc_max = if sc_lvl > 0 {
            self.ab_int(
                unit,
                &HOODWINK_SCURRY,
                "AbilityCharges",
                usize::from(sc_lvl - 1),
            )
            .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        for entry in &mut self.hoodwink.scurry_charges {
            if entry.unit == unit {
                entry.charges = sc_max;
                entry.restore_ticks = 0;
            }
        }
        let ac_lvl = self.carried_level(unit, Ab::HOODWINK_ACORN_SHOT);
        let ac_max = if ac_lvl > 0 {
            self.ab_int(
                unit,
                &HOODWINK_ACORN_SHOT,
                "AbilityCharges",
                usize::from(ac_lvl - 1),
            )
            .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        for entry in &mut self.hoodwink.acorn_charges {
            if entry.unit == unit {
                entry.charges = ac_max;
                entry.restore_ticks = 0;
            }
        }
    }

    /// Cleans Hoodwink per-unit state on death, reincarnation, or hero reset.
    pub(crate) fn teardown_hoodwink(&mut self, entity: Entity, full: bool) {
        self.hoodwink.traps.retain(|t| t.victim != entity);
        self.hoodwink.sharpshooters.retain(|s| s.caster != entity);
        self.hoodwink.recoils.retain(|r| r.caster != entity);
        let old_decoys: Vec<Entity> = self
            .hoodwink
            .decoys
            .iter()
            .filter(|d| d.owner == entity || d.illusion == entity)
            .map(|d| d.illusion)
            .collect();
        self.hoodwink
            .decoys
            .retain(|d| d.owner != entity && d.illusion != entity);
        for ill in old_decoys {
            if ill != entity && self.entities.contains(ill) {
                self.despawn(ill);
            }
        }
        if full {
            self.hoodwink.acorns.retain(|a| a.caster != entity);
            self.hoodwink.nets.retain(|n| n.caster != entity);
            self.hoodwink.boomerangs.retain(|b| b.caster != entity);
            self.hoodwink.bolts.retain(|b| b.caster != entity);
            self.hoodwink.scurry_charges.retain(|c| c.unit != entity);
            self.hoodwink.acorn_charges.retain(|c| c.unit != entity);
        }
    }
}

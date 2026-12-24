//! Hoodwink (`npc_dota_hero_hoodwink`) abilities: Acorn Shot, Bushwhack, Scurry,
//! Decoy (Aghanim's Scepter), Hunter's Boomerang (Aghanim's Shard), Sharpshooter / Release,
//! and Mistwoods Wayfarer (innate).

use dotaoss_core::{
    Buff, ItemPotency, ModFlags, ModifierKind as Mk, Stat, StatDelta, clamp_to_map,
    degrees_to_brads, facing_towards, isqrt64, move_towards, per_tick, percent_to_bp, point_ahead,
    point_along, rules, turn_towards,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use super::cadence::period_of;
use super::ground_wave::unit_dir_milli;
use super::illusion::{IllusionLifetime, IllusionSpec};
use super::modifiers::{ApplyCtx, BkbRule, SrRule};
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    CooldownAdjust, Hit, InstantAttackSpec, Landed, Missed, Modifier, Purpose, RemovalReason,
    Transform, UnitOrder, World, wire_id,
};
use dotaoss_core::heroes::hoodwink::data::{
    HOODWINK_ACORN_SHOT_V, HOODWINK_BUSHWHACK_V, HOODWINK_DECOY_V, HOODWINK_HUNTERS_BOOMERANG_V,
    HOODWINK_MISTWOODS_WAYFARER_V, HOODWINK_SCURRY_V, HOODWINK_SHARPSHOOTER_V,
};
use dotaoss_core::heroes::hoodwink::{BUSHWHACK_PULL_SPEED, BUSHWHACK_STANDOFF};

const MAX_ACORNS: usize = 32;
const MAX_NETS: usize = 32;
const MAX_TRAPS: usize = 32;
const MAX_DECOYS: usize = 16;
const MAX_BOOMERANGS: usize = 16;
const MAX_SHARPSHOOTERS: usize = 16;
const MAX_BOLTS: usize = 16;
const MAX_RECOILS: usize = 16;
const ACORN_TREE_DURATION_TICKS: u32 = 20 * rules::TICKS_PER_SECOND;

/// Active Acorn Shot projectile or pending bounce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// Active Bushwhack net projectile in flight: Hoodwink's own, or a Decoy's at its attacker, which
/// brings a tree of its own and holds for its own time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BushwhackNet {
    pub caster: Entity,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed: i32,
    pub radius: i32,
    pub level: u8,
    pub ticks_left: u16,
    #[state_hash(ext = 0x01)]
    pub decoy_stun_ticks: Option<u16>,
}

/// Active Bushwhack trap binding a victim to a standing tree spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BushwhackTrap {
    pub victim: Entity,
    pub tree_pos: Vec2,
    /// Whose Bushwhack has yet to begin dragging the victim to the tree, which it does the tick
    /// after it is caught.
    #[state_hash(ext = 0x01)]
    pub dragged_by: Option<Entity>,
}

/// Active Decoy illusion waiting to throw a Bushwhack at its attacker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DecoyEntry {
    pub owner: Entity,
    pub illusion: Entity,
    pub detonate_radius: i32,
    pub stun_ticks: u16,
}

/// Active Hunter's Boomerang curved projectile.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// Active Sharpshooter windup state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SharpshooterCharge {
    pub caster: Entity,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub started_tick: u32,
    pub max_charge_ticks: u16,
    pub misfire_ticks: u16,
    pub level: u8,
    #[state_hash(ext = 0x01)]
    pub decoy_owner: Option<Entity>,
}

/// Active Sharpshooter high-speed bolt.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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
    #[state_hash(ext = 0x01)]
    pub decoy_owner: Option<Entity>,
}

/// Active Sharpshooter backward recoil movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SharpshooterRecoil {
    pub caster: Entity,
    pub from: Vec2,
    pub dest: Vec2,
    pub elapsed: u16,
    pub total_ticks: u16,
}

/// Match-scoped Hoodwink runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x8f)]
pub struct HoodwinkState {
    pub acorns: Vec<AcornProj>,
    pub nets: Vec<BushwhackNet>,
    pub traps: Vec<BushwhackTrap>,
    pub decoys: Vec<DecoyEntry>,
    pub boomerangs: Vec<BoomerangProj>,
    pub sharpshooters: Vec<SharpshooterCharge>,
    pub bolts: Vec<SharpshooterBolt>,
    pub recoils: Vec<SharpshooterRecoil>,
}

impl HoodwinkState {
    pub fn is_idle(&self) -> bool {
        let Self {
            acorns,
            nets,
            traps,
            decoys,
            boomerangs,
            sharpshooters,
            bolts,
            recoils,
        } = self;
        acorns.is_empty()
            && nets.is_empty()
            && traps.is_empty()
            && decoys.is_empty()
            && boomerangs.is_empty()
            && sharpshooters.is_empty()
            && bolts.is_empty()
            && recoils.is_empty()
    }
}
#[inline]
/// Whether a periodic modifier carries its whole damage in its `amount`, for its beats to pay
/// exactly: Bushwhack's trap.
pub(super) fn pays_whole_total(modifier: &Modifier) -> bool {
    modifier.kind.effect_id() == Ef::HOODWINK_BUSHWHACK_TRAP
}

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
    /// Mistwoods Wayfarer's redirect chance in percent. The data's
    /// `hero_levelup` bonus already adds one percent a hero level.
    pub(crate) fn mistwoods_redirect_chance(&self, victim: Entity) -> u32 {
        self.lv_int(victim, &HOODWINK_MISTWOODS_WAYFARER_V.redirect_chance, 0)
            .clamp(0, 100) as u32
    }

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
                || !self.passive_active(victim, Ab::HOODWINK_MISTWOODS_WAYFARER)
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
            let radius = self.lv_aoe(victim, &HOODWINK_MISTWOODS_WAYFARER_V.radius, 0);
            let Some(tree) = self.nearest_mistwoods_tree(vpos, rules::units(radius)) else {
                i += 1;
                continue;
            };
            let chance = self.mistwoods_redirect_chance(victim);
            roll_idx += 1;
            let mut rng = self.rng.for_unit(
                Purpose::Evasion,
                wire_id(victim),
                (self.tick.wrapping_mul(31).wrapping_add(roll_idx) & 0xff) as u8,
            );
            if rng.below(100) < chance {
                // Acorn Shot's trees stand through it (measured on build 7029).
                if !self.is_acorn_tree(tree) {
                    self.fell_tree(tree, hit.source.unwrap_or(victim));
                }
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

    fn is_acorn_tree(&self, tree: crate::game::Tree) -> bool {
        let crate::game::Tree::Planted(id) = tree else {
            return false;
        };
        self.trees
            .planted()
            .iter()
            .any(|planted| planted.id == id && planted.kind == dotaoss_proto::TreeKind::Acorn)
    }

    fn nearest_mistwoods_tree(&self, at: Vec2, reach: Fixed) -> Option<crate::game::Tree> {
        let is_bushwhack_tree = |pos: Vec2| self.hoodwink.traps.iter().any(|t| t.tree_pos == pos);
        let mut best: Option<(i64, crate::game::Tree)> = None;
        for tree in self.trees.planted() {
            if is_bushwhack_tree(tree.at) {
                continue;
            }
            let far = at.distance_squared(tree.at);
            if tree.at.within(at, reach) && best.is_none_or(|(b, _)| far < b) {
                best = Some((far, crate::game::Tree::Planted(tree.id)));
            }
        }
        let spots = self.trees.spots();
        let rooted = self
            .trees
            .rooted_near(at, i64::from(reach.raw))
            .filter(|&index| {
                let spot = spots[index];
                spot.within(at, reach) && !is_bushwhack_tree(spot)
            })
            .map(|index| (at.distance_squared(spots[index]), index))
            .min();
        match (best, rooted) {
            (Some((planted, _)), Some((far, index))) if far < planted => {
                Some(crate::game::Tree::Rooted(index))
            }
            (None, Some((_, index))) => Some(crate::game::Tree::Rooted(index)),
            _ => best.map(|(_, tree)| tree),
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
        let adjust = self.consume_ability_charge(caster, Ab::HOODWINK_ACORN_SHOT)?;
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
            .lv_int(caster, &HOODWINK_ACORN_SHOT_V.projectile_speed, idx)
            .max(1);
        let bounces = self
            .lv_int(caster, &HOODWINK_ACORN_SHOT_V.bounce_count, idx)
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
            self.plant_acorn_tree(impact_pos);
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
        let bounce_r = self.lv_int(acorn.caster, &HOODWINK_ACORN_SHOT_V.bounce_range, lvl);
        let mut candidates = self.enemy_area_targets(
            acorn.caster,
            impact_pos,
            crate::game::Radius::aoe(bounce_r),
            true,
        );
        // A bounce finds what stands in the fog, but not what is invisible to Hoodwink's side.
        let side = self.team.get(acorn.caster).copied();
        candidates.retain(|&e| {
            let hidden = self.stats.get(e).is_some_and(|s| s.hides)
                && !side.is_some_and(|side| self.target_visible_to_side(e, side));
            Some(e) != hit_unit && !hidden
        });
        if candidates.is_empty() {
            return None;
        }
        candidates.sort_unstable_by_key(|&e| {
            (
                self.pos(e)
                    .map_or(i64::MAX, |p| p.distance_squared(impact_pos)),
                e.index(),
            )
        });
        let mut rng =
            self.rng
                .for_unit(Purpose::SeedShot, wire_id(acorn.caster), acorn.bounces_left);
        let chosen = candidates[rng.below(candidates.len() as u32) as usize];
        let next_dest = self.pos(chosen).unwrap_or(impact_pos);
        let delay = self
            .lv_ticks(acorn.caster, &HOODWINK_ACORN_SHOT_V.bounce_delay, lvl)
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
        let bonus = self.lv_int(caster, &HOODWINK_ACORN_SHOT_V.acorn_shot_damage, lvl);
        let pct = self.lv_int(caster, &HOODWINK_ACORN_SHOT_V.base_damage_pct, lvl);
        let scale_bp = ((i64::from(pct) * i64::from(rules::NOMINAL_BP)) / 100)
            .clamp(0, i64::from(u16::MAX)) as u16;
        let mut spec = InstantAttackSpec::with_procs(caster, victim);
        spec.roll_damage = true;
        spec.post_scale_bonus_damage = bonus;
        spec.damage_scale_bp = scale_bp;
        self.perform_instant_attack(spec);

        let dur = self.lv_ticks(caster, &HOODWINK_ACORN_SHOT_V.debuff_duration, lvl);
        let slow_mod = Mk::stat_mod(
            Ef::HOODWINK_ACORN_SHOT_SLOW,
            self.laid_stat(Ef::HOODWINK_ACORN_SHOT_SLOW, caster, lvl)
                .delta,
            ModFlags::NONE,
        );
        self.apply_ability_mod(
            victim,
            slow_mod,
            Some(caster),
            Ab::HOODWINK_ACORN_SHOT,
            Some(dur),
        );
    }

    /// W — Bushwhack: throws a net to target point; if a tree stands in the radius, pulls enemies
    /// to the nearest tree, stunning and dealing Magical DoT.
    pub(crate) fn cast_bushwhack(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let idx = lvl.min(3);
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::HOODWINK_BUSHWHACK, target, None)
        else {
            return false;
        };
        let speed = self
            .lv_int(caster, &HOODWINK_BUSHWHACK_V.projectile_speed, idx)
            .max(1);
        let radius = self.lv_int(caster, &HOODWINK_BUSHWHACK_V.trap_radius, idx);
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
            decoy_stun_ticks: None,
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
                if net.decoy_stun_ticks.is_some() {
                    self.plant_acorn_tree(net.dest);
                }
                self.detonate_bushwhack(
                    net.caster,
                    net.dest,
                    net.radius,
                    usize::from(net.level),
                    net.decoy_stun_ticks.map(u32::from),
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
        let widened_r = self.ability_reach(caster, Ab::HOODWINK_BUSHWHACK, radius);
        if self.trees.nearest(center, widened_r).is_none() {
            return;
        }
        let total_dmg = self.lv_int(caster, &HOODWINK_BUSHWHACK_V.total_damage, lvl);
        let base_dur = stun_override
            .unwrap_or_else(|| self.lv_ticks(caster, &HOODWINK_BUSHWHACK_V.debuff_duration, lvl));
        let interval = 9u16; // 0.3s beats
        let trap_mod = Mk::periodic(
            Ef::HOODWINK_BUSHWHACK_TRAP,
            period_of(interval),
            // The whole damage over `base_dur`, which the trap's beats pay exactly.
            total_dmg,
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::ZERO_VISION,
        );

        let Some(query) =
            self.enemy_area_query(caster, center, crate::game::Radius::aoe(radius), true)
        else {
            return;
        };
        for enemy in self.area_targets(query.seen_by(query.side)) {
            if !self.blocks_instant_effect(enemy, false)
                && let Some(tree_pos) = self
                    .pos(enemy)
                    .and_then(|pos| self.trees.nearest_in_area(pos, center, widened_r))
                    .and_then(|tree| self.trees.spot(tree))
            {
                self.trap_bushwhack_enemy(caster, enemy, tree_pos, trap_mod, base_dur);
            }
        }
    }

    fn trap_bushwhack_enemy(
        &mut self,
        caster: Entity,
        enemy: Entity,
        tree_pos: Vec2,
        trap_mod: dotaoss_core::DeltaModifier,
        base_dur: u32,
    ) {
        let mut trap = Modifier::from_delta(
            trap_mod,
            Some(caster),
            Some(Inflictor::Ability(Ab::HOODWINK_BUSHWHACK)),
            Some(base_dur),
        );
        // Its damage comes due per second of `base_dur`: a trap held shorter pays less.
        self.adjust_modifier_duration(enemy, &mut trap.modifier);
        if let (Mk::Periodic { amount, .. }, Some(held)) =
            (&mut trap.modifier.kind, trap.modifier.ticks_left.get())
        {
            let scaled = i64::from(*amount) * i64::from(held) / i64::from(base_dur.max(1));
            *amount = i32::try_from(scaled).unwrap_or(i32::MAX);
        }
        self.apply_modifier(
            ApplyCtx {
                target: enemy,
                resistance: SrRule::Ignore,
                immunity: BkbRule::Respect,
            },
            trap,
        );
        self.hoodwink.traps.retain(|t| t.victim != enemy);
        if self.hoodwink.traps.len() >= MAX_TRAPS {
            self.hoodwink.traps.remove(0);
        }
        self.hoodwink.traps.push(BushwhackTrap {
            victim: enemy,
            tree_pos,
            dragged_by: Some(caster),
        });
    }

    /// Drags a trapped unit until it hangs [`BUSHWHACK_STANDOFF`] from its tree, on the side it
    /// was caught on: one caught closer is pushed out that far.
    fn drag_to_bushwhack_tree(&mut self, caster: Entity, enemy: Entity, tree_pos: Vec2) {
        let Some(from) = self.pos(enemy) else {
            return;
        };
        let standoff = rules::units(BUSHWHACK_STANDOFF);
        let aim = if from == tree_pos {
            point_ahead(tree_pos, self.facing_of(enemy), standoff)
        } else {
            point_along(tree_pos, from, standoff)
        };
        let inflictor = Inflictor::Ability(Ab::HOODWINK_BUSHWHACK);
        let speed = Fixed::from_int(BUSHWHACK_PULL_SPEED);
        let drag = self.push_from(caster, inflictor, [from, clamp_to_map(aim)], speed);
        self.start_forced_motion(enemy, drag);
    }

    fn plant_acorn_tree(&mut self, at: Vec2) {
        self.trees.plant_kind(
            at,
            self.tick.saturating_add(ACORN_TREE_DURATION_TICKS),
            dotaoss_proto::TreeKind::Acorn,
        );
        self.lay_sight_block();
        self.lay_passability();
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
                self.remove_modifiers_where(trap.victim, RemovalReason::Removed, |h| {
                    h.kind.effect_id() == Ef::HOODWINK_BUSHWHACK_TRAP
                });
                self.hoodwink.traps.remove(idx);
            } else {
                if let Some(caster) = self.hoodwink.traps[idx].dragged_by.take() {
                    self.drag_to_bushwhack_tree(caster, trap.victim, trap.tree_pos);
                }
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
        let adjust = self.consume_ability_charge(caster, Ab::HOODWINK_SCURRY)?;

        let dur = self.lv_ticks(caster, &HOODWINK_SCURRY_V.duration, idx);
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::HOODWINK_SCURRY_ACTIVE,
                self.laid_stat(Ef::HOODWINK_SCURRY_ACTIVE, caster, idx)
                    .delta,
                ModFlags::TREE_WALKING,
            ),
            Some(caster),
            Ab::HOODWINK_SCURRY,
            Some(dur.max(1)),
        );
        Some(adjust)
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
        let dur = self.lv_ticks(caster, &HOODWINK_DECOY_V.duration, 0).max(1);
        let radius = self.lv_int(caster, &HOODWINK_DECOY_V.decoy_detonate_radius, 0);
        let stun_ticks = self
            .lv_ticks(caster, &HOODWINK_DECOY_V.decoy_stun_duration, 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let taken_pct = self.lv_int(caster, &HOODWINK_DECOY_V.images_take_damage_percent, 0);
        let taken_bp = ((i64::from(taken_pct) * i64::from(rules::NOMINAL_BP)) / 100) as i32;

        self.apply_ability_mod(
            caster,
            Mk::stat_mod(
                Ef::HOODWINK_DECOY_INVIS,
                self.laid_stat(Ef::HOODWINK_DECOY_INVIS, caster, 0).delta,
                ModFlags::NONE,
            ),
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
                Mk::state(Ef::HOODWINK_DECOY_ILLUSION, ModFlags::NONE),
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
            self.aim_decoy_sharpshooter(caster, illusion);
        }
        true
    }

    fn aim_decoy_sharpshooter(&mut self, caster: Entity, decoy: Entity) {
        let (Some(from), Some(&team)) = (self.pos(decoy), self.team.get(decoy)) else {
            return;
        };
        // A Decoy fires even for a Hoodwink who has not learned it (measured on build 7029).
        let level = self
            .learned_rank(caster, Ab::HOODWINK_SHARPSHOOTER)
            .unwrap_or(0);
        let range = self.lv_int(caster, &HOODWINK_SHARPSHOOTER_V.arrow_range, level);
        let query = crate::game::AreaQuery::enemies(
            team,
            from,
            rules::units(range),
            crate::game::Pierce::Bkb,
        )
        .of_kinds(dotaoss_core::UnitTargets::HERO)
        .seen_by(team);
        if let Some(to) = self
            .area_targets(query)
            .iter()
            .filter_map(|&unit| self.pos(unit))
            .min_by_key(|&pos| from.distance_squared(pos))
        {
            if let Some(transform) = self.transform.get_mut(decoy) {
                transform.facing = facing_towards(from, to);
            }
            self.begin_sharpshooter(decoy, level, from, to, Some(caster));
        }
    }

    /// A direct attack on a Decoy triggers its counter.
    #[inline(never)]
    pub(crate) fn on_damage_hoodwink(&mut self, felt: &[Landed]) {
        if !self.hoodwink.decoys.is_empty() {
            for blow in felt {
                if blow.attack
                    && blow.dealt_damage > dotaoss_core::Damage::ZERO
                    && let Some(attacker) = blow.source
                {
                    self.trigger_hoodwink_decoy(attacker, blow.target);
                }
            }
        }
    }

    pub(super) fn trigger_hoodwink_decoy(&mut self, caster: Entity, target: Entity) {
        let Some(index) = self
            .hoodwink
            .decoys
            .iter()
            .position(|entry| entry.illusion == target && self.foes(entry.owner, caster))
        else {
            return;
        };
        let decoy = self.hoodwink.decoys.remove(index);
        let Some(pos) = self.pos(decoy.illusion) else {
            return;
        };
        self.despawn(decoy.illusion);
        let Some(aim) = self.pos(caster) else {
            return;
        };
        let speed = self
            .lv_int(decoy.owner, &HOODWINK_DECOY_V.projectile_speed, 0)
            .max(1);
        // It flies whole steps, so it lands up to one past where its attacker stood.
        let step = per_tick(Fixed::from_int(speed));
        let step = step.raw.max(1).unsigned_abs();
        let distance = isqrt64(pos.distance_squared(aim)).unsigned_abs();
        let ticks = distance.div_ceil(u64::from(step));
        let reach = Fixed {
            raw: ticks.saturating_mul(u64::from(step)) as i32,
        };
        let level = self
            .carried_level(decoy.owner, Ab::HOODWINK_BUSHWHACK)
            .saturating_sub(1);
        if self.hoodwink.nets.len() >= MAX_NETS {
            self.hoodwink.nets.remove(0);
        }
        self.hoodwink.nets.push(BushwhackNet {
            caster: decoy.owner,
            pos,
            dest: point_along(pos, aim, reach),
            speed,
            radius: decoy.detonate_radius,
            level,
            ticks_left: ticks.clamp(1, u64::from(u16::MAX)) as u16,
            decoy_stun_ticks: Some(decoy.stun_ticks),
        });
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
            .lv_int(caster, &HOODWINK_HUNTERS_BOOMERANG_V.speed, 0)
            .max(1);
        let radius = self.lv_int(caster, &HOODWINK_HUNTERS_BOOMERANG_V.radius, 0);
        let damage = self.lv_int(caster, &HOODWINK_HUNTERS_BOOMERANG_V.damage, 0);
        let slow_pct = self.lv_int(caster, &HOODWINK_HUNTERS_BOOMERANG_V.slow_pct, 0) as i16;
        let spell_amp = self.lv_int(caster, &HOODWINK_HUNTERS_BOOMERANG_V.spell_amp, 0) as i16;
        let mark_ticks = self
            .lv_ticks(caster, &HOODWINK_HUNTERS_BOOMERANG_V.mark_duration, 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let spread = self.lv_aoe(caster, &HOODWINK_HUNTERS_BOOMERANG_V.spread, 0);
        let min_t = self
            .lv_ticks(caster, &HOODWINK_HUNTERS_BOOMERANG_V.min_throw_duration, 0)
            .max(1);
        let max_t = self
            .lv_ticks(caster, &HOODWINK_HUNTERS_BOOMERANG_V.max_throw_duration, 0)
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
        let mark_mod = crate::game::StatBuff {
            effect: Ef::HOODWINK_BOOMERANG_MARK,
            buff: Buff::flat(&[
                (Stat::MovePct, -i32::from(slow)),
                (Stat::SpellAmpTakenPct, i32::from(amp_pct)),
            ]),
            undispellable: false,
        };
        for enemy in self.enemy_area_targets(caster, cur, crate::game::Radius::aoe(radius), true) {
            if self.hoodwink.boomerangs[idx].hit.contains(&enemy) {
                continue;
            }
            self.hoodwink.boomerangs[idx].hit.push(enemy);
            self.hits.push_back(Hit::spell_damage(
                Some(caster),
                Some(Inflictor::Ability(Ab::HOODWINK_HUNTERS_BOOMERANG)),
                enemy,
                damage,
                Dk::Magical,
            ));
            self.apply_ability_mod(
                enemy,
                mark_mod,
                Some(caster),
                Ab::HOODWINK_HUNTERS_BOOMERANG,
                Some(u32::from(mark_ticks)),
            );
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
        self.begin_sharpshooter(caster, lvl.min(2), from, to, None);
        true
    }

    fn begin_sharpshooter(
        &mut self,
        caster: Entity,
        idx: usize,
        from: Vec2,
        to: Vec2,
        decoy_owner: Option<Entity>,
    ) {
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx, dy, facing) = unit_dir_milli(from, to, fallback);
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.facing = facing;
        }
        let max_charge = self
            .lv_ticks(
                decoy_owner.unwrap_or(caster),
                &HOODWINK_SHARPSHOOTER_V.max_charge_time,
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let misfire = self
            .lv_ticks(
                decoy_owner.unwrap_or(caster),
                &HOODWINK_SHARPSHOOTER_V.misfire_time,
                idx,
            )
            .clamp(u32::from(max_charge), u32::from(u16::MAX)) as u16;
        // The spawned Decoy spends its first charge tick immediately.
        let misfire = misfire.saturating_sub(u16::from(decoy_owner.is_some()));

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
            decoy_owner,
        });
        self.apply_ability_mod(
            caster,
            Mk::state(Ef::HOODWINK_SHARPSHOOTER_WINDUP, ModFlags::NONE),
            Some(caster),
            Ab::HOODWINK_SHARPSHOOTER,
            Some(u32::from(misfire).saturating_add(1)),
        );
        self.forget_walk(caster);
    }

    /// Whether `unit` is currently winding up Hoodwink's Sharpshooter (unable to walk while
    /// charging, without carrying `StatusFlags::ROOTED`).
    pub(crate) fn is_hoodwink_sharpshooting(&self, unit: Entity) -> bool {
        self.hoodwink.sharpshooters.iter().any(|s| s.caster == unit)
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
        let caster = charge.decoy_owner.unwrap_or(charge.caster);
        let elapsed = self
            .tick
            .saturating_sub(charge.started_tick)
            .min(u32::from(charge.max_charge_ticks));
        // Its power grows by the whole of it over `max_charge_time`, from `base_power`, so it is
        // full before then (measured on build 7029).
        let base_power_milli = self
            .lv(caster, &HOODWINK_SHARPSHOOTER_V.base_power, lvl)
            .0
            .clamp(0, 1000);
        let gained_milli = 1000 * elapsed as i32 / i32::from(charge.max_charge_ticks.max(1));
        let power_milli = (base_power_milli + gained_milli).min(1000);
        let max_dmg = self.lv_int(caster, &HOODWINK_SHARPSHOOTER_V.max_damage, lvl);
        let damage_pct = charge.decoy_owner.map_or(100, |owner| {
            self.lv_int(owner, &HOODWINK_DECOY_V.sharpshooter_damage_pct, 0)
        });
        let damage = (i64::from(max_dmg) * i64::from(power_milli) * i64::from(damage_pct) / 100_000)
            .max(1) as i32;
        let max_debuff = self.lv_ticks(
            caster,
            &HOODWINK_SHARPSHOOTER_V.max_slow_debuff_duration,
            lvl,
        );
        let debuff_ticks = ((i64::from(max_debuff) * i64::from(power_milli)) / 1000)
            .clamp(1, i64::from(u16::MAX)) as u16;
        let speed = self
            .lv_int(caster, &HOODWINK_SHARPSHOOTER_V.arrow_speed, lvl)
            .max(1);
        let width = self.lv_aoe(caster, &HOODWINK_SHARPSHOOTER_V.arrow_width, lvl);
        let range = self.lv_int(caster, &HOODWINK_SHARPSHOOTER_V.arrow_range, lvl);
        let vision = self.lv_aoe(caster, &HOODWINK_SHARPSHOOTER_V.arrow_vision, lvl);
        let slow_pct = -self
            .laid_stat(Ef::HOODWINK_SHARPSHOOTER_DEBUFF, caster, lvl)
            .delta
            .move_speed_pct();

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
            decoy_owner: charge.decoy_owner,
        });

        self.recoil_from_sharpshooter(charge, from, lvl);
    }

    fn recoil_from_sharpshooter(&mut self, charge: SharpshooterCharge, from: Vec2, lvl: usize) {
        // Backward recoil.
        if self.alive(charge.caster) && !self.rooted(charge.caster) {
            let owner = charge.decoy_owner.unwrap_or(charge.caster);
            let recoil_dist = self.lv_int(owner, &HOODWINK_SHARPSHOOTER_V.recoil_distance, lvl);
            let recoil_ticks = self
                .lv_ticks(owner, &HOODWINK_SHARPSHOOTER_V.recoil_duration, lvl)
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
                Mk::state(Ef::HOODWINK_SHARPSHOOTER_RECOIL, ModFlags::NONE),
                Some(charge.caster),
                Ab::HOODWINK_SHARPSHOOTER,
                Some(u32::from(recoil_ticks).saturating_add(1)),
            );
        }
    }

    /// While she charges, Hoodwink turns her aim towards where she is ordered, at `turn_rate`
    /// degrees a second.
    fn turn_sharpshooter(&mut self, charge: &mut SharpshooterCharge) {
        let Some(&Transform { pos, facing }) = self.transform.get(charge.caster) else {
            return;
        };
        let to = match self.orders.get(charge.caster).map(|orders| orders.current) {
            Some(UnitOrder::Move { pos } | UnitOrder::AttackMove { pos }) => pos,
            Some(UnitOrder::Direction { by }) => pos + by,
            Some(UnitOrder::Attack { last_seen, .. } | UnitOrder::Follow { last_seen, .. }) => {
                last_seen
            }
            _ => return,
        };
        if to == pos {
            return;
        }
        let level = usize::from(charge.level);
        let degrees = self.lv_int(charge.caster, &HOODWINK_SHARPSHOOTER_V.turn_rate, level);
        let rate = degrees_to_brads(degrees) / rules::TICKS_PER_SECOND as u16;
        let (dx, dy, wanted) = unit_dir_milli(pos, to, facing);
        let turned = turn_towards(facing, wanted, rate);
        let (dx, dy) = if turned == wanted {
            (dx, dy)
        } else {
            let (dx, dy, _) = unit_dir_milli(pos, pos, turned);
            (dx, dy)
        };
        (charge.dir_x_milli, charge.dir_y_milli) = (dx as i16, dy as i16);
        if let Some(transform) = self.transform.get_mut(charge.caster) {
            transform.facing = turned;
        }
    }

    fn tick_sharpshooters(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.sharpshooters.len() {
            let mut charge = self.hoodwink.sharpshooters[idx];
            let age = self.tick.saturating_sub(charge.started_tick);
            // No disable ends the charge or looses it early (measured on build 7029).
            if !self.alive(charge.caster) {
                self.hoodwink.sharpshooters.remove(idx);
            } else if age >= u32::from(charge.misfire_ticks) {
                self.hoodwink.sharpshooters.remove(idx);
                self.fire_sharpshooter_bolt(charge);
            } else {
                self.turn_sharpshooter(&mut charge);
                self.hoodwink.sharpshooters[idx] = charge;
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
        let query =
            crate::game::AreaQuery::enemies(bolt.team, bolt.pos, pad, crate::game::Pierce::Bkb)
                .of_kinds(dotaoss_core::UnitTargets::HERO.and(dotaoss_core::UnitTargets::CREEP));
        let mut contacts = self.area_targets_along(query, next);
        contacts.sort_unstable_by_key(|&unit| {
            (
                self.pos(unit)
                    .map_or(i64::MAX, |at| at.distance_squared(bolt.pos)),
                unit,
            )
        });
        for victim in contacts {
            if self.is_hero_or_creep_hero(victim) {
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
        let owner = bolt.decoy_owner.unwrap_or(bolt.caster);
        let credit = if self.entities.contains(bolt.caster) {
            bolt.caster
        } else {
            owner
        };
        self.hits.push_back(Hit::spell_damage(
            Some(credit),
            Some(Inflictor::Ability(Ab::HOODWINK_SHARPSHOOTER)),
            victim,
            damage,
            Dk::Magical,
        ));
        let debuff = Mk::stat_mod(
            Ef::HOODWINK_SHARPSHOOTER_DEBUFF,
            StatDelta {
                move_speed_bp: percent_to_bp(-bolt.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        self.apply_ability_mod(
            victim,
            debuff,
            Some(credit),
            Ab::HOODWINK_SHARPSHOOTER,
            Some(u32::from(bolt.debuff_ticks)),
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
                    tr.step_to(landed);
                }
                self.forget_walk(r.caster);
            } else {
                if let Some(tr) = self.transform.get_mut(r.caster) {
                    tr.step_to(next);
                }
                self.forget_walk(r.caster);
                self.hoodwink.recoils[idx] = r;
                idx += 1;
            }
        }
    }

    pub(crate) fn sharpshooter_charge_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32)> {
        self.hoodwink
            .sharpshooters
            .iter()
            .filter_map(|charge| {
                let owner = charge.decoy_owner.unwrap_or(charge.caster);
                let lvl = usize::from(charge.level);
                let values = &HOODWINK_SHARPSHOOTER_V;
                if self.lv_int(owner, &values.vision_along_indicator, lvl) <= 0 {
                    return None;
                }
                let team = *self.team.get(charge.caster)?;
                let from = self.pos(charge.caster)?;
                let radius = self.lv_aoe(owner, &values.arrow_vision, lvl)
                    + self.lv_int(owner, &values.vision_radius_buffer, lvl);
                Some((1..=5).map(move |step| {
                    let offset =
                        |direction| Fixed::from_ratio(i32::from(direction) * 600 * step, 1000);
                    let at = from
                        + Vec2 {
                            x: offset(charge.dir_x_milli),
                            y: offset(charge.dir_y_milli),
                        };
                    (team, clamp_to_map(at), radius)
                }))
            })
            .flatten()
    }

    /// Per-tick Hoodwink state update.
    #[inline(never)]
    pub(crate) fn tick_hoodwink(&mut self) {
        if self.hoodwink.acorns.is_empty()
            && self.hoodwink.nets.is_empty()
            && self.hoodwink.traps.is_empty()
            && self.hoodwink.decoys.is_empty()
            && self.hoodwink.boomerangs.is_empty()
            && self.hoodwink.sharpshooters.is_empty()
            && self.hoodwink.bolts.is_empty()
            && self.hoodwink.recoils.is_empty()
        {
            return;
        }
        self.tick_acorns();
        self.tick_traps();
        self.tick_nets();
        let decoys = std::mem::take(&mut self.hoodwink.decoys);
        self.hoodwink.decoys = decoys
            .into_iter()
            .filter(|d| self.entities.contains(d.illusion) && self.alive(d.illusion))
            .collect();
        self.tick_boomerangs();
        self.tick_sharpshooters();
        self.tick_bolts();
        self.tick_recoils();
    }

    /// Cleans Hoodwink per-unit state on death, reincarnation, or hero reset.
    #[inline(never)]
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
            if !self.wears_illusion(entity) {
                self.hoodwink
                    .bolts
                    .retain(|b| b.caster != entity && b.decoy_owner != Some(entity));
            }
        }
    }
}

//! Treant Protector (`npc_dota_hero_treant`):
//! - Q — Nature's Grasp (`treant_natures_grasp`)
//! - W — Leech Seed (`treant_leech_seed`)
//! - E — Living Armor (`treant_living_armor`)
//! - D (Shard) — Eyes in the Forest (`treant_eyes_in_the_forest`)
//! - Innate — Nature's Guise (`treant_natures_guise`)
//! - R — Overgrowth (`treant_overgrowth`)

use bota_core::heroes::treant::data::{
    TREANT_EYES_IN_THE_FOREST, TREANT_LEECH_SEED, TREANT_LIVING_ARMOR, TREANT_NATURES_GRASP,
    TREANT_NATURES_GUISE, TREANT_OVERGROWTH,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, kind_def,
    move_towards, rules as r,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind,
    Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{Category, CooldownAdjust, Landed, RemovalReason, Tree, World};

const MAX_VINE_CASTS: usize = 512;
const VINE_PULSE_TICKS: u32 = r::TICKS_PER_SECOND / 2;
const MAX_VINE_PER_CAST: usize = 10;
const MAX_ENCHANTED_TREES: usize = 16;
const MAX_LIVING_ARMORS: usize = 32;
const MAX_LEECH_PULSES: usize = 512;
const FOREST_EYE: bota_core::UnitDef = bota_core::UnitDef {
    day_vision: 0,
    night_vision: 0,
    hit_count: Some(bota_core::HitCount::pips(false)),
    ..bota_core::OBSERVER_WARD
};

/// One cast's vine positions and snapshot of the spell values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VineCast {
    owner: Entity,
    team: Team,
    centers: Vec<Vec2>,
    next_hits: Vec<(Entity, u32)>,
    radius: Fixed,
    vision: i32,
    damage: i32,
    slow_pct: i16,
    started: u32,
    creation: u32,
    latch: u32,
    duration: u32,
    amp_bp: i32,
}

state_hash!(VineCast {
    owner,
    team,
    centers,
    next_hits,
    radius,
    vision,
    damage,
    slow_pct,
    started,
    creation,
    latch,
    duration,
    amp_bp
});

impl VineCast {
    fn alive_at(&self, age: u32, index: usize) -> bool {
        let created = index as u32 * self.creation;
        age >= created && age < created + self.duration
    }
}

/// One tree enchanted by Eyes in the Forest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnchantedTree {
    pub owner: Entity,
    pub team: Team,
    pub tree: Tree,
    pub at: Vec2,
    pub vision_radius: i32,
    pub unit: Entity,
}

impl StateHash for EnchantedTree {
    fn state_hash(&self, h: &mut Fnv) {
        self.owner.state_hash(h);
        self.team.state_hash(h);
        match self.tree {
            Tree::Rooted(i) => {
                h.u8(1);
                (i as u32).state_hash(h);
            }
            Tree::Planted(i) => {
                h.u8(2);
                i.state_hash(h);
            }
        }
        self.at.state_hash(h);
        self.vision_radius.state_hash(h);
        self.unit.state_hash(h);
    }
}

/// Per-unit charge tracker for Eyes in the Forest (`AbilityCharges = 2`, `135s` restore).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EyeCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(EyeCharges {
    unit,
    charges,
    restore_ticks
});

/// Active decaying damage block from Living Armor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LivingArmorBlock {
    pub source: Entity,
    pub unit: Entity,
    pub block_left: i32,
    pub block_loss: i32,
    pub threshold: i32,
}

state_hash!(LivingArmorBlock {
    source,
    unit,
    block_left,
    block_loss,
    threshold
});

/// Scheduled AoE healing pulses from Leech Seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeechPulse {
    pub owner: Entity,
    pub target: Entity,
    pub pos: Vec2,
    pub radius: i32,
    pub heal_per_pulse: i32,
    pub max_units: u8,
    pub pulses_left: u8,
    pub interval_ticks: u16,
    pub next_pulse_in: u16,
}

state_hash!(LeechPulse {
    owner,
    target,
    pos,
    radius,
    heal_per_pulse,
    max_units,
    pulses_left,
    interval_ticks,
    next_pulse_in
});

/// Grace-time tracker for Nature's Guise after leaving tree proximity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuiseGrace {
    pub unit: Entity,
    pub ticks_left: u16,
    pub invisible: bool,
    pub walking: bool,
}

state_hash!(GuiseGrace {
    unit,
    ticks_left,
    invisible,
    walking
});

/// Match-scoped runtime state for Treant Protector; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreantState {
    pub vine_casts: Vec<VineCast>,
    pub eyes: Vec<EnchantedTree>,
    pub eye_charges: Vec<EyeCharges>,
    pub living_armor_blocks: Vec<LivingArmorBlock>,
    pub leech_pulses: Vec<LeechPulse>,
    pub guise_grace: Vec<GuiseGrace>,
}

impl StateHash for TreantState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.vine_casts.is_empty() {
            h.u8(0x23);
            self.vine_casts.state_hash(h);
        }
        if !self.eyes.is_empty() {
            h.u8(0x24);
            self.eyes.state_hash(h);
        }
        if !self.eye_charges.is_empty() {
            h.u8(0x25);
            self.eye_charges.state_hash(h);
        }
        if !self.living_armor_blocks.is_empty() {
            h.u8(0x26);
            self.living_armor_blocks.state_hash(h);
        }
        if !self.leech_pulses.is_empty() {
            h.u8(0x27);
            self.leech_pulses.state_hash(h);
        }
        if !self.guise_grace.is_empty() {
            h.u8(0x28);
            self.guise_grace.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TreantState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            vine_casts: vec![VineCast {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                centers: vec![Vec2::ZERO],
                next_hits: vec![(crate::engine::Specimen::high(), 16)],
                radius: r::units(135),
                vision: 150,
                damage: 40,
                slow_pct: 40,
                started: 1,
                creation: 3,
                latch: 9,
                duration: 360,
                amp_bp: r::NOMINAL_BP,
            }],
            eyes: vec![EnchantedTree {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                tree: Tree::Rooted(1),
                at: Vec2::ZERO,
                vision_radius: 800,
                unit: crate::engine::Specimen::high(),
            }],
            eye_charges: vec![EyeCharges {
                unit: crate::engine::Specimen::high(),
                charges: 1,
                restore_ticks: 4050,
            }],
            living_armor_blocks: vec![LivingArmorBlock {
                source: crate::engine::Specimen::high(),
                unit: crate::engine::Specimen::high(),
                block_left: 120,
                block_loss: 20,
                threshold: 10,
            }],
            leech_pulses: vec![LeechPulse {
                owner: crate::engine::Specimen::high(),
                target: crate::engine::Specimen::low(),
                pos: Vec2::ZERO,
                radius: 650,
                heal_per_pulse: 25,
                max_units: 5,
                pulses_left: 2,
                interval_ticks: 22,
                next_pulse_in: 22,
            }],
            guise_grace: vec![GuiseGrace {
                unit: crate::engine::Specimen::high(),
                ticks_left: 30,
                invisible: true,
                walking: true,
            }],
        }
    }
}

impl World {
    fn has_standing_tree_within(&self, at: Vec2, radius: Fixed) -> bool {
        let reach = i64::from(radius.raw);
        let rooted = self
            .trees
            .rooted_near(at, reach)
            .any(|i| self.trees.spots()[i].within(at, radius));
        rooted || self.trees.planted().iter().any(|t| t.at.within(at, radius))
    }

    fn nearest_standing_tree(
        &self,
        from: Vec2,
        max_range: Fixed,
        aim: Vec2,
    ) -> Option<(Tree, Vec2)> {
        let reach = i64::from(max_range.raw);
        let mut best: Option<(i64, Tree, Vec2)> = None;
        for i in self.trees.rooted_near(from, reach) {
            let at = self.trees.spots()[i];
            if !at.within(from, max_range) {
                continue;
            }
            let d2 = at.distance_squared(aim);
            if best.is_none_or(|(bd, _, _)| d2 < bd) {
                best = Some((d2, Tree::Rooted(i), at));
            }
        }
        for planted in self.trees.planted() {
            if !planted.at.within(from, max_range) {
                continue;
            }
            let d2 = planted.at.distance_squared(aim);
            if best.is_none_or(|(bd, _, _)| d2 < bd) {
                best = Some((d2, Tree::Planted(planted.id), planted.at));
            }
        }
        best.map(|(_, tree, at)| (tree, at))
    }

    pub(crate) fn cast_natures_grasp(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, team)) =
            self.validate_point_cast(caster, Ab::NATURES_GRASP, target, None)
        else {
            return false;
        };
        if self.treant.vine_casts.len() >= MAX_VINE_CASTS {
            return false;
        }
        let data = &TREANT_NATURES_GRASP;
        let spacing = self.ab_int(caster, data, "vine_spawn_interval", lvl).max(1);
        let distance = (bota_core::isqrt64(from.distance_squared(to)) >> Fixed::FRAC_BITS) as i32;
        let count = ((distance + spacing - 1) / spacing + 1) as usize;
        let centers = (0..count.min(MAX_VINE_PER_CAST))
            .map(|index| move_towards(from, to, r::units(spacing * index as i32)))
            .collect();
        self.treant.vine_casts.push(VineCast {
            owner: caster,
            team,
            centers,
            next_hits: Vec::new(),
            radius: self.widened_of(caster, self.ab_int(caster, data, "latch_range", lvl)),
            vision: self.ab_aoe(caster, data, "latch_vision", lvl),
            damage: self.ab_int(caster, data, "damage_per_second", lvl) * VINE_PULSE_TICKS as i32
                / r::TICKS_PER_SECOND as i32,
            slow_pct: self.ab_int(caster, data, "movement_slow", lvl) as i16,
            started: self.tick,
            creation: self.ab_ticks(caster, data, "creation_interval", lvl),
            latch: self.ab_ticks(caster, data, "initial_latch_delay", lvl),
            duration: self.ab_ticks(caster, data, "vines_duration", lvl),
            amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        });
        true
    }

    pub(crate) fn vine_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.treant.vine_casts.iter().flat_map(|cast| {
            let age = self.tick.saturating_sub(cast.started);
            cast.centers
                .iter()
                .enumerate()
                .filter(move |&(index, _)| cast.alive_at(age, index))
                .map(move |(_, &at)| (cast.team, at, cast.vision, false))
        })
    }

    fn heal_leech_allies(
        &mut self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        amount: i32,
        max_units: u8,
    ) {
        if amount <= 0 || max_units == 0 {
            return;
        }
        let mut allies = self.leech_allies_near(caster, center, radius);
        allies.sort_by_key(|&a| {
            let missing = self
                .stats
                .get(a)
                .zip(self.health.get(a))
                .map_or(0, |(s, h)| (s.max_hp - h.hp).raw);
            let is_hero = self.kind.get(a) == Some(&UnitKind::Hero);
            (!is_hero, -missing)
        });
        for ally in allies.into_iter().take(usize::from(max_units)) {
            let _ = super::restoration::heal(
                ally,
                Fixed::from_int(amount),
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
        }
    }

    fn leech_allies_near(&self, caster: Entity, center: Vec2, radius: i32) -> Vec<Entity> {
        let mut allies = Vec::new();
        let reach = self.widened_of(caster, radius);
        self.bodies.near(center, reach, |body| {
            let unit = body.entity;
            if self.alive(unit)
                && self.team.get(unit) == self.team.get(caster)
                && self.kind.get(unit).is_some_and(|&kind| {
                    kind_def(kind).struck_by_area_spells
                        && kind_def(kind).selectable
                        && kind != UnitKind::Courier
                })
                && self
                    .stats
                    .get(unit)
                    .is_some_and(|s| !s.out_of_world && !s.invulnerable)
                && self
                    .pos(unit)
                    .is_some_and(|at| at.within(center, reach + body.bound))
            {
                allies.push(unit);
            }
        });
        allies.sort_unstable();
        allies
    }

    fn apply_leech_seed(&mut self, caster: Entity, victim: Entity, lvl: usize, attack: i32) {
        let Some(center) = self.pos(victim) else {
            return;
        };
        let data = &TREANT_LEECH_SEED;
        let duration = self.ab_ticks(caster, data, "duration", lvl).max(1);
        let damage = self.ab_int(caster, data, "leech_damage", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        self.push_spell_hit(
            Some(caster),
            Ab::LEECH_SEED,
            victim,
            damage,
            Dk::Magical,
            amp,
        );
        let control = Mk::StatMod {
            effect: Ef::LEECH_SEED,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::ROOTED.and(ModFlags::DISARMED),
        };
        self.apply_ability_mod(
            victim,
            control,
            Some(caster),
            Ab::LEECH_SEED,
            Some(duration),
        );
        self.refresh_stats_of(victim);
        let flat = self.ab_int(caster, data, "flat_heal", lvl);
        let pct = self.ab_int(caster, data, "leech_heal", lvl);
        let pulses = self
            .ab_int(caster, data, "healing_pulse_count", lvl)
            .clamp(1, 10) as u8;
        let interval = (duration / u32::from(pulses.saturating_sub(1).max(1))).max(1) as u16;
        let pulse = LeechPulse {
            owner: caster,
            target: victim,
            pos: center,
            radius: self.ab_int(caster, data, "radius", lvl),
            heal_per_pulse: flat + attack * pct / 100,
            max_units: self
                .ab_int(caster, data, "max_heal_units", lvl)
                .clamp(1, 20) as u8,
            pulses_left: pulses - 1,
            interval_ticks: interval,
            next_pulse_in: interval,
        };
        self.heal_leech_allies(
            caster,
            center,
            pulse.radius,
            pulse.heal_per_pulse,
            pulse.max_units,
        );
        if pulse.pulses_left == 0 {
            return;
        }
        if self.treant.leech_pulses.len() >= MAX_LEECH_PULSES {
            self.treant.leech_pulses.remove(0);
        }
        self.treant.leech_pulses.push(pulse);
    }

    pub(crate) fn cast_leech_seed(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::LEECH_SEED, target, None, false)
        else {
            return false;
        };
        if self.item_wave_c.reflecting {
            if self.resolve_unit_spell_target(caster, cast.target, Ab::LEECH_SEED, true) {
                let attack = self.stats.get(caster).map_or(0, |stats| stats.damage);
                self.apply_leech_seed(caster, cast.target, lvl, attack);
            }
            return true;
        }
        if self.disarmed(caster)
            || !self.leech_seed_target(cast.target)
            || !self.open_to_attack_from(caster, cast.target)
        {
            return false;
        }
        self.launch_orb_attack(
            caster,
            cast.target,
            crate::game::HitEffect::LeechSeed { level: lvl as u8 },
        );
        true
    }

    fn leech_seed_target(&self, on: Entity) -> bool {
        self.kind.get(on).is_some_and(|&kind| {
            kind_def(kind).struck_by_area_spells
                && kind_def(kind).selectable
                && !kind_def(kind).structure
                && !matches!(kind, UnitKind::Ward | UnitKind::Courier)
        })
    }

    fn is_living_armor_target(&self, side: Team, u: Entity) -> bool {
        self.alive(u)
            && self.team.get(u) == Some(&side)
            && self.kind.get(u).is_some_and(|&k| {
                k == UnitKind::Hero
                    || kind_def(k).structure
                    || (kind_def(k).struck_by_area_spells && k != UnitKind::Courier)
            })
            && self
                .stats
                .get(u)
                .is_some_and(|s| !s.out_of_world && !s.invulnerable)
    }

    fn resolve_living_armor_targets(
        &self,
        caster: Entity,
        side: Team,
        target: Target,
        aoe_r: i32,
    ) -> Vec<Entity> {
        let mut out = Vec::new();
        let center = match target {
            Target::Unit(id) => {
                let Some(u) = self
                    .of_wire(id)
                    .filter(|&u| self.is_living_armor_target(side, u))
                else {
                    return out;
                };
                if aoe_r == 0 {
                    out.push(u);
                    return out;
                }
                self.pos(u).unwrap_or(Vec2::ZERO)
            }
            Target::Pos(raw) => {
                let pt = clamp_to_map(raw);
                if aoe_r == 0 {
                    let best = self
                        .entities
                        .iter()
                        .filter(|&u| {
                            self.is_living_armor_target(side, u)
                                && self
                                    .kind
                                    .get(u)
                                    .is_some_and(|&k| k == UnitKind::Hero || kind_def(k).structure)
                        })
                        .min_by_key(|&u| self.pos(u).map_or(i64::MAX, |p| p.distance_squared(pt)));
                    if let Some(u) = best {
                        out.push(u);
                    }
                    return out;
                }
                pt
            }
            _ => return out,
        };
        let reach = self.widened_of(caster, aoe_r);
        for u in self.entities.iter() {
            if !self.is_living_armor_target(side, u) {
                continue;
            }
            let hull = self.hull.get(u).map_or(Fixed::ZERO, |h| h.bound);
            if self.pos(u).is_some_and(|p| p.within(center, reach + hull)) {
                out.push(u);
            }
        }
        out
    }

    fn put_living_armor_block(
        &mut self,
        source: Entity,
        unit: Entity,
        block_base: i32,
        loss: i32,
        threshold: i32,
    ) {
        if let Some(entry) = self
            .treant
            .living_armor_blocks
            .iter_mut()
            .find(|b| b.unit == unit)
        {
            entry.source = source;
            entry.block_left = block_base;
            entry.block_loss = loss;
            entry.threshold = threshold;
        } else {
            if self.treant.living_armor_blocks.len() >= MAX_LIVING_ARMORS {
                let oldest = self.treant.living_armor_blocks.remove(0);
                self.remove_living_armor(oldest);
            }
            self.treant.living_armor_blocks.push(LivingArmorBlock {
                source,
                unit,
                block_left: block_base,
                block_loss: loss,
                threshold,
            });
        }
    }

    /// E — Living Armor: global friendly-only buff (heroes, creeps, and buildings) granting
    /// HP regen and decaying damage block. L25L talent applies in 450 AoE.
    pub(crate) fn cast_living_armor(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let d = &TREANT_LIVING_ARMOR;
        let aoe_r = self.ab_int(caster, d, "aoe_radius", lvl);
        let recipients = self.resolve_living_armor_targets(caster, side, target, aoe_r);
        if recipients.is_empty() {
            return false;
        }
        let hps = self.ab_int(caster, d, "heal_per_second", lvl);
        let dur = self.ab_ticks(caster, d, "duration", lvl);
        let block_base = self.ab_int(caster, d, "damage_block_base", lvl);
        let block_loss = self.ab_int(caster, d, "damage_block_loss", lvl).max(0);
        let threshold = self.ab_int(caster, d, "damage_block_threshold", lvl).max(0);
        let buff = Mk::StatMod {
            effect: Ef::LIVING_ARMOR,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                hp_regen_tenths: (hps * 10) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        for u in recipients {
            self.apply_ability_mod(u, buff, Some(caster), Ab::LIVING_ARMOR, Some(dur));
            self.refresh_stats_of(u);
            self.put_living_armor_block(caster, u, block_base, block_loss, threshold);
        }
        true
    }

    pub(crate) fn soak_living_armor(
        blocks: &mut [LivingArmorBlock],
        modifiers: Option<&mut crate::game::Modifiers>,
        unit: Entity,
        taken: i32,
    ) -> i32 {
        let Some(entry) = blocks
            .iter_mut()
            .find(|b| b.unit == unit && b.block_left > 0)
        else {
            return taken;
        };
        let Some(buff) = modifiers.and_then(|mods| {
            mods.0.iter_mut().find(|held| {
                held.kind.effect_id() == Ef::LIVING_ARMOR && held.ticks_left != Some(0)
            })
        }) else {
            return taken;
        };
        if taken <= 0 || taken < entry.threshold {
            return taken;
        }
        let blocked = taken.min(entry.block_left);
        entry.block_left = (entry.block_left - entry.block_loss).max(0);
        if entry.block_left == 0 {
            buff.ticks_left = Some(0);
        }
        taken - blocked
    }

    fn remove_living_armor(&mut self, block: LivingArmorBlock) {
        self.remove_modifiers_where(block.unit, RemovalReason::Teardown, |held| {
            held.kind.effect_id() == Ef::LIVING_ARMOR && held.source == Some(block.source)
        });
        self.refresh_stats_of(block.unit);
    }

    pub(crate) fn remove_exhausted_living_armor(&mut self) {
        let mut blocks = std::mem::take(&mut self.treant.living_armor_blocks);
        blocks.retain(|&block| {
            if block.block_left <= 0 {
                self.remove_living_armor(block);
                false
            } else {
                true
            }
        });
        self.treant.living_armor_blocks = blocks;
    }

    pub(crate) fn cast_eyes_in_the_forest(
        &mut self,
        caster: Entity,
        _lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.has_shard(caster) || !self.alive(caster) {
            return None;
        }
        let (from, team) = (self.pos(caster)?, self.team.get(caster).copied()?);
        let aim = match target {
            Target::Pos(at) => clamp_to_map(at),
            Target::Unit(id) => self.pos(self.of_wire(id)?)?,
            _ => return None,
        };
        let data = &TREANT_EYES_IN_THE_FOREST;
        let range = self.ability_cast_range(caster, Ab::EYES_IN_THE_FOREST, 1, false);
        let reach = r::units(self.reach_of(caster, range) + r::CAST_RANGE_MOTION_BUFFER);
        let (tree, at) = self.nearest_standing_tree(from, reach, aim)?;
        let max = self.ab_int(caster, data, "AbilityCharges", 0).clamp(1, 10) as u8;
        let slot_cd = self.spend_eye_charge(caster, max, self.eye_restore_ticks(caster))?;
        self.remove_eyes_where(|_, eye| eye.owner == caster && eye.tree == tree);
        let duration = self.ab_ticks(caster, data, "duration", 0);
        let hits = self.ab_int(caster, data, "hits_to_kill", 0) as u16;
        let unit = self.spawn_timed_summon(
            caster,
            Ab::EYES_IN_THE_FOREST,
            &FOREST_EYE,
            at,
            duration,
            Some(hits),
            MAX_ENCHANTED_TREES,
        );
        self.remove_eye_hosts();
        self.treant.eyes.push(EnchantedTree {
            owner: caster,
            team,
            tree,
            at,
            vision_radius: self.ab_aoe(caster, data, "vision_aoe", 0),
            unit,
        });
        Some(CooldownAdjust::Set(slot_cd))
    }

    fn eye_restore_ticks(&self, unit: Entity) -> u16 {
        let raw = self.ab_ticks(
            unit,
            &TREANT_EYES_IN_THE_FOREST,
            "AbilityChargeRestoreTime",
            0,
        );
        self.cooldown_after_rate(unit, raw)
            .clamp(1, u32::from(u16::MAX)) as u16
    }

    fn remove_eyes_where(&mut self, pred: impl Fn(&Self, &EnchantedTree) -> bool) -> bool {
        let mut eyes = std::mem::take(&mut self.treant.eyes);
        let original = eyes.len();
        eyes.retain(|eye| {
            if pred(self, eye) {
                if self.entities.contains(eye.unit) {
                    self.despawn(eye.unit);
                }
                false
            } else {
                true
            }
        });
        let removed = eyes.len() != original;
        self.treant.eyes = eyes;
        removed
    }

    pub(crate) fn remove_eye_hosts(&mut self) -> bool {
        self.remove_eyes_where(|world, eye| {
            world.trees.spot(eye.tree).is_none() || !world.alive(eye.unit)
        })
    }

    fn spend_eye_charge(&mut self, unit: Entity, max_c: u8, restore: u16) -> Option<u32> {
        let pos = self
            .treant
            .eye_charges
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                self.treant.eye_charges.push(EyeCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.treant.eye_charges.len() - 1
            });
        let entry = &mut self.treant.eye_charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.charges < max_c && entry.restore_ticks == 0 {
            entry.restore_ticks = restore;
        }
        Some(if entry.charges == 0 {
            u32::from(entry.restore_ticks)
        } else {
            0
        })
    }

    pub(crate) fn cast_overgrowth(&mut self, caster: Entity, lvl: usize) -> bool {
        let Some(from) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let data = &TREANT_OVERGROWTH;
        let duration = self.ab_ticks(caster, data, "duration", lvl).max(1);
        let radius = self.ab_int(caster, data, "radius", lvl);
        let debuff = Mk::Periodic {
            effect: Ef::OVERGROWTH,
            dispel: CoreDispel::Basic,
            interval_ticks: r::TICKS_PER_SECOND as u16,
            amount: self.ab_int(caster, data, "damage", lvl),
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::ROOTED
                .and(ModFlags::DISARMED)
                .and(ModFlags::REVEALED),
        };
        for victim in self.enemies_in_radius(caster, from, radius, true) {
            self.apply_ability_mod(victim, debuff, Some(caster), Ab::OVERGROWTH, Some(duration));
            self.refresh_stats_of(victim);
        }
        let bloom_duration = self.ab_ticks(caster, data, "bloom_duration", lvl);
        if bloom_duration > 0 {
            let bloom = Mk::StatMod {
                effect: Ef::SUPER_BLOOM,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::PHASED,
            };
            self.apply_ability_mod(
                caster,
                bloom,
                Some(caster),
                Ab::OVERGROWTH,
                Some(bloom_duration),
            );
            self.refresh_stats_of(caster);
        }
        true
    }

    pub(crate) fn on_attack_landed_treant(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if self.wears_illusion(by) || !self.alive(on) || !self.leech_seed_target(on) {
            return;
        }
        if let crate::game::HitEffect::LeechSeed { level } = blow.effect
            && self.resolve_unit_spell_target(by, on, Ab::LEECH_SEED, false)
        {
            self.apply_leech_seed(by, on, usize::from(level), blow.amount);
        }
        self.try_super_bloom_splash(by, on, blow);
    }

    pub(crate) fn maybe_consume_leech_seed(
        &mut self,
        by: Entity,
        on: Entity,
    ) -> crate::game::HitEffect {
        use crate::game::HitEffect;
        if self.wears_illusion(by)
            || self.silenced(by)
            || self.broken(by)
            || !self.foes(by, on)
            || !self.leech_seed_target(on)
        {
            return HitEffect::None;
        }
        let Some((index, slot)) = self.abilities.get(by).and_then(|book| {
            book.slots
                .iter()
                .enumerate()
                .find(|(_, slot)| {
                    slot.id == Ab::LEECH_SEED
                        && slot.level > 0
                        && slot.auto_cast
                        && slot.cooldown == 0
                })
                .map(|(index, slot)| (index, *slot))
        }) else {
            return HitEffect::None;
        };
        let cost = self.ability_mana_cost(by, Ab::LEECH_SEED, slot.level);
        if self.short_of_mana_for_cast(by, slot) {
            return HitEffect::None;
        }
        let cooldown = if self.wtf {
            0
        } else {
            self.ability_cooldown(by, Ab::LEECH_SEED, slot.level)
        };
        self.abilities.get_mut(by).expect("Leech Seed book").slots[index].cooldown = cooldown;
        if let Some(mana) = self.mana.get_mut(by) {
            mana.mana -= Fixed::from_int(cost);
        }
        HitEffect::LeechSeed {
            level: slot.level - 1,
        }
    }

    fn try_super_bloom_splash(&mut self, by: Entity, on: Entity, blow: &Landed) {
        let in_bloom = self
            .modifiers
            .get(by)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::SUPER_BLOOM));
        if !in_bloom {
            return;
        }
        let og_lvl = usize::from(self.carried_level(by, Ab::OVERGROWTH).clamp(1, 3) - 1);
        let d = &TREANT_OVERGROWTH;
        let splash_pct = self.ab_int(by, d, "splash_pct", og_lvl);
        let splash_r = self.ab_int(by, d, "splash_radius", og_lvl);
        let splash_dmg = (blow.dealt * splash_pct) / 100;
        if splash_r <= 0 || splash_dmg <= 0 {
            return;
        }
        for v in self.enemies_in_radius(by, blow.at, splash_r, true) {
            if v != on {
                self.push_splash_hit(
                    Some(by),
                    v,
                    splash_dmg,
                    Some(Inflictor::Ability(Ab::OVERGROWTH)),
                    Category::Plain,
                );
            }
        }
    }

    pub(crate) fn on_damage_treant(&mut self, felt: &[Landed]) {
        for blow in felt {
            let unit = blow.target;
            if blow.removal
                || blow.amount <= 0
                || !self.alive(unit)
                || self.carried_level(unit, Ab::NATURES_GUISE) == 0
                || self
                    .treant
                    .guise_grace
                    .iter()
                    .any(|state| state.unit == unit && state.walking)
                || !blow.source.is_some_and(|source| {
                    self.owner.contains(source) && self.team.get(source) != self.team.get(unit)
                })
            {
                continue;
            }
            let cd = self.ab_ticks(unit, &TREANT_NATURES_GUISE, "cooldown_time", 0);
            let lockout = Mk::StatMod {
                effect: Ef::NATURES_GUISE_CD,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(unit, lockout, Some(unit), Ab::NATURES_GUISE, Some(cd));
        }
    }

    fn tick_vine_casts(&mut self) {
        let mut casts = std::mem::take(&mut self.treant.vine_casts);
        casts.retain_mut(|cast| {
            let age = self.tick.saturating_sub(cast.started);
            if age >= (cast.centers.len() - 1) as u32 * cast.creation + cast.duration {
                return false;
            }
            if age >= cast.latch {
                self.pulse_vine_cast(cast, age);
            }
            true
        });
        self.treant.vine_casts = casts;
    }

    fn pulse_vine_cast(&mut self, cast: &mut VineCast, age: u32) {
        let mut victims = Vec::new();
        for (index, &center) in cast.centers.iter().enumerate() {
            let latch_at = cast.latch + index as u32 * cast.creation;
            if cast.alive_at(age, index)
                && age >= latch_at
                && (age - latch_at).is_multiple_of(VINE_PULSE_TICKS)
            {
                victims.extend(self.enemies_near_point(cast.team, center, cast.radius));
            }
        }
        if victims.is_empty() {
            return;
        }
        victims.sort_unstable();
        victims.dedup();
        cast.next_hits.retain(|&(_, next)| next > age);
        victims.retain(|victim| !cast.next_hits.iter().any(|&(unit, _)| unit == *victim));
        cast.next_hits.extend(
            victims
                .iter()
                .map(|&victim| (victim, age + VINE_PULSE_TICKS)),
        );
        let slow = Mk::StatMod {
            effect: Ef::NATURES_GRASP,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -cast.slow_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        for victim in victims {
            self.apply_ability_mod(
                victim,
                slow,
                Some(cast.owner),
                Ab::NATURES_GRASP,
                Some(VINE_PULSE_TICKS + 1),
            );
            self.push_spell_hit(
                Some(cast.owner),
                Ab::NATURES_GRASP,
                victim,
                cast.damage,
                Dk::Magical,
                cast.amp_bp,
            );
            self.refresh_stats_of(victim);
        }
    }

    fn tick_eyes(&mut self) {
        self.remove_eye_hosts();
        let mut charges = std::mem::take(&mut self.treant.eye_charges);
        charges.retain_mut(|entry| {
            if !self.entities.contains(entry.unit) {
                return false;
            }
            let max = self
                .ab_int(entry.unit, &TREANT_EYES_IN_THE_FOREST, "AbilityCharges", 0)
                .clamp(1, 10) as u8;
            if entry.charges < max {
                entry.restore_ticks = entry.restore_ticks.saturating_sub(1);
                if entry.restore_ticks == 0 {
                    entry.charges += 1;
                    if entry.charges < max {
                        entry.restore_ticks = self.eye_restore_ticks(entry.unit);
                    }
                }
            }
            entry.charges < max
        });
        self.treant.eye_charges = charges;
    }

    fn tick_leech_pulses(&mut self) {
        if self.treant.leech_pulses.is_empty() {
            return;
        }
        let pulses = std::mem::take(&mut self.treant.leech_pulses);
        let mut keep = Vec::with_capacity(pulses.len());
        for mut p in pulses {
            if self.alive(p.target)
                && let Some(tpos) = self.pos(p.target)
            {
                p.pos = tpos;
            }
            p.next_pulse_in = p.next_pulse_in.saturating_sub(1);
            if p.next_pulse_in == 0 {
                self.heal_leech_allies(p.owner, p.pos, p.radius, p.heal_per_pulse, p.max_units);
                p.pulses_left = p.pulses_left.saturating_sub(1);
                p.next_pulse_in = p.interval_ticks;
            }
            if p.pulses_left > 0 {
                keep.push(p);
            }
        }
        self.treant.leech_pulses = keep;
    }

    fn near_guise_tree(&self, unit: Entity) -> bool {
        let reach = self.widened_of(unit, self.ab_int(unit, &TREANT_NATURES_GUISE, "radius", 0));
        self.pos(unit).is_some_and(|at| {
            self.has_standing_tree_within(at, reach)
                || self.treant.vine_casts.iter().any(|cast| {
                    let age = self.tick.saturating_sub(cast.started);
                    cast.centers.iter().enumerate().any(|(index, &center)| {
                        cast.alive_at(age, index) && center.within(at, reach)
                    })
                })
        })
    }

    fn update_natures_guise_for(&mut self, unit: Entity) {
        let near = !self.broken(unit) && self.near_guise_tree(unit);
        let index = self
            .treant
            .guise_grace
            .iter()
            .position(|state| state.unit == unit);
        let mut state = index.map_or(
            GuiseGrace {
                unit,
                ticks_left: 0,
                invisible: false,
                walking: false,
            },
            |index| self.treant.guise_grace[index],
        );
        let locked = self.has_guise_effect(unit, Ef::NATURES_GUISE_CD);
        if near {
            state.walking |= !locked;
            state.ticks_left = self.ab_ticks(unit, &TREANT_NATURES_GUISE, "grace_time", 0) as u16;
        } else {
            state.ticks_left = state.ticks_left.saturating_sub(1);
        }
        if state.ticks_left == 0 || self.broken(unit) {
            if state.invisible {
                self.start_guise_cooldown(unit);
            }
            state.walking = false;
            state.invisible = false;
        }
        self.set_guise_stats(unit, near, state);
        match (index, state.ticks_left > 0) {
            (Some(index), true) => self.treant.guise_grace[index] = state,
            (Some(index), false) => {
                self.treant.guise_grace.remove(index);
            }
            (None, true) => self.treant.guise_grace.push(state),
            (None, false) => {}
        }
    }

    fn has_guise_effect(&self, unit: Entity, effect: Ef) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|mods| mods.active().any(|held| held.kind.effect_id() == effect))
    }

    fn set_guise_stats(&mut self, unit: Entity, near: bool, state: GuiseGrace) {
        let flags = if state.walking {
            ModFlags::TREE_WALKING
        } else {
            ModFlags::NONE
        };
        let flags = if state.invisible {
            flags.and(ModFlags::INVISIBLE)
        } else {
            flags
        };
        let speed = if near {
            self.ab_int(unit, &TREANT_NATURES_GUISE, "movement_bonus", 0)
        } else {
            0
        };
        let modifier = Mk::StatMod {
            effect: Ef::NATURES_GUISE,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: speed as i16,
                ..StatDelta::ZERO
            },
            flags,
        };
        if speed == 0 && flags == ModFlags::NONE {
            if self.has_guise_effect(unit, Ef::NATURES_GUISE) {
                self.remove_modifiers_where(unit, RemovalReason::Replaced, |held| {
                    held.kind.effect_id() == Ef::NATURES_GUISE
                });
                self.refresh_stats_of(unit);
            }
        } else if !self.wears(unit, modifier) {
            self.apply_ability_mod(unit, modifier, Some(unit), Ab::NATURES_GUISE, None);
            self.refresh_stats_of(unit);
        }
    }

    pub(crate) fn cast_natures_guise(&mut self, unit: Entity) -> Option<CooldownAdjust> {
        let state = self
            .treant
            .guise_grace
            .iter_mut()
            .find(|state| state.unit == unit)?;
        if !state.walking || state.invisible {
            return None;
        }
        state.invisible = true;
        let state = *state;
        self.set_guise_stats(unit, self.near_guise_tree(unit), state);
        Some(CooldownAdjust::Set(0))
    }

    pub(crate) fn break_guise_on_attack(&mut self, unit: Entity) {
        if let Some(state) = self
            .treant
            .guise_grace
            .iter_mut()
            .find(|state| state.unit == unit && state.invisible)
        {
            state.invisible = false;
            let state = *state;
            self.start_guise_cooldown(unit);
            self.set_guise_stats(unit, self.near_guise_tree(unit), state);
        }
    }

    fn start_guise_cooldown(&mut self, unit: Entity) {
        let cooldown = if self.wtf {
            0
        } else {
            self.ability_cooldown(unit, Ab::NATURES_GUISE, 1)
        };
        if let Some(book) = self.abilities.get_mut(unit)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == Ab::NATURES_GUISE)
        {
            slot.cooldown = cooldown;
        }
    }

    fn tick_natures_guise(&mut self) {
        let holders: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter(|&u| self.alive(u) && self.carried_level(u, Ab::NATURES_GUISE) > 0)
            .collect();
        for u in holders {
            self.update_natures_guise_for(u);
        }
    }

    /// Per-tick update for Nature's Grasp vines, Eyes in the Forest, Leech Seed pulses,
    /// Living Armor housekeeping, and Nature's Guise innate tree-walking/invisibility.
    pub(crate) fn tick_treant(&mut self) {
        self.tick_vine_casts();
        self.tick_eyes();
        self.tick_leech_pulses();
        if !self.treant.living_armor_blocks.is_empty() {
            let modifiers = &self.modifiers;
            self.treant.living_armor_blocks.retain(|b| {
                modifiers
                    .get(b.unit)
                    .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::LIVING_ARMOR))
            });
        }
        self.tick_natures_guise();
    }

    /// Cleans up Treant Protector runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_treant(&mut self, entity: Entity, full: bool) {
        let mut blocks = std::mem::take(&mut self.treant.living_armor_blocks);
        blocks.retain(|&block| {
            if block.unit == entity || (full && block.source == entity) {
                self.remove_living_armor(block);
                false
            } else {
                true
            }
        });
        self.treant.living_armor_blocks = blocks;
        if self
            .treant
            .guise_grace
            .iter()
            .any(|state| state.unit == entity && state.invisible)
        {
            self.start_guise_cooldown(entity);
        }
        self.treant.guise_grace.retain(|g| g.unit != entity);
        if full {
            self.treant.vine_casts.retain(|p| p.owner != entity);
            self.remove_eyes_where(|_, eye| eye.owner == entity);
            self.treant.eye_charges.retain(|c| c.unit != entity);
            self.treant.leech_pulses.retain(|p| p.owner != entity);
        }
    }
}

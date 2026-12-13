//! Bex & Bogg (`npc_dota_hero_bex`) — Dota 7.42a build 7029:
//! - Innate: Mouth of Madness (`bex_madness`, breakable, strong-dispellable Madness buildup & Mad state)
//! - Q: Cosmic Horrors (`bex_cosmic_horrors`, Shard split into Lesser Cosmic Horrors)
//! - W: Eldritch Grasp (`bex_eldritch_grasp`, ally-anchored latch, slow, reveal, DoT & pull)
//! - E: Shriek of Shuggoth (`bex_shriek` + `bex_shriek_stop`, cone waves or radial waves in Howling Mass)
//! - R: The Howling Mass (`bex_howling_mass`, all-damage barrier, rolling motion, chew aura, Shard horror release)
//!      + Engorge (`bex_engorge`, swallow enemies, pause Madness, extend Howling Mass, disgorge knockback)
//! - D (Scepter): Tendril from Beyond (`bex_tendril` + `bex_tendril_strike`, pip ward slamming highest-Madness line)

use bota_core::heroes::bex::data::{
    BEX_COSMIC_HORRORS_V, BEX_ELDRITCH_GRASP_V, BEX_ENGORGE_V, BEX_HOWLING_MASS_V, BEX_MADNESS_V,
    BEX_SHRIEK, BEX_SHRIEK_V, BEX_TENDRIL_STRIKE, BEX_TENDRIL_STRIKE_V, BEX_TENDRIL_V,
};
use bota_core::heroes::bex::{
    BEX_COSMIC_HORROR_LESSER_UNIT, BEX_COSMIC_HORROR_UNIT, BEX_TENDRIL_UNIT,
};
use bota_core::{
    Control, Damage, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta,
    clamp_to_map, facing_towards, isqrt64, move_towards, point_ahead, rules, turn_towards,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, RejectReason,
    RelocationCause, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    InstantAttackSpec, Landed, Modifier, ModifierExtra, PushKind, RemovalReason, StatBonus,
    UnitOrder, World, wire_id,
};

const MAX_MADNESS_RECORDS: usize = 64;
const MAX_HORROR_GLOBS: usize = 32;
const MAX_HORROR_SPAWNS: usize = 128;
const MAX_HORRORS: usize = 128;
const MAX_GRASPS: usize = 32;
const MAX_GRASP_PULLS: usize = 64;
const MAX_SHRIEKS: usize = 16;
const MAX_SHRIEK_WAVES: usize = 128;
const MAX_HOWLING_MASSES: usize = 16;
const MAX_ENGORGES: usize = 16;
const MAX_TENDRIL_SPAWNS: usize = 16;
const MAX_TENDRILS: usize = 16;
const MAX_WAVE_HITS: usize = 64;
const MAX_GRASP_VICTIMS: usize = 32;
const MAX_ENGORGE_VICTIMS: usize = 32;

/// Milliseconds per simulation tick (rounded for cadence arithmetic).
const TICK_MS: i32 = 1000 / rules::TICKS_PER_SECOND as i32;

/// Fake ranged projectile speed used when a melee hero attacks from range while Mad.
const MAD_MELEE_PROJECTILE_SPEED: i32 = 900;

fn angle_from_degrees(deg: i32) -> Angle {
    Angle {
        brads: ((i64::from(deg) * 65_536 / 360) & 0xFFFF) as u16,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MadnessRecord {
    pub victim: Entity,
    pub caster: Entity,
    pub stacks_milli: i32,
    pub decay_delay_ticks: u16,
    pub decay_acc_ms: u16,
    pub mad_attack_cd: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CosmicHorrorGlob {
    pub caster: Entity,
    pub lvl: usize,
    pub from: Vec2,
    pub to: Vec2,
    pub elapsed: u16,
    pub total: u16,
    pub vision_radius: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HorrorSpawnProj {
    pub caster: Entity,
    pub lvl: usize,
    pub lesser: bool,
    pub preferred: Option<Entity>,
    pub dest: Vec2,
    pub ticks_left: u16,
    pub lifetime_ticks: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CosmicHorrorUnit {
    pub unit: Entity,
    pub caster: Entity,
    pub lvl: usize,
    pub lesser: bool,
    pub preferred: Option<Entity>,
    pub attack_speed_bonus: i16,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EldritchGraspState {
    pub caster: Entity,
    pub ally: Entity,
    pub lvl: usize,
    pub elapsed: u16,
    pub total: u16,
    pub think_acc: u16,
    pub ticks_fired: u8,
    pub victims: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EldritchGraspPull {
    pub caster: Entity,
    pub ally: Entity,
    pub victim: Entity,
    pub lvl: usize,
    pub ticks_left: u16,
    pub last_ally_pos: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BexShriekState {
    pub caster: Entity,
    pub lvl: usize,
    pub radial: bool,
    pub facing: Angle,
    pub desired_facing: Angle,
    pub elapsed: u16,
    pub total: u16,
    pub waves_fired: u8,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BexShriekWave {
    pub caster: Entity,
    pub lvl: usize,
    pub radial: bool,
    pub origin: Vec2,
    pub facing: Angle,
    pub dist_traveled: i32,
    pub max_dist: i32,
    pub speed: i32,
    pub start_w: i32,
    pub end_w: i32,
    pub thickness: i32,
    pub vision: i32,
    pub damage: i32,
    pub madness_milli: i32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HowlingMassState {
    pub caster: Entity,
    pub lvl: usize,
    pub transform_ticks: u16,
    pub ticks_left: u16,
    pub chew_acc_ms: u16,
    pub barrier_remaining: Fixed,
    pub shard_damage_acc: Fixed,
    pub shard_release_cd: u16,
    pub vel_x_milli: i32,
    pub vel_y_milli: i32,
    pub move_goal: Option<Vec2>,
    pub last_pos: Vec2,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

impl HowlingMassState {
    /// Soaks `damage` from Bex's Howling Mass all-damage barrier when `kind` is `BEX_HOWLING_MASS`.
    pub(super) fn try_absorb(
        masses: &mut [Self],
        kind: &Mk,
        target: Entity,
        damage: Damage,
    ) -> Option<Damage> {
        if kind.effect_id() != Ef::BEX_HOWLING_MASS {
            return None;
        }
        Some(Self::absorb(masses, target, damage))
    }

    /// Soaks `damage` from Bex's Howling Mass all-damage barrier without removing
    /// `modifier_bex_howling_mass` when the barrier breaks, and accumulates barrier loss for Shard.
    pub(super) fn absorb(masses: &mut [Self], target: Entity, damage: Damage) -> Damage {
        let Some(mass) = masses.iter_mut().find(|m| m.caster == target) else {
            return Damage::ZERO;
        };
        if mass.barrier_remaining <= Fixed::ZERO {
            return Damage::ZERO;
        }
        let soaked = damage.min(Damage::fixed(mass.barrier_remaining));
        let lost = soaked.health();
        mass.barrier_remaining = Fixed {
            raw: mass.barrier_remaining.raw.saturating_sub(lost.raw).max(0),
        };
        mass.shard_damage_acc = Fixed {
            raw: mass.shard_damage_acc.raw.saturating_add(lost.raw),
        };
        soaked
    }
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EngorgeState {
    pub caster: Entity,
    pub lvl: usize,
    pub ticks_left: u16,
    pub victims: Vec<Entity>,
    pub move_dir: Angle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TendrilSpawnProj {
    pub caster: Entity,
    pub from: Vec2,
    pub to: Vec2,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TendrilUnit {
    pub unit: Entity,
    pub caster: Entity,
    pub cd_ticks: u16,
    pub windup_ticks: u16,
    pub windup_aim: Option<Vec2>,
}

/// Match-scoped Bex & Bogg runtime state. Emits zero bytes to `StateHash` when idle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x5E)]
pub struct BexState {
    pub madness: Vec<MadnessRecord>,
    pub horror_globs: Vec<CosmicHorrorGlob>,
    pub horror_spawns: Vec<HorrorSpawnProj>,
    pub horrors: Vec<CosmicHorrorUnit>,
    pub grasps: Vec<EldritchGraspState>,
    pub grasp_pulls: Vec<EldritchGraspPull>,
    pub shrieks: Vec<BexShriekState>,
    pub shriek_waves: Vec<BexShriekWave>,
    pub howling_masses: Vec<HowlingMassState>,
    pub engorges: Vec<EngorgeState>,
    pub tendril_spawns: Vec<TendrilSpawnProj>,
    pub tendrils: Vec<TendrilUnit>,
}

impl BexState {
    pub fn is_idle(&self) -> bool {
        self.madness.is_empty()
            && self.horror_globs.is_empty()
            && self.horror_spawns.is_empty()
            && self.horrors.is_empty()
            && self.grasps.is_empty()
            && self.grasp_pulls.is_empty()
            && self.shrieks.is_empty()
            && self.shriek_waves.is_empty()
            && self.howling_masses.is_empty()
            && self.engorges.is_empty()
            && self.tendril_spawns.is_empty()
            && self.tendrils.is_empty()
    }
}

impl World {
    /// Whether Bex's own kit (cone Shriek, Howling Mass rolling, or Eldritch Grasp pull)
    /// drives `unit`'s movement instead of ordinary walking.
    pub(crate) fn bex_owns_movement(&self, unit: Entity) -> bool {
        self.bex
            .shrieks
            .iter()
            .any(|s| s.caster == unit && !s.radial)
            || self.bex.howling_masses.iter().any(|m| m.caster == unit)
            || self.bex.grasp_pulls.iter().any(|p| p.victim == unit)
            || self.has_effect(unit, Ef::BEX_MADNESS_DEBUFF)
    }

    pub(crate) fn bex_allows_cast_facing(&self, unit: Entity) -> bool {
        self.bex.howling_masses.iter().any(|m| m.caster == unit)
            && !self
                .bex
                .shrieks
                .iter()
                .any(|s| s.caster == unit && !s.radial)
            && !self.has_effect(unit, Ef::BEX_MADNESS_DEBUFF)
    }

    pub(crate) fn is_bex_shrieking(&self, caster: Entity) -> bool {
        self.bex.shrieks.iter().any(|s| s.caster == caster)
    }

    pub(crate) fn is_bex_howling_mass(&self, caster: Entity) -> bool {
        self.bex.howling_masses.iter().any(|m| m.caster == caster)
    }

    pub(crate) fn is_bex_engorging(&self, caster: Entity) -> bool {
        self.bex.engorges.iter().any(|e| e.caster == caster)
    }

    /// Returns `building_damage_multiplier` (25%) for a Cosmic Horror attacking a structure.
    pub(crate) fn bex_horror_building_damage_pct(&self, attacker: Entity) -> i32 {
        let caster = self
            .bex
            .horrors
            .iter()
            .find(|h| h.unit == attacker)
            .map_or(attacker, |h| h.caster);
        self.lv_int(caster, &BEX_COSMIC_HORRORS_V.building_damage_multiplier, 0)
    }

    /// Reads Bex's current Madness stacks on `unit` (0 if none).
    pub(crate) fn bex_madness_stacks(&self, unit: Entity) -> i32 {
        self.bex
            .madness
            .iter()
            .find(|m| m.victim == unit)
            .map_or(0, |m| (m.stacks_milli + 500) / 1000)
    }

    pub(crate) fn bex_effective_targeting(
        &self,
        caster: Entity,
        resolved: bota_core::AbilityDef,
    ) -> bota_core::AbilityDef {
        if resolved.id == Ab::BEX_SHRIEK && self.has_effect(caster, Ef::BEX_HOWLING_MASS) {
            return bota_core::AbilityDef {
                aim: bota_proto::Aim::Own,
                ..resolved
            };
        }
        resolved
    }

    pub(crate) fn bex_refusal(&self, entity: Entity, ability: Ab) -> Option<RejectReason> {
        if ability == Ab::BEX_SHRIEK_STOP && !self.is_bex_shrieking(entity) {
            return Some(RejectReason::NotCastable);
        }
        if ability == Ab::BEX_ENGORGE && !self.is_bex_howling_mass(entity) {
            return Some(RejectReason::NotCastable);
        }
        if ability == Ab::BEX_TENDRIL && !self.has_scepter(entity) {
            return Some(RejectReason::NotCastable);
        }
        None
    }

    /// Adds `amount_milli` (in thousandths of a Madness stack) from `caster` onto `victim`.
    /// Respects hero-only target filter, Bex self-immunity, debuff immunity (BKB), and Break.
    pub(crate) fn apply_bex_madness(
        &mut self,
        caster: Entity,
        victim: Entity,
        amount_milli: i32,
        from_mad_victim: bool,
    ) {
        if amount_milli <= 0
            || !self.alive(victim)
            || self.kind.get(victim) != Some(&UnitKind::Hero)
            || self.wears_illusion(victim)
            || self.is_debuff_immune(victim)
            || self
                .stats
                .get(victim)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        // Carriers of Mouth of Madness (Bex & Bogg) cannot be affected by Madness (Dota 7.42a build 7029).
        if self.has_ability_or_innate(victim, Ab::BEX_MADNESS) {
            return;
        }
        // Break on Bex prevents Madness application from Bex's attacks and abilities.
        if !from_mad_victim && self.broken(caster) {
            return;
        }
        // Illusions of Bex do not apply Madness.
        if !from_mad_victim && self.wears_illusion(caster) {
            return;
        }

        let max_stacks = self.lv_int(caster, &BEX_MADNESS_V.max_madness, 0).max(1);
        let max_milli = max_stacks * 1000;
        let delay_ticks = self
            .lv_ticks(caster, &BEX_MADNESS_V.madness_recovery_delay, 0)
            .max(1) as u16;

        let already_mad = self.has_effect(victim, Ef::BEX_MADNESS_DEBUFF);
        let (new_milli, hit_cap) =
            if let Some(rec) = self.bex.madness.iter_mut().find(|r| r.victim == victim) {
                rec.caster = caster;
                rec.decay_delay_ticks = delay_ticks;
                rec.decay_acc_ms = 0;
                let before = rec.stacks_milli;
                rec.stacks_milli = (rec.stacks_milli + amount_milli).min(max_milli);
                (
                    rec.stacks_milli,
                    !already_mad && before < max_milli && rec.stacks_milli >= max_milli,
                )
            } else {
                if self.bex.madness.len() >= MAX_MADNESS_RECORDS {
                    self.bex.madness.remove(0);
                }
                let capped = amount_milli.min(max_milli);
                self.bex.madness.push(MadnessRecord {
                    victim,
                    caster,
                    stacks_milli: capped,
                    decay_delay_ticks: delay_ticks,
                    decay_acc_ms: 0,
                    mad_attack_cd: 0,
                });
                (capped, !already_mad && capped >= max_milli)
            };

        let display_stacks = (new_milli / 1000).clamp(1, max_stacks) as u16;
        // Keep the tracker modifier alive slightly past `delay_ticks` so `tick_bex_madness` drives
        // smooth decay to 0 without the modifier expiring prematurely on the exact delay tick.
        self.sync_madness_tracker_modifier(
            caster,
            victim,
            display_stacks,
            u32::from(delay_ticks) + 15,
        );

        if hit_cap {
            self.trigger_madness_debuff(caster, victim);
        }
    }

    fn sync_madness_tracker_modifier(
        &mut self,
        caster: Entity,
        victim: Entity,
        stacks: u16,
        duration_ticks: u32,
    ) {
        let mr_bp = {
            let values = self.caster_values(caster);
            let laying = Laying::new(0, &values).with_stacks(stacks);
            Self::effect_stat(Ef::BEX_MADNESS_TRACKER, &laying).magic_resist_bp
        };
        let held = Modifier::new(
            Mk::Stacks {
                effect: Ef::BEX_MADNESS_TRACKER,
                stacks,
                max_stacks: 100,
                per_stack: StatDelta::ZERO,
                dispel: CoreDispel::Strong,
            },
            Some(caster),
            Some(Inflictor::Ability(Ab::BEX_MADNESS)),
            Some(duration_ticks.max(1)),
        )
        .with_extra(ModifierExtra {
            magic_resist_bp: mr_bp.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            ..Default::default()
        });
        self.remove_modifiers_where(victim, RemovalReason::Replaced, |m| {
            m.kind.effect_id() == Ef::BEX_MADNESS_TRACKER
        });
        self.put_modifier(victim, held);
    }

    fn trigger_madness_debuff(&mut self, caster: Entity, victim: Entity) {
        let base_ticks = self
            .lv_ticks(caster, &BEX_MADNESS_V.debuff_duration, 0)
            .max(1);
        let delta = self.laid_stat(Ef::BEX_MADNESS_DEBUFF, caster, 0).delta;
        let kind = Mk::stat_mod(Ef::BEX_MADNESS_DEBUFF, delta, ModFlags::NONE);
        let dur_ticks = self.resisted_ticks_on(victim, Some(caster), kind, base_ticks);
        self.cancel_action(victim);
        if let Some(orders) = self.orders.get_mut(victim) {
            orders.current = UnitOrder::Stand;
            orders.pending = None;
        }
        self.apply_ability_stat_mod(victim, kind, Some(caster), Ab::BEX_MADNESS, Some(dur_ticks));
        self.ensure_stats(victim);
    }

    /// Hook called on every landed attack in `strike.rs`.
    pub(crate) fn on_attack_landed_bex(&mut self, by: Entity, on: Entity) {
        if !self.alive(by) || !self.alive(on) {
            return;
        }
        // 1. Bex's own basic attacks apply Mouth of Madness (`5 + floor(hero_level / 3)`).
        if self.has_ability_or_innate(by, Ab::BEX_MADNESS)
            && !self.wears_illusion(by)
            && self.foes(by, on)
        {
            let mad = self.lv_int(by, &BEX_MADNESS_V.madness_on_hit, 0);
            self.apply_bex_madness(by, on, mad * 1000, false);
        }

        // 2. Cosmic Horror / Lesser Cosmic Horror attacks apply Madness on hit (`4` / `2`).
        if let Some(horror) = self.bex.horrors.iter().find(|h| h.unit == by).copied()
            && self.foes(by, on)
        {
            let mad = if horror.lesser {
                self.lv_int(
                    horror.caster,
                    &BEX_COSMIC_HORRORS_V.horror_lesser_madness_on_hit,
                    horror.lvl,
                )
            } else {
                self.lv_int(
                    horror.caster,
                    &BEX_COSMIC_HORRORS_V.madness_on_hit,
                    horror.lvl,
                )
            };
            self.apply_bex_madness(horror.caster, on, mad * 1000, false);
        }

        // 3. Mad victim's forced attack deals bonus magic damage (`20 + 8 * bex_level`)
        //    and applies `victim_madness_on_hit` (10) to attacked allied heroes.
        if self.has_effect(by, Ef::BEX_MADNESS_DEBUFF)
            && let Some(rec) = self.bex.madness.iter().find(|m| m.victim == by).copied()
        {
            let bonus_magic = self.lv_int(rec.caster, &BEX_MADNESS_V.bonus_magic_damage, 0);
            if bonus_magic > 0 && !self.is_debuff_immune(on) {
                let amp = self.outgoing_spell_amp_bp(Some(rec.caster), Dk::Magical);
                self.push_spell_hit(
                    Some(rec.caster),
                    Ab::BEX_MADNESS,
                    on,
                    bonus_magic,
                    Dk::Magical,
                    amp,
                );
            }
            if on != by && !self.foes(by, on) {
                let spread = self.lv_int(rec.caster, &BEX_MADNESS_V.victim_madness_on_hit, 0);
                self.apply_bex_madness(rec.caster, on, spread * 1000, true);
            }
        }
    }

    /// Hook called after damage lands: Ability Draft non-Bex spell damage from Bex applies Madness.
    pub(crate) fn on_damage_bex(&mut self, felt: &[Landed]) {
        if !self.drafted_kits.enabled {
            return;
        }
        for blow in felt {
            if !blow.spell || blow.amount <= 0 || blow.removal || blow.reflected {
                continue;
            }
            let Some(caster) = blow.source else {
                continue;
            };
            if !self.has_ability_or_innate(caster, Ab::BEX_MADNESS)
                || !self.foes(caster, blow.target)
            {
                continue;
            }
            let is_bex_ability = matches!(
                blow.inflictor,
                Some(Inflictor::Ability(
                    Ab::BEX_COSMIC_HORRORS
                        | Ab::BEX_ELDRITCH_GRASP
                        | Ab::BEX_SHRIEK
                        | Ab::BEX_HOWLING_MASS
                        | Ab::BEX_ENGORGE
                        | Ab::BEX_MADNESS
                        | Ab::BEX_TENDRIL
                        | Ab::BEX_TENDRIL_STRIKE
                ))
            );
            if !is_bex_ability {
                let mad = self.lv_int(caster, &BEX_MADNESS_V.ability_draft_spell_damage_madness, 0);
                self.apply_bex_madness(caster, blow.target, mad * 1000, false);
            }
        }
    }

    // -------------------------------------------------------------------------
    // Q — Cosmic Horrors (`bex_cosmic_horrors`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_cosmic_horrors(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((from, raw_to, _)) =
            self.validate_point_cast(caster, Ab::BEX_COSMIC_HORRORS, target, None)
        else {
            return false;
        };
        let min_range = self.lv_int(caster, &BEX_COSMIC_HORRORS_V.min_range, lvl);
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let to = if from.within(raw_to, rules::units(min_range)) {
            let dir = if raw_to == from {
                fallback
            } else {
                facing_towards(from, raw_to)
            };
            clamp_to_map(point_ahead(from, dir, rules::units(min_range)))
        } else {
            raw_to
        };
        let total = self
            .lv_ticks(caster, &BEX_COSMIC_HORRORS_V.projectile_travel_time, lvl)
            .max(1) as u16;
        let vision_radius = self.lv_int(caster, &BEX_COSMIC_HORRORS_V.projectile_vision, lvl);
        if self.bex.horror_globs.len() >= MAX_HORROR_GLOBS {
            self.bex.horror_globs.remove(0);
        }
        self.bex.horror_globs.push(CosmicHorrorGlob {
            caster,
            lvl,
            from,
            to,
            elapsed: 0,
            total,
            vision_radius,
        });
        true
    }

    fn detonate_cosmic_horror_glob(&mut self, glob: CosmicHorrorGlob) {
        let Some(side) = self.team.get(glob.caster).copied() else {
            return;
        };
        let radius = self.widened_of(
            glob.caster,
            self.lv_int(glob.caster, &BEX_COSMIC_HORRORS_V.impact_radius, glob.lvl),
        );
        let dmg = self.lv_int(glob.caster, &BEX_COSMIC_HORRORS_V.impact_damage, glob.lvl);
        let mad = self.lv_int(glob.caster, &BEX_COSMIC_HORRORS_V.impact_madness, glob.lvl);
        let root_base = self
            .lv_ticks(glob.caster, &BEX_COSMIC_HORRORS_V.root_duration, glob.lvl)
            .max(1);
        let per_enemy = self
            .lv_int(
                glob.caster,
                &BEX_COSMIC_HORRORS_V.horrors_per_hero,
                glob.lvl,
            )
            .max(1);
        let overshoot = self.lv_int(
            glob.caster,
            &BEX_COSMIC_HORRORS_V.horror_overshoot_range,
            glob.lvl,
        );
        let lifetime = self
            .lv_ticks(glob.caster, &BEX_COSMIC_HORRORS_V.horror_lifetime, glob.lvl)
            .max(1) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(glob.caster), Dk::Magical);

        // Include BKB'd enemies for spawning Cosmic Horrors (live Dota 7029 verified:
        // debuff-immune enemies still spawn a Cosmic Horror even though root & madness are blocked).
        let victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.valid_spell_hit_enemy(side, u, true)
                    && self.pos(u).is_some_and(|p| p.within(glob.to, radius))
            })
            .collect();

        let travel_dir = if glob.to == glob.from {
            Angle::default()
        } else {
            facing_towards(glob.from, glob.to)
        };

        for victim in victims {
            if dmg > 0 {
                self.push_spell_hit(
                    Some(glob.caster),
                    Ab::BEX_COSMIC_HORRORS,
                    victim,
                    dmg,
                    Dk::Magical,
                    amp,
                );
            }
            self.apply_bex_madness(glob.caster, victim, mad * 1000, false);
            let root_kind = Mk::stat_mod(
                Ef::BEX_COSMIC_HORRORS_ROOTED,
                StatDelta::ZERO,
                ModFlags::NONE,
            );
            let root_ticks =
                self.resisted_ticks_on(victim, Some(glob.caster), root_kind, root_base);
            self.apply_ability_stat_mod(
                victim,
                root_kind,
                Some(glob.caster),
                Ab::BEX_COSMIC_HORRORS,
                Some(root_ticks),
            );
            let vpos = self.pos(victim).unwrap_or(glob.to);
            for ord in 0..per_enemy {
                let dest = clamp_to_map(point_ahead(vpos, travel_dir, rules::units(overshoot)));
                let delay = self.sample_secondary_horror_delay(glob.caster, glob.lvl, ord as u16);
                self.queue_horror_spawn(HorrorSpawnProj {
                    caster: glob.caster,
                    lvl: glob.lvl,
                    lesser: false,
                    preferred: Some(victim),
                    dest,
                    ticks_left: delay,
                    lifetime_ticks: lifetime,
                });
            }
        }
    }

    fn sample_secondary_horror_delay(&self, caster: Entity, lvl: usize, ordinal: u16) -> u16 {
        let min_t = self
            .lv_ticks(
                caster,
                &BEX_COSMIC_HORRORS_V.secondary_projectile_time_min,
                lvl,
            )
            .max(1);
        let max_t = self
            .lv_ticks(
                caster,
                &BEX_COSMIC_HORRORS_V.secondary_projectile_time_max,
                lvl,
            )
            .max(min_t);
        if max_t == min_t {
            return min_t as u16;
        }
        let span = max_t - min_t + 1;
        let mut stream = self
            .rng
            .for_spell_choice(wire_id(caster), self.tick, ordinal);
        (stream.below(span) + min_t) as u16
    }

    fn queue_horror_spawn(&mut self, proj: HorrorSpawnProj) {
        if self.bex.horror_spawns.len() >= MAX_HORROR_SPAWNS {
            self.bex.horror_spawns.remove(0);
        }
        self.bex.horror_spawns.push(proj);
    }

    fn spawn_cosmic_horror(&mut self, proj: HorrorSpawnProj) {
        if !self.entities.contains(proj.caster) {
            return;
        }
        let def = if proj.lesser {
            &BEX_COSMIC_HORROR_LESSER_UNIT
        } else {
            &BEX_COSMIC_HORROR_UNIT
        };
        let mut target_hp = self
            .lv_int(proj.caster, &BEX_COSMIC_HORRORS_V.horror_health, proj.lvl)
            .max(1);
        let mut target_dmg_min = self.lv_int(
            proj.caster,
            &BEX_COSMIC_HORRORS_V.horror_damage_min,
            proj.lvl,
        );
        let _target_dmg_max = self.lv_int(
            proj.caster,
            &BEX_COSMIC_HORRORS_V.horror_damage_max,
            proj.lvl,
        );
        let target_ms = self.lv_int(proj.caster, &BEX_COSMIC_HORRORS_V.horror_speed, proj.lvl);
        let target_as = self.lv_int(
            proj.caster,
            &BEX_COSMIC_HORRORS_V.horror_attack_speed,
            proj.lvl,
        );
        let _gold_min = self.lv_int(
            proj.caster,
            &BEX_COSMIC_HORRORS_V.horror_gold_bounty_min,
            proj.lvl,
        );
        let _gold_max = self.lv_int(
            proj.caster,
            &BEX_COSMIC_HORRORS_V.horror_gold_bounty_max,
            proj.lvl,
        );
        let _xp = self.lv_int(
            proj.caster,
            &BEX_COSMIC_HORRORS_V.horror_xp_bounty,
            proj.lvl,
        );

        if proj.lesser {
            let hp_pct = self
                .lv_int(
                    proj.caster,
                    &BEX_COSMIC_HORRORS_V.horror_lesser_health_percent,
                    proj.lvl,
                )
                .max(1);
            let dmg_pct = self
                .lv_int(
                    proj.caster,
                    &BEX_COSMIC_HORRORS_V.horror_lesser_damage_percent,
                    proj.lvl,
                )
                .max(1);
            let _bounty_pct = self.lv_int(
                proj.caster,
                &BEX_COSMIC_HORRORS_V.horror_lesser_bounty_percent,
                proj.lvl,
            );
            target_hp = (target_hp * hp_pct / 100).max(1);
            target_dmg_min = (target_dmg_min * dmg_pct / 100).max(1);
        }

        let side = self.team.get(proj.caster).copied().unwrap_or(Team::Radiant);
        let spot = self
            .resolve_landing_as(crate::game::LandingBody::of_def(def, side), proj.dest)
            .at;
        let unit = self.spawn_timed_summon(
            proj.caster,
            Ab::BEX_COSMIC_HORRORS,
            def,
            spot,
            u32::from(proj.lifetime_ticks.max(1)),
            None,
            MAX_HORRORS,
        );
        self.stat_bonus.insert(
            unit,
            StatBonus {
                max_hp: target_hp - def.max_hp,
                damage: target_dmg_min - def.damage,
                move_speed: Some(target_ms),
                armor: 0,
            },
        );
        let behavior_delta = self
            .laid_stat(Ef::BEX_COSMIC_HORROR_BEHAVIOR, proj.caster, proj.lvl)
            .delta;
        let behavior = Modifier::new(
            Mk::stat_mod(
                Ef::BEX_COSMIC_HORROR_BEHAVIOR,
                behavior_delta,
                ModFlags::NONE,
            ),
            Some(proj.caster),
            Some(Inflictor::Ability(Ab::BEX_COSMIC_HORRORS)),
            None,
        );
        self.put_modifier(unit, behavior);
        if self.bex.horrors.len() >= MAX_HORRORS {
            self.bex.horrors.remove(0);
        }
        self.bex.horrors.push(CosmicHorrorUnit {
            unit,
            caster: proj.caster,
            lvl: proj.lvl,
            lesser: proj.lesser,
            preferred: proj.preferred,
            attack_speed_bonus: target_as as i16,
        });
        self.ensure_stats(unit);
        self.fill_pools(unit);
    }

    /// Called on `TeardownReason::Death`: handles Shard splitting of killed Cosmic Horrors into
    /// two Lesser Cosmic Horrors inheriting remaining lifetime.
    pub(crate) fn on_death_bex(&mut self, fallen: Entity) {
        let Some(horror) = self.bex.horrors.iter().find(|h| h.unit == fallen).copied() else {
            return;
        };
        if horror.lesser {
            return;
        }
        let split_count = self.lv_int(
            horror.caster,
            &BEX_COSMIC_HORRORS_V.horror_split_on_death,
            horror.lvl,
        );
        if split_count <= 0 {
            return;
        }
        // Inherit remaining `ModifierKind::TimedLife` (`modifier_kill`) lifetime from parent horror.
        let remaining_ticks = self
            .timed_life(fallen)
            .and_then(|m| m.ticks_left)
            .unwrap_or(1)
            .max(1) as u16;
        let origin = self.pos(fallen).unwrap_or(Vec2::ZERO);
        let min_r = self.lv_int(
            horror.caster,
            &BEX_COSMIC_HORRORS_V.horror_split_range_min,
            horror.lvl,
        );
        let max_r = self
            .lv_int(
                horror.caster,
                &BEX_COSMIC_HORRORS_V.horror_split_range_max,
                horror.lvl,
            )
            .max(min_r);
        let num_lessers = (split_count * 2).min(4);
        let mut stream = self.rng.for_spell_choice(wire_id(fallen), self.tick, 0);
        for i in 0..num_lessers {
            let span = (max_r - min_r + 1).max(1) as u32;
            let dist = min_r + stream.below(span) as i32;
            let deg = ((i * 180) + stream.below(90) as i32) % 360;
            let angle = angle_from_degrees(deg);
            let dest = clamp_to_map(point_ahead(origin, angle, rules::units(dist)));
            let delay =
                self.sample_secondary_horror_delay(horror.caster, horror.lvl, 16 + i as u16);
            self.queue_horror_spawn(HorrorSpawnProj {
                caster: horror.caster,
                lvl: horror.lvl,
                lesser: true,
                preferred: horror.preferred,
                dest,
                ticks_left: delay,
                lifetime_ticks: remaining_ticks,
            });
        }
    }

    // -------------------------------------------------------------------------
    // W — Eldritch Grasp (`bex_eldritch_grasp`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_eldritch_grasp(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(ally) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        if !self.alive(caster) || self.foes(caster, ally) {
            return false;
        }
        let Some(ally_pos) = self.pos(ally) else {
            return false;
        };
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let total = self
            .lv_ticks(caster, &BEX_ELDRITCH_GRASP_V.duration, lvl)
            .max(1) as u16;
        let tentacle_range = self.widened_of(
            caster,
            self.lv_int(caster, &BEX_ELDRITCH_GRASP_V.tentacle_range, lvl),
        );
        // Apply ally anchor buff (undispellable, fixed duration).
        self.apply_ability_stat_mod(
            ally,
            Mk::stat_mod(Ef::BEX_ELDRITCH_GRASP, StatDelta::ZERO, ModFlags::NONE),
            Some(caster),
            Ab::BEX_ELDRITCH_GRASP,
            Some(u32::from(total)),
        );

        let latch_delta = self
            .laid_stat(Ef::BEX_ELDRITCH_GRASP_LATCH, caster, lvl)
            .delta;
        let latch_dur = u32::from(total) + 6; // +0.2s buffer matching Dota 7029 `dur=3.20`
        let mut victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.valid_spell_hit_enemy(side, u, false)
                    && self
                        .pos(u)
                        .is_some_and(|p| p.within(ally_pos, tentacle_range))
            })
            .take(MAX_GRASP_VICTIMS)
            .collect();
        for &v in &victims {
            self.apply_ability_stat_mod(
                v,
                Mk::stat_mod(Ef::BEX_ELDRITCH_GRASP_LATCH, latch_delta, ModFlags::NONE),
                Some(caster),
                Ab::BEX_ELDRITCH_GRASP,
                Some(latch_dur),
            );
        }

        // Replace existing grasp on the same ally cleanly.
        self.bex.grasps.retain(|g| g.ally != ally);
        if self.bex.grasps.len() >= MAX_GRASPS {
            self.bex.grasps.remove(0);
        }
        victims.sort_unstable();
        self.bex.grasps.push(EldritchGraspState {
            caster,
            ally,
            lvl,
            elapsed: 0,
            total,
            think_acc: 0,
            ticks_fired: 0,
            victims,
        });
        true
    }

    // -------------------------------------------------------------------------
    // E — Shriek of Shuggoth (`bex_shriek` & `bex_shriek_stop`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_shriek(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let radial = self.is_bex_howling_mass(caster);
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let current_facing = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let facing = if radial {
            current_facing
        } else {
            match target {
                Target::Pos(spot) if spot != from => facing_towards(from, spot),
                Target::Unit(id) => self
                    .of_wire(id)
                    .and_then(|u| self.pos(u))
                    .filter(|&p| p != from)
                    .map_or(current_facing, |p| facing_towards(from, p)),
                _ => current_facing,
            }
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = facing;
        }

        // End any prior Shriek on this caster cleanly.
        self.end_bex_shriek(caster);

        let total = self
            .lv_ticks(caster, &BEX_SHRIEK_V.ability_duration, lvl)
            .max(1) as u16;
        let effect = if radial {
            Ef::BEX_SHRIEK_RADIAL
        } else {
            Ef::BEX_SHRIEK
        };
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(effect, StatDelta::ZERO, ModFlags::NONE),
            Some(caster),
            Ab::BEX_SHRIEK,
            Some(u32::from(total)),
        );
        if self.bex.shrieks.len() >= MAX_SHRIEKS {
            self.bex.shrieks.remove(0);
        }
        self.bex.shrieks.push(BexShriekState {
            caster,
            lvl,
            radial,
            facing,
            desired_facing: facing,
            elapsed: 0,
            total,
            waves_fired: 0,
            swapped: false,
            cd_end_tick: 0,
        });
        true
    }

    pub(crate) fn cast_bex_shriek_stop(&mut self, caster: Entity) -> bool {
        if !self.is_bex_shrieking(caster) {
            return false;
        }
        // Remove the shriek buff immediately; `tick_bex_shrieks` runs after `cast_settle` in the
        // same tick and swaps `BEX_SHRIEK_STOP -> BEX_SHRIEK` restoring `BEX_SHRIEK`'s cooldown
        // without `cast_settle` overwriting it with `BEX_SHRIEK_STOP`'s 0.5s cooldown.
        self.remove_modifiers_where(caster, RemovalReason::Expired, |m| {
            matches!(m.kind.effect_id(), Ef::BEX_SHRIEK | Ef::BEX_SHRIEK_RADIAL)
        });
        true
    }

    pub(crate) fn end_bex_shriek(&mut self, caster: Entity) {
        let mut removed = Vec::new();
        self.bex.shrieks.retain(|s| {
            if s.caster == caster {
                removed.push(*s);
                false
            } else {
                true
            }
        });
        for s in removed {
            self.remove_modifiers_where(caster, RemovalReason::Expired, |m| {
                matches!(m.kind.effect_id(), Ef::BEX_SHRIEK | Ef::BEX_SHRIEK_RADIAL)
            });
            if s.swapped {
                self.swap_ability_slot_out(
                    caster,
                    Ab::BEX_SHRIEK_STOP,
                    Ab::BEX_SHRIEK,
                    s.cd_end_tick,
                );
            }
        }
    }

    // -------------------------------------------------------------------------
    // R — The Howling Mass (`bex_howling_mass`) & Engorge (`bex_engorge`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_howling_mass(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        // End any prior Howling Mass first.
        if self.is_bex_howling_mass(caster) {
            self.end_bex_howling_mass(caster);
        }

        let transform_ticks = self
            .lv_ticks(caster, &BEX_HOWLING_MASS_V.transform_duration, lvl)
            .max(1) as u16;
        let dur_ticks = self
            .lv_ticks(caster, &BEX_HOWLING_MASS_V.duration, lvl)
            .max(1) as u16;
        let total_ticks = dur_ticks.saturating_add(transform_ticks);
        let shield_base = self.lv_int(caster, &BEX_HOWLING_MASS_V.shield_base, lvl);
        let stat = self.laid_stat(Ef::BEX_HOWLING_MASS, caster, lvl);

        // Apply transform modifier (0.5s) and main Howling Mass modifier (duration + 0.5s).
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::BEX_HOWLING_MASS_TRANSFORM,
                StatDelta::ZERO,
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::BEX_HOWLING_MASS,
            Some(u32::from(transform_ticks)),
        );
        let mass_mod = Modifier::new(
            Mk::stat_mod(Ef::BEX_HOWLING_MASS, stat.delta, ModFlags::NONE),
            Some(caster),
            Some(Inflictor::Ability(Ab::BEX_HOWLING_MASS)),
            Some(u32::from(total_ticks)),
        )
        .with_extra(ModifierExtra {
            slow_resist_bp: i16::try_from(stat.slow_resist_bp).unwrap_or(0),
            barrier_maximum: shield_base,
            ..Default::default()
        });
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |m| {
            m.kind.effect_id() == Ef::BEX_HOWLING_MASS
        });
        self.put_modifier(caster, mass_mod);

        if self.lv_int(caster, &BEX_HOWLING_MASS_V.horror_release_threshold, lvl) > 0 {
            self.apply_ability_stat_mod(
                caster,
                Mk::stat_mod(
                    Ef::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER,
                    StatDelta::ZERO,
                    ModFlags::NONE,
                ),
                Some(caster),
                Ab::BEX_HOWLING_MASS,
                Some(u32::from(total_ticks)),
            );
        }

        if self.bex.howling_masses.len() >= MAX_HOWLING_MASSES {
            self.bex.howling_masses.remove(0);
        }
        self.bex.howling_masses.push(HowlingMassState {
            caster,
            lvl,
            transform_ticks,
            ticks_left: total_ticks,
            chew_acc_ms: 0,
            barrier_remaining: Fixed::from_int(shield_base),
            shard_damage_acc: Fixed::ZERO,
            shard_release_cd: 0,
            vel_x_milli: 0,
            vel_y_milli: 0,
            move_goal: None,
            last_pos: pos,
            swapped: false,
            cd_end_tick: 0,
        });
        true
    }

    pub(crate) fn end_bex_howling_mass(&mut self, caster: Entity) {
        // Eject any Engorged victims first!
        self.disgorge_bex_engorge(caster);

        let mut removed = Vec::new();
        self.bex.howling_masses.retain(|m| {
            if m.caster == caster {
                removed.push(*m);
                false
            } else {
                true
            }
        });
        for m in removed {
            self.remove_modifiers_where(caster, RemovalReason::Expired, |h| {
                matches!(
                    h.kind.effect_id(),
                    Ef::BEX_HOWLING_MASS
                        | Ef::BEX_HOWLING_MASS_TRANSFORM
                        | Ef::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER
                )
            });
            if m.swapped {
                self.swap_ability_slot_out(
                    caster,
                    Ab::BEX_ENGORGE,
                    Ab::BEX_HOWLING_MASS,
                    m.cd_end_tick,
                );
            }
            self.ensure_stats(caster);
            if !self.pathing_flight(caster) {
                let r = self.lv_aoe(caster, &BEX_HOWLING_MASS_V.tree_destroy_radius, m.lvl);
                self.settle_free_pathing_end(caster, Some(r));
            }
        }
    }

    pub(crate) fn cast_bex_engorge(&mut self, caster: Entity) -> bool {
        let Some(lvl) = self
            .bex
            .howling_masses
            .iter()
            .find(|m| m.caster == caster)
            .map(|m| m.lvl)
        else {
            return false;
        };
        if !self.alive(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let radius = self.widened_of(caster, self.lv_int(caster, &BEX_ENGORGE_V.radius, lvl));
        let engorge_ticks = self
            .lv_ticks(caster, &BEX_ENGORGE_V.engorge_duration, lvl)
            .max(1) as u16;
        let shield_per_hero = self.lv_int(caster, &BEX_ENGORGE_V.shield_per_hero, lvl);
        let _kb_reduction = self.lv_int(caster, &BEX_ENGORGE_V.knockback_reduction, lvl);

        // Swallow all non-BKB enemy heroes and basic creeps in radius.
        let victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.valid_spell_hit_enemy(side, u, false)
                    && !self.is_debuff_immune(u)
                    && self.pos(u).is_some_and(|p| p.within(pos, radius))
            })
            .take(MAX_ENGORGE_VICTIMS)
            .collect();

        let hero_count = victims
            .iter()
            .filter(|&&v| self.kind.get(v) == Some(&UnitKind::Hero) && !self.wears_illusion(v))
            .count() as i32;

        // Extend Howling Mass duration by `engorge_duration` (verified in live Dota 7029)
        // and add L20L talent barrier per swallowed enemy hero.
        let bonus_barrier = shield_per_hero * hero_count;
        if let Some(mass) = self
            .bex
            .howling_masses
            .iter_mut()
            .find(|m| m.caster == caster)
        {
            mass.ticks_left = mass.ticks_left.saturating_add(engorge_ticks);
            if bonus_barrier > 0 {
                mass.barrier_remaining += Fixed::from_int(bonus_barrier);
            }
        }
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for held in &mut mods.0 {
                if matches!(
                    held.kind.effect_id(),
                    Ef::BEX_HOWLING_MASS | Ef::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER
                ) && let Some(left) = held.ticks_left.as_mut()
                {
                    *left = left.saturating_add(u32::from(engorge_ticks));
                    held.ticks_total = held
                        .ticks_total
                        .map(|total| total.saturating_add(u32::from(engorge_ticks)));
                }
            }
        }

        // Apply `modifier_bex_engorge` on Bex and `modifier_bex_engorge_victim` on each victim.
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(Ef::BEX_ENGORGE, StatDelta::ZERO, ModFlags::NONE),
            Some(caster),
            Ab::BEX_ENGORGE,
            Some(u32::from(engorge_ticks)),
        );
        for &v in &victims {
            self.cancel_action(v);
            self.apply_ability_stat_mod(
                v,
                Mk::stat_mod(Ef::BEX_ENGORGE_VICTIM, StatDelta::ZERO, ModFlags::NONE),
                Some(caster),
                Ab::BEX_ENGORGE,
                None,
            );
            self.place_unit(v, pos, RelocationCause::Forced);
        }

        let move_dir = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        if self.bex.engorges.len() >= MAX_ENGORGES {
            self.bex.engorges.remove(0);
        }
        self.bex.engorges.push(EngorgeState {
            caster,
            lvl,
            ticks_left: engorge_ticks,
            victims,
            move_dir,
        });
        true
    }

    fn disgorge_bex_engorge(&mut self, caster: Entity) {
        self.disgorge_bex_engorge_at(caster, None, false);
    }

    fn disgorge_bex_engorge_at(
        &mut self,
        caster: Entity,
        origin_override: Option<Vec2>,
        keep_caster_mod: bool,
    ) {
        let mut active = Vec::new();
        self.bex.engorges.retain(|e| {
            if e.caster == caster {
                active.push(e.clone());
                false
            } else {
                true
            }
        });
        if active.is_empty() {
            return;
        }
        if !keep_caster_mod {
            self.remove_modifiers_where(caster, RemovalReason::Expired, |m| {
                m.kind.effect_id() == Ef::BEX_ENGORGE
            });
        }
        let origin = origin_override
            .or_else(|| self.pos(caster))
            .unwrap_or(Vec2::ZERO);
        for eng in active {
            let dmg = self.lv_int(caster, &BEX_ENGORGE_V.engorge_damage, eng.lvl);
            let mad = self.lv_int(caster, &BEX_ENGORGE_V.engorge_madness, eng.lvl);
            let kb_dur = self
                .lv_ticks(caster, &BEX_ENGORGE_V.knockback_enemy_duration, eng.lvl)
                .max(1);
            let kb_dist = self.lv_int(caster, &BEX_ENGORGE_V.knockback_enemy_distance, eng.lvl);
            let _kb_height = self.lv_int(caster, &BEX_ENGORGE_V.knockback_enemy_height, eng.lvl);
            let angle_var = self.lv_int(
                caster,
                &BEX_ENGORGE_V.knockback_enemy_angle_variance,
                eng.lvl,
            );
            let mag_var_milli = self
                .lv(caster, &BEX_ENGORGE_V.knockback_magnitude_variance, eng.lvl)
                .0;
            let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

            let mut stream = self.rng.for_spell_choice(wire_id(caster), self.tick, 32);
            for victim in eng.victims {
                self.remove_modifiers_where(victim, RemovalReason::Expired, |m| {
                    m.kind.effect_id() == Ef::BEX_ENGORGE_VICTIM
                });
                if !self.alive(victim) {
                    continue;
                }
                self.ensure_stats(victim);
                // Place victim at Bex's origin before knockback.
                self.place_unit(victim, origin, RelocationCause::Forced);
                // Cone angle & magnitude variance around Bex's facing direction.
                let deg_off = if angle_var > 0 {
                    let span = (angle_var * 2 + 1) as u32;
                    stream.below(span) as i32 - angle_var
                } else {
                    0
                };
                let dir = Angle {
                    brads: eng
                        .move_dir
                        .brads
                        .wrapping_add(angle_from_degrees(deg_off).brads),
                };
                let dist = if mag_var_milli > 0 {
                    let pct =
                        1000 - mag_var_milli / 2 + stream.below(mag_var_milli.max(1) as u32) as i32;
                    (i64::from(kb_dist) * i64::from(pct) / 1000).max(50) as i32
                } else {
                    kb_dist
                };
                let kb_kind = Mk::stat_mod(
                    Ef::BEX_HOWLING_MASS_EJECTION_KNOCKBACK,
                    StatDelta::ZERO,
                    ModFlags::NONE,
                );
                let kb_resisted = self.resisted_ticks_on(victim, Some(caster), kb_kind, kb_dur);
                self.apply_ability_stat_mod(
                    victim,
                    kb_kind,
                    Some(caster),
                    Ab::BEX_ENGORGE,
                    Some(kb_resisted),
                );
                let aim = clamp_to_map(point_ahead(origin, dir, rules::units(dist)));
                let speed = rules::units(
                    (i64::from(dist) * i64::from(rules::TICKS_PER_SECOND)
                        / i64::from(kb_resisted.max(1)))
                    .max(1) as i32,
                );
                let mut push = self.push_from(
                    caster,
                    Inflictor::Ability(Ab::BEX_ENGORGE),
                    [origin, aim],
                    speed,
                );
                push.kind = PushKind::Displace;
                self.start_forced_motion(victim, push);

                if !self.is_debuff_immune(victim) {
                    if dmg > 0 {
                        self.push_spell_hit(
                            Some(caster),
                            Ab::BEX_ENGORGE,
                            victim,
                            dmg,
                            Dk::Magical,
                            amp,
                        );
                    }
                    self.apply_bex_madness(caster, victim, mad * 1000, false);
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // D (Scepter) — Tendril from Beyond (`bex_tendril` & `bex_tendril_strike`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_tendril(&mut self, caster: Entity, target: Target) -> bool {
        if !self.has_scepter(caster) {
            return false;
        }
        let Some((from, to, _)) = self.validate_point_cast(caster, Ab::BEX_TENDRIL, target, None)
        else {
            return false;
        };
        let speed = self
            .lv_int(caster, &BEX_TENDRIL_V.spawn_projectile_speed, 0)
            .max(1);
        let dist_units =
            (isqrt64((to - from).length_squared()) / i64::from(Fixed::from_int(1).raw)) as i32;
        let ticks =
            ((i64::from(dist_units) * i64::from(rules::TICKS_PER_SECOND) + i64::from(speed) - 1)
                / i64::from(speed))
            .max(1) as u16;
        if self.bex.tendril_spawns.len() >= MAX_TENDRIL_SPAWNS {
            self.bex.tendril_spawns.remove(0);
        }
        self.bex.tendril_spawns.push(TendrilSpawnProj {
            caster,
            from,
            to,
            ticks_left: ticks,
        });
        true
    }

    pub(crate) fn cast_bex_tendril_strike(&mut self, caster: Entity, target: Target) -> bool {
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let aim = match target {
            Target::Pos(p) => p,
            Target::Unit(id) => self.of_wire(id).and_then(|u| self.pos(u)).unwrap_or(origin),
            Target::Vector { start, .. } | Target::VectorUnit { end: start, .. } => start,
            Target::None => origin,
        };
        let owner = self
            .bex
            .tendrils
            .iter()
            .find(|t| t.unit == caster)
            .map_or(caster, |t| t.caster);
        self.execute_tendril_strike(caster, owner, aim);
        true
    }

    fn spawn_tendril(&mut self, proj: TendrilSpawnProj) {
        if !self.entities.contains(proj.caster) {
            return;
        }
        let duration_ticks = self
            .lv_ticks(proj.caster, &BEX_TENDRIL_V.ability_duration, 0)
            .max(1);
        let hp = self
            .lv_int(proj.caster, &BEX_TENDRIL_V.tentacle_health, 0)
            .max(1);
        let _hits_tooltip = self.lv_int(proj.caster, &BEX_TENDRIL_V.hits_to_destroy_tooltip, 0);
        let init_cd = self
            .lv_ticks(proj.caster, &BEX_TENDRIL_V.initial_cooldown, 0)
            .max(1) as u16;

        let side = self.team.get(proj.caster).copied().unwrap_or(Team::Radiant);
        let spot = self
            .resolve_landing_as(
                crate::game::LandingBody::of_def(&BEX_TENDRIL_UNIT, side),
                proj.to,
            )
            .at;
        let unit = self.spawn_timed_summon(
            proj.caster,
            Ab::BEX_TENDRIL,
            &BEX_TENDRIL_UNIT,
            spot,
            duration_ticks,
            None,
            MAX_TENDRILS,
        );
        if hp != BEX_TENDRIL_UNIT.max_hp {
            self.stat_bonus.insert(
                unit,
                StatBonus {
                    max_hp: hp - BEX_TENDRIL_UNIT.max_hp,
                    ..Default::default()
                },
            );
        }
        self.apply_ability_stat_mod(
            unit,
            Mk::stat_mod(Ef::BEX_TENDRIL_BEHAVIOR, StatDelta::ZERO, ModFlags::NONE),
            Some(proj.caster),
            Ab::BEX_TENDRIL,
            None,
        );
        self.ensure_stats(unit);
        self.fill_pools(unit);

        if self.bex.tendrils.len() >= MAX_TENDRILS {
            self.bex.tendrils.remove(0);
        }
        self.bex.tendrils.push(TendrilUnit {
            unit,
            caster: proj.caster,
            cd_ticks: init_cd,
            windup_ticks: 0,
            windup_aim: None,
        });
    }

    fn execute_tendril_strike(&mut self, tendril: Entity, owner: Entity, aim: Vec2) {
        let Some(origin) = self.pos(tendril) else {
            return;
        };
        let Some(side) = self.team.get(tendril).copied() else {
            return;
        };
        let range = self.lv_int(owner, &BEX_TENDRIL_STRIKE_V.strike_cast_range, 0);
        let radius = self.widened_of(
            owner,
            self.lv_int(owner, &BEX_TENDRIL_STRIKE_V.strike_radius, 0),
        );
        let dmg = self.lv_int(owner, &BEX_TENDRIL_V.damage, 0);
        let mad = self.lv_int(owner, &BEX_TENDRIL_V.madness_on_hit, 0);
        let slow_base = self.lv_ticks(owner, &BEX_TENDRIL_V.slow_duration, 0).max(1);
        let slow_delta = self.laid_stat(Ef::BEX_TENDRIL_SLOW, owner, 0).delta;
        let amp = self.outgoing_spell_amp_bp(Some(owner), Dk::Magical);

        let dir = if aim == origin {
            self.transform
                .get(tendril)
                .map_or(Angle::default(), |t| t.facing)
        } else {
            facing_towards(origin, aim)
        };
        if let Some(t) = self.transform.get_mut(tendril) {
            t.facing = dir;
        }
        let end = clamp_to_map(point_ahead(origin, dir, rules::units(range)));
        let r_raw = i64::from(radius.raw);

        let victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                if !self.valid_spell_hit_enemy(side, u, false) {
                    return false;
                }
                let Some(pos) = self.pos(u) else {
                    return false;
                };
                let hull = i64::from(self.hull.get(u).map_or(0, |h| h.bound.raw));
                let pad = r_raw + hull;
                bota_core::segment_distance_squared(pos, origin, end) <= pad * pad
            })
            .collect();

        for victim in victims {
            if dmg > 0 {
                // Dota 7.42a build 7029 attributes Tendril Strike damage to `bex_tendril`.
                self.push_spell_hit(Some(owner), Ab::BEX_TENDRIL, victim, dmg, Dk::Magical, amp);
            }
            self.apply_bex_madness(owner, victim, mad * 1000, false);
            let slow_kind = Mk::stat_mod(Ef::BEX_TENDRIL_SLOW, slow_delta, ModFlags::NONE);
            let slow_ticks = self.resisted_ticks_on(victim, Some(owner), slow_kind, slow_base);
            self.apply_ability_stat_mod(
                victim,
                slow_kind,
                Some(owner),
                Ab::BEX_TENDRIL_STRIKE,
                Some(slow_ticks),
            );
        }
    }

    // -------------------------------------------------------------------------
    // Per-tick master driver
    // -------------------------------------------------------------------------

    pub(crate) fn tick_bex(&mut self) {
        self.tick_bex_madness();
        self.tick_bex_horror_globs();
        self.tick_bex_horror_spawns();
        self.tick_bex_horrors_ai();
        self.tick_bex_grasps();
        self.tick_bex_grasp_pulls();
        self.tick_bex_shrieks();
        self.tick_bex_shriek_waves();
        self.tick_bex_howling_masses();
        self.tick_bex_engorges();
        self.tick_bex_tendril_spawns();
        self.tick_bex_tendrils();
    }

    fn tick_bex_madness(&mut self) {
        let mut records = std::mem::take(&mut self.bex.madness);
        let mut keep = Vec::with_capacity(records.len());
        for mut rec in records.drain(..) {
            if !self.alive(rec.victim) || !self.has_effect(rec.victim, Ef::BEX_MADNESS_TRACKER) {
                continue;
            }
            let is_mad = self.has_effect(rec.victim, Ef::BEX_MADNESS_DEBUFF);
            // Decay logic when NOT actively Mad (or once recovery delay elapses).
            if rec.decay_delay_ticks > 0 {
                rec.decay_delay_ticks -= 1;
            } else if !is_mad {
                let tick_ms = self
                    .lv(rec.caster, &BEX_MADNESS_V.tick_interval, 0)
                    .0
                    .max(1);
                let rate_per_sec = self
                    .lv(rec.caster, &BEX_MADNESS_V.madness_recovery_rate, 0)
                    .0;
                rec.decay_acc_ms = rec.decay_acc_ms.saturating_add(TICK_MS as u16);
                let step_ms = tick_ms as u16;
                while rec.decay_acc_ms >= step_ms && rec.stacks_milli > 0 {
                    rec.decay_acc_ms -= step_ms;
                    // `rate_per_sec` is milli-stacks/sec; over `tick_ms` ms that is `rate_per_sec * tick_ms / 1000`.
                    let dec = (i64::from(rate_per_sec) * i64::from(tick_ms) / 1000).max(1) as i32;
                    rec.stacks_milli = (rec.stacks_milli - dec).max(0);
                }
                if rec.stacks_milli <= 0 {
                    self.remove_modifiers_where(rec.victim, RemovalReason::Expired, |m| {
                        m.kind.effect_id() == Ef::BEX_MADNESS_TRACKER
                    });
                    continue;
                }
                let display = ((rec.stacks_milli + 500) / 1000).max(1) as u16;
                self.sync_madness_tracker_modifier(rec.caster, rec.victim, display, 10);
            }

            // Forced-attack AI while `BEX_MADNESS_DEBUFF` is active and not suppressed/stunned/disarmed/engorged.
            if is_mad && !self.is_debuff_immune(rec.victim) && !self.is_out_of_world(rec.victim) {
                self.drive_mad_victim(rec.caster, rec.victim, &mut rec.mad_attack_cd);
            }
            keep.push(rec);
        }
        self.bex.madness = keep;
    }

    fn drive_mad_victim(&mut self, caster: Entity, victim: Entity, attack_cd: &mut u16) {
        if *attack_cd > 0 {
            *attack_cd -= 1;
        }
        if self.held(victim) || self.disarmed(victim) || self.hexed(victim) {
            return;
        }
        let Some(vpos) = self.pos(victim) else {
            return;
        };
        let Some(vteam) = self.team.get(victim).copied() else {
            return;
        };
        let Some(vstats) = self.stats.get(victim).copied() else {
            return;
        };
        let buffer = rules::units(self.lv_int(caster, &BEX_MADNESS_V.force_attack_buffer, 0));
        let attack_reach = vstats.attack_range;
        let search_reach = Fixed {
            raw: attack_reach.raw.saturating_add(buffer.raw),
        };

        // Find nearest alive visible allied hero within attack_range + force_attack_buffer.
        let nearest_ally = self
            .entities
            .iter()
            .filter(|&u| {
                u != victim
                    && self.alive(u)
                    && self.team.get(u) == Some(&vteam)
                    && self.kind.get(u) == Some(&UnitKind::Hero)
                    && !self.is_out_of_world(u)
                    && !self.stats.get(u).is_some_and(|s| s.invulnerable)
                    && self.can_see_of(victim, u)
            })
            .filter_map(|u| {
                let pos = self.pos(u)?;
                let d2 = pos.distance_squared(vpos);
                Some((d2, u, pos))
            })
            .min_by_key(|&(d2, u, _)| (d2, u));

        // Check if nearest ally is within search_reach (or attackable); if not, self-attack!
        if let Some((d2, ally, ally_pos)) = nearest_ally
            && d2 <= i64::from(search_reach.raw) * i64::from(search_reach.raw)
        {
            if d2 > i64::from(attack_reach.raw) * i64::from(attack_reach.raw) {
                // Chase allied hero at Mad movement speed.
                let step = Fixed {
                    raw: (i64::from(vstats.move_speed.raw) / i64::from(rules::TICKS_PER_SECOND))
                        as i32,
                };
                let next = self.clamp_forced_step(victim, vpos, move_towards(vpos, ally_pos, step));
                if let Some(t) = self.transform.get_mut(victim) {
                    t.facing = facing_towards(vpos, ally_pos);
                    t.step_to(next);
                }
                return;
            }
            if *attack_cd == 0 {
                if let Some(t) = self.transform.get_mut(victim) {
                    t.facing = facing_towards(vpos, ally_pos);
                }
                let proj_speed = self
                    .def
                    .get(victim)
                    .and_then(|d| d.0.projectile_speed)
                    .filter(|&s| s > 0)
                    .unwrap_or(MAD_MELEE_PROJECTILE_SPEED);
                let dmg_pct = self.lv_int(caster, &BEX_MADNESS_V.attack_damage_pct, 0);
                let mut spec = InstantAttackSpec::plain(victim, ally);
                spec.damage_scale_bp = (dmg_pct.max(0) * 100) as u16;
                spec.projectile_speed = Some(Fixed::from_int(proj_speed));
                spec.requires_attack_permission = false;
                self.perform_instant_attack(spec);
                *attack_cd = Self::mad_attack_interval_ticks(&vstats);
            }
        } else if *attack_cd == 0 {
            // No allied hero in range -> self-attack!
            let dmg_pct = self.lv_int(caster, &BEX_MADNESS_V.attack_damage_pct, 0);
            let mut spec = InstantAttackSpec::plain(victim, victim);
            spec.damage_scale_bp = (dmg_pct.max(0) * 100) as u16;
            spec.requires_attack_permission = false;
            spec.reveal_attacker = false;
            self.perform_instant_attack(spec);
            *attack_cd = Self::mad_attack_interval_ticks(&vstats);
        }
    }

    fn mad_attack_interval_ticks(stats: &crate::game::Stats) -> u16 {
        // Attack period in ms = BAT * 100 / attack_speed.
        let as_int = stats.attack_speed.to_int().max(20);
        let period_ms = (i64::from(stats.attack_time) * 100 / i64::from(as_int)).max(100);
        ((period_ms * i64::from(rules::TICKS_PER_SECOND) + 500) / 1000).max(3) as u16
    }

    fn tick_bex_horror_globs(&mut self) {
        let mut landed = Vec::new();
        let mut keep = Vec::new();
        for mut glob in std::mem::take(&mut self.bex.horror_globs) {
            glob.elapsed = glob.elapsed.saturating_add(1);
            // Provide temporary flying vision along projectile path.
            if let Some(side) = self.team.get(glob.caster).copied()
                && glob.vision_radius > 0
            {
                let t = i64::from(glob.elapsed.min(glob.total));
                let den = i64::from(glob.total.max(1));
                let cur = Vec2 {
                    x: Fixed {
                        raw: (i64::from(glob.from.x.raw)
                            + (i64::from(glob.to.x.raw) - i64::from(glob.from.x.raw)) * t / den)
                            as i32,
                    },
                    y: Fixed {
                        raw: (i64::from(glob.from.y.raw)
                            + (i64::from(glob.to.y.raw) - i64::from(glob.from.y.raw)) * t / den)
                            as i32,
                    },
                };
                self.add_death_vision(side, cur, glob.vision_radius, glob.vision_radius, 2);
            }
            if glob.elapsed >= glob.total {
                landed.push(glob);
            } else {
                keep.push(glob);
            }
        }
        self.bex.horror_globs = keep;
        for glob in landed {
            self.detonate_cosmic_horror_glob(glob);
        }
    }

    fn tick_bex_horror_spawns(&mut self) {
        let mut ready = Vec::new();
        let mut keep = Vec::new();
        for mut proj in std::mem::take(&mut self.bex.horror_spawns) {
            if proj.ticks_left <= 1 {
                ready.push(proj);
            } else {
                proj.ticks_left -= 1;
                keep.push(proj);
            }
        }
        self.bex.horror_spawns = keep;
        for proj in ready {
            self.spawn_cosmic_horror(proj);
        }
    }

    fn tick_bex_horrors_ai(&mut self) {
        let horrors = self.bex.horrors.clone();
        let mut alive_horrors = Vec::with_capacity(horrors.len());
        for mut h in horrors {
            if !self.alive(h.unit) {
                continue;
            }

            let Some(pos) = self.pos(h.unit) else {
                alive_horrors.push(h);
                continue;
            };
            let Some(side) = self.team.get(h.unit).copied() else {
                alive_horrors.push(h);
                continue;
            };
            let search = rules::units(self.lv_int(
                h.caster,
                &BEX_COSMIC_HORRORS_V.horror_search_radius,
                h.lvl,
            ));

            // Priority: preferred target > nearest hero > nearest creep > nearest structure.
            let target = h
                .preferred
                .filter(|&t| {
                    self.alive(t)
                        && self.foes(h.unit, t)
                        && self.can_see_of(h.unit, t)
                        && self.pos(t).is_some_and(|p| p.within(pos, search))
                        && !self
                            .stats
                            .get(t)
                            .is_some_and(|s| s.invulnerable || s.out_of_world)
                })
                .or_else(|| {
                    self.entities
                        .iter()
                        .filter(|&u| {
                            self.alive(u)
                                && self
                                    .team
                                    .get(u)
                                    .is_some_and(|&t| t != side && t != Team::Neutral)
                                && self.can_see_of(h.unit, u)
                                && !self
                                    .stats
                                    .get(u)
                                    .is_some_and(|s| s.invulnerable || s.out_of_world)
                                && !matches!(
                                    self.kind.get(u),
                                    Some(UnitKind::Ward | UnitKind::Courier)
                                )
                        })
                        .filter_map(|u| {
                            let up = self.pos(u)?;
                            if !up.within(pos, search) {
                                return None;
                            }
                            let tier = match self.kind.get(u) {
                                Some(UnitKind::Hero) => 0u8,
                                Some(
                                    UnitKind::Tower
                                    | UnitKind::Barracks
                                    | UnitKind::Ancient
                                    | UnitKind::Fountain,
                                ) => 2u8,
                                _ => 1u8,
                            };
                            Some((tier, up.distance_squared(pos), u))
                        })
                        .min()
                        .map(|(_, _, u)| u)
                });
            h.preferred = target;
            if let Some(t) = target
                && let Some(tpos) = self.pos(t)
                && let Some(orders) = self.orders.get_mut(h.unit)
            {
                orders.current = UnitOrder::Attack {
                    target: t,
                    last_seen: tpos,
                };
            }
            alive_horrors.push(h);
        }
        self.bex.horrors = alive_horrors;
    }

    fn tick_bex_grasps(&mut self) {
        let mut grasps = std::mem::take(&mut self.bex.grasps);
        let mut keep = Vec::new();
        for mut g in grasps.drain(..) {
            let expiring_now = g.elapsed.saturating_add(1) >= g.total;
            if !self.alive(g.ally)
                || (!expiring_now && !self.has_effect(g.ally, Ef::BEX_ELDRITCH_GRASP))
            {
                for v in &g.victims {
                    self.remove_modifiers_where(*v, RemovalReason::Expired, |m| {
                        m.kind.effect_id() == Ef::BEX_ELDRITCH_GRASP_LATCH
                    });
                }
                continue;
            }
            g.elapsed = g.elapsed.saturating_add(1);
            g.think_acc = g.think_acc.saturating_add(1);

            let think_ticks = self
                .lv_ticks(g.caster, &BEX_ELDRITCH_GRASP_V.think_interval, g.lvl)
                .max(1) as u16;
            let latch_range = self.widened_of(
                g.caster,
                self.lv_int(g.caster, &BEX_ELDRITCH_GRASP_V.latch_range, g.lvl),
            );
            let ally_pos = self.pos(g.ally).unwrap_or(Vec2::ZERO);

            // Snap check every `think_interval` (0.1s).
            if g.think_acc >= think_ticks {
                g.think_acc = 0;
                let mut still = Vec::with_capacity(g.victims.len());
                for v in g.victims.drain(..) {
                    let valid = self.alive(v)
                        && self.has_effect(v, Ef::BEX_ELDRITCH_GRASP_LATCH)
                        && !self
                            .stats
                            .get(v)
                            .is_some_and(|s| s.invulnerable || s.out_of_world)
                        && self.pos(v).is_some_and(|p| p.within(ally_pos, latch_range));
                    if valid {
                        still.push(v);
                    } else {
                        self.remove_modifiers_where(v, RemovalReason::Expired, |m| {
                            m.kind.effect_id() == Ef::BEX_ELDRITCH_GRASP_LATCH
                        });
                    }
                }
                g.victims = still;
            }

            // Periodic damage & madness ticks: `latch_tick_count` (6) ticks starting at
            // `latch_first_tick_delay` (0.25s), spaced evenly over remaining duration.
            let tick_count = self
                .lv_int(g.caster, &BEX_ELDRITCH_GRASP_V.latch_tick_count, g.lvl)
                .max(1) as u8;
            let first_delay = self
                .lv_ticks(
                    g.caster,
                    &BEX_ELDRITCH_GRASP_V.latch_first_tick_delay,
                    g.lvl,
                )
                .max(1) as u16;
            if g.ticks_fired < tick_count {
                let due_tick = first_delay
                    + ((u32::from(g.total.saturating_sub(first_delay)) * u32::from(g.ticks_fired))
                        / u32::from(tick_count)) as u16;
                if g.elapsed >= due_tick {
                    g.ticks_fired += 1;
                    let dur_milli = self.lv(g.caster, &BEX_ELDRITCH_GRASP_V.duration, g.lvl).0;
                    let dps = self.lv_int(g.caster, &BEX_ELDRITCH_GRASP_V.damage_per_second, g.lvl);
                    let mps =
                        self.lv_int(g.caster, &BEX_ELDRITCH_GRASP_V.madness_per_second, g.lvl);
                    let tick_dmg = (i64::from(dps) * i64::from(dur_milli)
                        / (1000 * i64::from(tick_count))) as i32;
                    let tick_mad_milli =
                        (i64::from(mps) * i64::from(dur_milli) / i64::from(tick_count)) as i32;
                    let amp = self.outgoing_spell_amp_bp(Some(g.caster), Dk::Magical);
                    for &v in &g.victims {
                        if self.alive(v) {
                            if tick_dmg > 0 {
                                self.push_spell_hit(
                                    Some(g.caster),
                                    Ab::BEX_ELDRITCH_GRASP,
                                    v,
                                    tick_dmg,
                                    Dk::Magical,
                                    amp,
                                );
                            }
                            self.apply_bex_madness(g.caster, v, tick_mad_milli, false);
                        }
                    }
                }
            }

            if g.elapsed >= g.total {
                // Start pulling all remaining latched victims toward the ally!
                let max_pull = self
                    .lv_ticks(g.caster, &BEX_ELDRITCH_GRASP_V.max_pull_time, g.lvl)
                    .max(1) as u16;
                for v in g.victims {
                    self.remove_modifiers_where(v, RemovalReason::Expired, |m| {
                        m.kind.effect_id() == Ef::BEX_ELDRITCH_GRASP_LATCH
                    });
                    if !self.alive(v) || self.is_debuff_immune(v) {
                        continue;
                    }
                    self.apply_ability_stat_mod(
                        v,
                        Mk::stat_mod(Ef::BEX_ELDRITCH_GRASP_PULL, StatDelta::ZERO, ModFlags::NONE),
                        Some(g.caster),
                        Ab::BEX_ELDRITCH_GRASP,
                        Some(u32::from(max_pull)),
                    );
                    if self.bex.grasp_pulls.len() >= MAX_GRASP_PULLS {
                        self.bex.grasp_pulls.remove(0);
                    }
                    self.bex.grasp_pulls.push(EldritchGraspPull {
                        caster: g.caster,
                        ally: g.ally,
                        victim: v,
                        lvl: g.lvl,
                        ticks_left: max_pull,
                        last_ally_pos: ally_pos,
                    });
                }
            } else {
                keep.push(g);
            }
        }
        self.bex.grasps = keep;
    }

    fn tick_bex_grasp_pulls(&mut self) {
        let pulls = std::mem::take(&mut self.bex.grasp_pulls);
        let mut keep = Vec::new();
        for mut p in pulls {
            if !self.alive(p.victim)
                || !self.alive(p.ally)
                || !self.has_effect(p.victim, Ef::BEX_ELDRITCH_GRASP_PULL)
                || self.is_debuff_immune(p.victim)
            {
                self.remove_modifiers_where(p.victim, RemovalReason::Expired, |m| {
                    m.kind.effect_id() == Ef::BEX_ELDRITCH_GRASP_PULL
                });
                continue;
            }
            let Some(ally_pos) = self.pos(p.ally) else {
                continue;
            };
            let Some(vpos) = self.pos(p.victim) else {
                continue;
            };
            let break_dist = rules::units(self.lv_int(
                p.caster,
                &BEX_ELDRITCH_GRASP_V.pull_break_distance,
                p.lvl,
            ));
            if !ally_pos.within(p.last_ally_pos, break_dist) {
                self.remove_modifiers_where(p.victim, RemovalReason::Expired, |m| {
                    m.kind.effect_id() == Ef::BEX_ELDRITCH_GRASP_PULL
                });
                continue;
            }
            p.last_ally_pos = ally_pos;

            let stop_range = rules::units(self.lv_int(
                p.caster,
                &BEX_ELDRITCH_GRASP_V.tentacle_pull_to_range,
                p.lvl,
            ));
            let speed = self
                .lv_int(p.caster, &BEX_ELDRITCH_GRASP_V.pull_speed, p.lvl)
                .max(1);
            let step = rules::units((speed / rules::TICKS_PER_SECOND as i32).max(1));
            let next = move_towards(vpos, ally_pos, step);
            if let Some(t) = self.transform.get_mut(p.victim) {
                t.step_to(clamp_to_map(next));
            }

            let arrived = next.within(ally_pos, stop_range);
            p.ticks_left = p.ticks_left.saturating_sub(1);
            if arrived || p.ticks_left == 0 {
                self.remove_modifiers_where(p.victim, RemovalReason::Expired, |m| {
                    m.kind.effect_id() == Ef::BEX_ELDRITCH_GRASP_PULL
                });
                let clear = self
                    .resolve_landing_as(self.landing_body(p.victim), next)
                    .at;
                self.place_unit(p.victim, clear, RelocationCause::Forced);
                if arrived {
                    let pull_dmg = self.lv_int(p.caster, &BEX_ELDRITCH_GRASP_V.pull_damage, p.lvl);
                    let pull_mad = self.lv_int(p.caster, &BEX_ELDRITCH_GRASP_V.pull_madness, p.lvl);
                    let stun_ticks =
                        self.lv_ticks(p.caster, &BEX_ELDRITCH_GRASP_V.stun_duration, p.lvl);
                    let amp = self.outgoing_spell_amp_bp(Some(p.caster), Dk::Magical);
                    if pull_dmg > 0 {
                        self.push_spell_hit(
                            Some(p.caster),
                            Ab::BEX_ELDRITCH_GRASP,
                            p.victim,
                            pull_dmg,
                            Dk::Magical,
                            amp,
                        );
                    }
                    self.apply_bex_madness(p.caster, p.victim, pull_mad * 1000, false);
                    if stun_ticks > 0 {
                        let stun_kind = Mk::Control {
                            control: Control::Stun,
                            effect: Ef::STUNNED,
                        };
                        let res =
                            self.resisted_ticks_on(p.victim, Some(p.caster), stun_kind, stun_ticks);
                        self.apply_ability_stat_mod(
                            p.victim,
                            stun_kind,
                            Some(p.caster),
                            Ab::BEX_ELDRITCH_GRASP,
                            Some(res),
                        );
                    }
                }
            } else {
                keep.push(p);
            }
        }
        self.bex.grasp_pulls = keep;
    }

    fn tick_bex_shrieks(&mut self) {
        let shrieks = std::mem::take(&mut self.bex.shrieks);
        let mut keep = Vec::new();
        for mut s in shrieks {
            if !s.swapped {
                let cd_end_tick =
                    self.swap_ability_slot_in(s.caster, Ab::BEX_SHRIEK, Ab::BEX_SHRIEK_STOP);
                s.swapped = true;
                s.cd_end_tick = cd_end_tick;
            }
            let effect = if s.radial {
                Ef::BEX_SHRIEK_RADIAL
            } else {
                Ef::BEX_SHRIEK
            };
            let interrupted = !self.alive(s.caster)
                || !self.has_effect(s.caster, effect)
                || (!s.radial
                    && (self.held(s.caster)
                        || self.silenced(s.caster)
                        || self.hexed(s.caster)
                        || self.feared(s.caster)));
            if interrupted {
                self.remove_modifiers_where(s.caster, RemovalReason::Expired, |m| {
                    matches!(m.kind.effect_id(), Ef::BEX_SHRIEK | Ef::BEX_SHRIEK_RADIAL)
                });
                if s.swapped {
                    self.swap_ability_slot_out(
                        s.caster,
                        Ab::BEX_SHRIEK_STOP,
                        Ab::BEX_SHRIEK,
                        s.cd_end_tick,
                    );
                }
                continue;
            }

            let Some(origin) = self.pos(s.caster) else {
                continue;
            };
            // Cone Shriek slowly turns toward any issued move/attack/point order at `turn_rate` deg/s.
            if !s.radial {
                if let Some(orders) = self.orders.get(s.caster).copied() {
                    let aim_pos = match orders.current {
                        UnitOrder::Move { pos } | UnitOrder::AttackMove { pos } => Some(pos),
                        UnitOrder::Attack { target, .. } | UnitOrder::Follow { target, .. } => {
                            self.pos(target)
                        }
                        _ => None,
                    };
                    if let Some(p) = aim_pos
                        && p != origin
                    {
                        s.desired_facing = facing_towards(origin, p);
                    }
                }
                let deg_per_sec = self.lv_int(s.caster, &BEX_SHRIEK_V.turn_rate, s.lvl).max(1);
                let step_brads = (i64::from(deg_per_sec) * 65536
                    / (360 * i64::from(rules::TICKS_PER_SECOND)))
                .max(1) as u16;
                s.facing = turn_towards(s.facing, s.desired_facing, step_brads);
                if let Some(t) = self.transform.get_mut(s.caster) {
                    t.facing = s.facing;
                }
            }

            let proj_count = self
                .lv_int(s.caster, &BEX_SHRIEK_V.projectile_count, s.lvl)
                .max(1) as u8;
            let due_tick =
                (u32::from(s.total) * u32::from(s.waves_fired) / u32::from(proj_count)) as u16;
            if s.waves_fired < proj_count && s.elapsed >= due_tick {
                s.waves_fired += 1;
                let base_dmg = self.lv_int(s.caster, &BEX_SHRIEK_V.damage, s.lvl);
                let penalty = self.lv_int(s.caster, &BEX_SHRIEK_V.radial_blast_penalty, s.lvl);
                let dmg = if s.radial {
                    base_dmg * (100 - penalty) / 100
                } else {
                    base_dmg
                };
                let mad_milli = self.lv(s.caster, &BEX_SHRIEK_V.madness, s.lvl).0;
                let vision = self.lv_int(s.caster, &BEX_SHRIEK_V.projectile_vision, s.lvl);
                let wave = if s.radial {
                    BexShriekWave {
                        caster: s.caster,
                        lvl: s.lvl,
                        radial: true,
                        origin,
                        facing: s.facing,
                        dist_traveled: 0,
                        max_dist: self
                            .widened_of(
                                s.caster,
                                self.lv_int(s.caster, &BEX_SHRIEK_V.radial_blast_radius, s.lvl),
                            )
                            .to_int(),
                        speed: self
                            .lv_int(s.caster, &BEX_SHRIEK_V.radial_blast_speed, s.lvl)
                            .max(1),
                        start_w: 0,
                        end_w: 0,
                        thickness: self.lv_int(
                            s.caster,
                            &BEX_SHRIEK_V.radial_blast_wave_thickness,
                            s.lvl,
                        ),
                        vision,
                        damage: dmg,
                        madness_milli: mad_milli,
                        hit: Vec::new(),
                    }
                } else {
                    BexShriekWave {
                        caster: s.caster,
                        lvl: s.lvl,
                        radial: false,
                        origin,
                        facing: s.facing,
                        dist_traveled: 0,
                        max_dist: self.reach_of(s.caster, BEX_SHRIEK.cast_range[0]),
                        speed: self
                            .lv_int(s.caster, &BEX_SHRIEK_V.projectile_speed, s.lvl)
                            .max(1),
                        start_w: self.lv_int(s.caster, &BEX_SHRIEK_V.projectile_width_start, s.lvl),
                        end_w: self
                            .widened_of(
                                s.caster,
                                self.lv_int(s.caster, &BEX_SHRIEK_V.projectile_width_end, s.lvl),
                            )
                            .to_int(),
                        thickness: 0,
                        vision,
                        damage: dmg,
                        madness_milli: mad_milli,
                        hit: Vec::new(),
                    }
                };
                if self.bex.shriek_waves.len() >= MAX_SHRIEK_WAVES {
                    self.bex.shriek_waves.remove(0);
                }
                self.bex.shriek_waves.push(wave);
            }

            s.elapsed = s.elapsed.saturating_add(1);
            if s.elapsed >= s.total {
                self.remove_modifiers_where(s.caster, RemovalReason::Expired, |m| {
                    matches!(m.kind.effect_id(), Ef::BEX_SHRIEK | Ef::BEX_SHRIEK_RADIAL)
                });
                if s.swapped {
                    self.swap_ability_slot_out(
                        s.caster,
                        Ab::BEX_SHRIEK_STOP,
                        Ab::BEX_SHRIEK,
                        s.cd_end_tick,
                    );
                }
            } else {
                keep.push(s);
            }
        }
        self.bex.shrieks = keep;
    }

    fn tick_bex_shriek_waves(&mut self) {
        let waves = std::mem::take(&mut self.bex.shriek_waves);
        let mut keep = Vec::new();
        for mut w in waves {
            let prev = w.dist_traveled;
            let step = (w.speed / rules::TICKS_PER_SECOND as i32).max(1);
            w.dist_traveled = (w.dist_traveled + step).min(w.max_dist);

            let Some(side) = self.team.get(w.caster).copied() else {
                continue;
            };
            if !w.radial && w.vision > 0 {
                let tip = clamp_to_map(point_ahead(
                    w.origin,
                    w.facing,
                    rules::units(w.dist_traveled),
                ));
                self.add_death_vision(side, tip, w.vision, w.vision, 2);
            }

            let amp = self.outgoing_spell_amp_bp(Some(w.caster), Dk::Magical);
            let candidates: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&u| {
                    if w.hit.contains(&u) || !self.valid_spell_hit_enemy(side, u, false) {
                        return false;
                    }
                    let Some(vpos) = self.pos(u) else {
                        return false;
                    };
                    let hull = i64::from(self.hull.get(u).map_or(0, |h| h.bound.to_int()));
                    if w.radial {
                        let d_raw = isqrt64((vpos - w.origin).length_squared());
                        let d = d_raw / i64::from(Fixed::from_int(1).raw);
                        let inner = i64::from((prev - w.thickness).max(0));
                        let outer = i64::from(w.dist_traveled) + hull;
                        d >= inner - hull && d <= outer
                    } else {
                        let tip_prev = point_ahead(w.origin, w.facing, rules::units(prev));
                        let tip_now =
                            point_ahead(w.origin, w.facing, rules::units(w.dist_traveled));
                        let t = i64::from(w.dist_traveled);
                        let max_d = i64::from(w.max_dist.max(1));
                        let half_w = i64::from(w.start_w)
                            + (i64::from(w.end_w - w.start_w) * t) / max_d
                            + hull;
                        let pad_raw = half_w * i64::from(Fixed::from_int(1).raw);
                        bota_core::segment_distance_squared(vpos, tip_prev, tip_now)
                            <= pad_raw * pad_raw
                    }
                })
                .collect();

            for victim in candidates {
                if w.hit.len() < MAX_WAVE_HITS {
                    w.hit.push(victim);
                }
                if w.damage > 0 {
                    self.push_spell_hit(
                        Some(w.caster),
                        Ab::BEX_SHRIEK,
                        victim,
                        w.damage,
                        Dk::Magical,
                        amp,
                    );
                }
                self.apply_bex_madness(w.caster, victim, w.madness_milli, false);
            }

            if w.dist_traveled < w.max_dist {
                keep.push(w);
            }
        }
        self.bex.shriek_waves = keep;
    }

    fn tick_bex_howling_masses(&mut self) {
        let masses = std::mem::take(&mut self.bex.howling_masses);
        let mut keep = Vec::new();
        let mut ended = Vec::new();

        for mut m in masses {
            if !m.swapped {
                let cd_end_tick =
                    self.swap_ability_slot_in(m.caster, Ab::BEX_HOWLING_MASS, Ab::BEX_ENGORGE);
                m.swapped = true;
                m.cd_end_tick = cd_end_tick;
            }
            if !self.alive(m.caster) || !self.has_effect(m.caster, Ef::BEX_HOWLING_MASS) {
                ended.push(m);
                continue;
            }
            if m.transform_ticks > 0 {
                m.transform_ticks -= 1;
                m.ticks_left = m.ticks_left.saturating_sub(1);
                if let Some(p) = self.pos(m.caster) {
                    m.last_pos = p;
                }
                keep.push(m);
                continue;
            }

            // Update move goal from player orders.
            if let Some(orders) = self.orders.get(m.caster).copied() {
                match orders.current {
                    UnitOrder::Move { pos } | UnitOrder::AttackMove { pos } => {
                        m.move_goal = Some(pos);
                    }
                    UnitOrder::Follow { target, .. } | UnitOrder::Attack { target, .. } => {
                        m.move_goal = self.pos(target);
                    }
                    UnitOrder::Stand | UnitOrder::Hold => m.move_goal = None,
                    _ => {}
                }
            }

            // Detect large external relocation (> break_distance) -> early eject Engorged victims!
            let cur_pos = self.pos(m.caster).unwrap_or(m.last_pos);
            let break_dist = rules::units(
                self.lv_int(m.caster, &BEX_HOWLING_MASS_V.break_distance, m.lvl)
                    .min(self.lv_int(m.caster, &BEX_ENGORGE_V.break_distance, m.lvl)),
            );
            if !cur_pos.within(m.last_pos, break_dist) && self.is_bex_engorging(m.caster) {
                // Dota 7.42a build 7029: relocating > `break_distance` (425u) ejects swallowed
                // victims at the pre-relocation origin (`m.last_pos`) while keeping `BEX_ENGORGE`
                // active on Bex for its remaining duration.
                self.disgorge_bex_engorge_at(m.caster, Some(m.last_pos), true);
            }

            // Rolling velocity physics (Dota 7.42a build 7029):
            // Howling Mass continuously accelerates forward under `constant_movement_force` even
            // without a move order (quadratic drag `F_drag = 0.5 * C_d * v^2` caps coast speed at
            // `sqrt(2 * F / C_d)` ≈ 316 u/s), and steers/pulls faster toward an active move goal up
            // to `max_velocity` (550 u/s). Engorging raises mass (`mass_while_engorging`) and drag
            // (`resistance_coefficient_while_engorging`).
            let engorging = self.is_bex_engorging(m.caster);
            let max_vel = self
                .lv_int(m.caster, &BEX_HOWLING_MASS_V.max_velocity, m.lvl)
                .max(1);
            let force = self.lv_int(m.caster, &BEX_HOWLING_MASS_V.constant_movement_force, m.lvl);
            let res_coeff_milli = if engorging {
                self.lv(
                    m.caster,
                    &BEX_HOWLING_MASS_V.resistance_coefficient_while_engorging,
                    m.lvl,
                )
                .0
            } else {
                self.lv(m.caster, &BEX_HOWLING_MASS_V.resistance_coefficient, m.lvl)
                    .0
            };
            let res_pow_milli = self
                .lv(m.caster, &BEX_HOWLING_MASS_V.resistance_power, m.lvl)
                .0;
            let mass_milli = if engorging {
                self.lv(m.caster, &BEX_HOWLING_MASS_V.mass_while_engorging, m.lvl)
                    .0
                    .max(1000)
            } else {
                1000
            };

            let mut vx = i64::from(m.vel_x_milli);
            let mut vy = i64::from(m.vel_y_milli);
            if !self.held(m.caster) && !self.rooted(m.caster) {
                let mut steered = false;
                if let Some(goal) = m.move_goal {
                    let dx = i64::from(goal.x.raw) - i64::from(cur_pos.x.raw);
                    let dy = i64::from(goal.y.raw) - i64::from(cur_pos.y.raw);
                    let d_raw = isqrt64(dx * dx + dy * dy);
                    if d_raw > i64::from(Fixed::from_int(16).raw) {
                        // Active steering adds tentacle spring traction toward the move goal.
                        let drive_force = i64::from(force) * 3;
                        let accel_milli = drive_force * 1000 * 1000
                            / (i64::from(rules::TICKS_PER_SECOND) * i64::from(mass_milli));
                        vx += accel_milli * dx / d_raw;
                        vy += accel_milli * dy / d_raw;
                        if let Some(t) = self.transform.get_mut(m.caster) {
                            t.facing = facing_towards(cur_pos, goal);
                        }
                        steered = true;
                    } else {
                        m.move_goal = None;
                    }
                }
                if !steered {
                    let facing = self
                        .transform
                        .get(m.caster)
                        .map_or(Angle::default(), |t| t.facing);
                    let fwd = point_ahead(Vec2::ZERO, facing, rules::units(1000));
                    let dx = i64::from(fwd.x.raw);
                    let dy = i64::from(fwd.y.raw);
                    let d_raw = isqrt64(dx * dx + dy * dy).max(1);
                    let accel_milli = i64::from(force) * 1000 * 1000
                        / (i64::from(rules::TICKS_PER_SECOND) * i64::from(mass_milli));
                    vx += accel_milli * dx / d_raw;
                    vy += accel_milli * dy / d_raw;
                }
            }
            // Apply aerodynamic drag `F_drag = 0.5 * C_d * v^p` (`p = resistance_power`).
            let speed_pre = isqrt64(vx * vx + vy * vy);
            if speed_pre > 0 && res_coeff_milli > 0 {
                let drag_force_milli = if res_pow_milli <= 1000 {
                    i64::from(res_coeff_milli) * speed_pre / 2000
                } else {
                    i64::from(res_coeff_milli) * (speed_pre / 1000) * speed_pre / 2000
                };
                let drag_dv_milli = (drag_force_milli * 1000
                    / (i64::from(rules::TICKS_PER_SECOND) * i64::from(mass_milli)))
                .min(speed_pre);
                let speed_post = speed_pre - drag_dv_milli;
                vx = vx * speed_post / speed_pre;
                vy = vy * speed_post / speed_pre;
            }
            // Clamp to `max_velocity`.
            let speed_milli = isqrt64(vx * vx + vy * vy);
            let max_milli = i64::from(max_vel) * 1000;
            if speed_milli > max_milli && speed_milli > 0 {
                vx = vx * max_milli / speed_milli;
                vy = vy * max_milli / speed_milli;
            }
            m.vel_x_milli = vx as i32;
            m.vel_y_milli = vy as i32;

            let next_pos = if speed_milli > 0 && !self.held(m.caster) && !self.rooted(m.caster) {
                let step_x = (vx * i64::from(Fixed::from_int(1).raw)
                    / (1000 * i64::from(rules::TICKS_PER_SECOND)))
                    as i32;
                let step_y = (vy * i64::from(Fixed::from_int(1).raw)
                    / (1000 * i64::from(rules::TICKS_PER_SECOND)))
                    as i32;
                let candidate = clamp_to_map(Vec2 {
                    x: Fixed {
                        raw: cur_pos.x.raw.saturating_add(step_x),
                    },
                    y: Fixed {
                        raw: cur_pos.y.raw.saturating_add(step_y),
                    },
                });
                if let Some(t) = self.transform.get_mut(m.caster) {
                    t.step_to(candidate);
                }
                let tree_r = self.lv_int(m.caster, &BEX_HOWLING_MASS_V.tree_destroy_radius, m.lvl);
                if tree_r > 0 {
                    self.fell_trees_along(cur_pos, candidate, tree_r, m.caster);
                }
                candidate
            } else {
                cur_pos
            };
            m.last_pos = next_pos;

            // Chew aura every `damage_tick_rate` (0.25s).
            let tick_rate_ms = self
                .lv(m.caster, &BEX_HOWLING_MASS_V.damage_tick_rate, m.lvl)
                .0
                .max(1);
            m.chew_acc_ms = m.chew_acc_ms.saturating_add(TICK_MS as u16);
            if i32::from(m.chew_acc_ms) >= tick_rate_ms {
                m.chew_acc_ms = m.chew_acc_ms.saturating_sub(tick_rate_ms as u16);
                let dps = self.lv_int(m.caster, &BEX_HOWLING_MASS_V.damage_per_second, m.lvl);
                let mps = self.lv_int(m.caster, &BEX_HOWLING_MASS_V.madness_per_second, m.lvl);
                let radius = self.widened_of(
                    m.caster,
                    self.lv_int(m.caster, &BEX_HOWLING_MASS_V.damage_radius, m.lvl),
                );
                let beat_dmg = (i64::from(dps) * i64::from(tick_rate_ms) / 1000) as i32;
                let beat_mad_milli = (i64::from(mps) * i64::from(tick_rate_ms)) as i32;
                let amp = self.outgoing_spell_amp_bp(Some(m.caster), Dk::Magical);
                if let Some(side) = self.team.get(m.caster).copied() {
                    let targets: Vec<Entity> = self
                        .entities
                        .iter()
                        .filter(|&u| {
                            self.valid_spell_hit_enemy(side, u, false)
                                && self.pos(u).is_some_and(|p| p.within(next_pos, radius))
                        })
                        .collect();
                    for v in targets {
                        if beat_dmg > 0 {
                            self.push_spell_hit(
                                Some(m.caster),
                                Ab::BEX_HOWLING_MASS,
                                v,
                                beat_dmg,
                                Dk::Magical,
                                amp,
                            );
                        }
                        self.apply_bex_madness(m.caster, v, beat_mad_milli, false);
                    }
                }
            }

            // Shard retaliation: eject a Cosmic Horror for every `horror_release_threshold` (300) barrier lost.
            if m.shard_release_cd > 0 {
                m.shard_release_cd -= 1;
            }
            let threshold = self.lv_int(
                m.caster,
                &BEX_HOWLING_MASS_V.horror_release_threshold,
                m.lvl,
            );
            let release_cd = self
                .lv_ticks(m.caster, &BEX_HOWLING_MASS_V.horror_release_interval, m.lvl)
                .max(1) as u16;
            if threshold > 0 && m.shard_release_cd == 0 {
                let threshold_fixed = Fixed::from_int(threshold);
                while m.shard_damage_acc >= threshold_fixed {
                    m.shard_damage_acc = Fixed {
                        raw: m.shard_damage_acc.raw - threshold_fixed.raw,
                    };
                    m.shard_release_cd = release_cd;
                    let q_lvl = usize::from(
                        self.carried_level(m.caster, Ab::BEX_COSMIC_HORRORS)
                            .saturating_sub(1),
                    )
                    .min(3);
                    let min_r = self.lv_int(
                        m.caster,
                        &BEX_COSMIC_HORRORS_V.horror_eject_range_min,
                        q_lvl,
                    );
                    let max_r = self
                        .lv_int(
                            m.caster,
                            &BEX_COSMIC_HORRORS_V.horror_eject_range_max,
                            q_lvl,
                        )
                        .max(min_r);
                    let span = (max_r - min_r + 1).max(1) as u32;
                    let mut stream = self.rng.for_spell_choice(wire_id(m.caster), self.tick, 48);
                    let dist = min_r + stream.below(span) as i32;
                    let ang = angle_from_degrees(stream.below(360) as i32);
                    let dest = clamp_to_map(point_ahead(next_pos, ang, rules::units(dist)));
                    let delay = self.sample_secondary_horror_delay(m.caster, q_lvl, 49);
                    let lifetime = self
                        .lv_ticks(m.caster, &BEX_COSMIC_HORRORS_V.horror_lifetime, q_lvl)
                        .max(1) as u16;
                    self.queue_horror_spawn(HorrorSpawnProj {
                        caster: m.caster,
                        lvl: q_lvl,
                        lesser: false,
                        preferred: None,
                        dest,
                        ticks_left: delay,
                        lifetime_ticks: lifetime,
                    });
                    if release_cd > 1 {
                        break;
                    }
                }
            }

            m.ticks_left = m.ticks_left.saturating_sub(1);
            if m.ticks_left == 0 {
                ended.push(m);
            } else {
                keep.push(m);
            }
        }

        self.bex.howling_masses = keep;
        for m in ended {
            // Re-insert briefly so `end_bex_howling_mass` handles cleanup uniformly.
            self.bex.howling_masses.push(m);
            self.end_bex_howling_mass(m.caster);
        }
    }

    fn tick_bex_engorges(&mut self) {
        let mut to_disgorge = Vec::new();
        let mut engorges = std::mem::take(&mut self.bex.engorges);
        for eng in &mut engorges {
            if !self.alive(eng.caster) || !self.has_effect(eng.caster, Ef::BEX_ENGORGE) {
                to_disgorge.push(eng.caster);
                continue;
            }
            if let Some(t) = self.transform.get(eng.caster).copied() {
                eng.move_dir = t.facing;
                for &v in &eng.victims {
                    if let Some(vt) = self.transform.get_mut(v) {
                        vt.step_to(t.pos);
                    }
                    // Pause / extend active Madness debuff duration while Engorged!
                    if let Some(mods) = self.modifiers.get_mut(v) {
                        for held in &mut mods.0 {
                            if held.kind.effect_id() == Ef::BEX_MADNESS_DEBUFF
                                && let Some(left) = held.ticks_left.as_mut()
                            {
                                *left = left.saturating_add(1);
                            }
                        }
                    }
                }
            }
            eng.ticks_left = eng.ticks_left.saturating_sub(1);
            if eng.ticks_left == 0 {
                to_disgorge.push(eng.caster);
            }
        }
        self.bex.engorges = engorges;
        for caster in to_disgorge {
            self.disgorge_bex_engorge(caster);
        }
    }

    fn tick_bex_tendril_spawns(&mut self) {
        let mut ready = Vec::new();
        let mut keep = Vec::new();
        for mut proj in std::mem::take(&mut self.bex.tendril_spawns) {
            if proj.ticks_left <= 1 {
                ready.push(proj);
            } else {
                proj.ticks_left -= 1;
                keep.push(proj);
            }
        }
        self.bex.tendril_spawns = keep;
        for proj in ready {
            self.spawn_tendril(proj);
        }
    }

    fn tick_bex_tendrils(&mut self) {
        let tendrils = std::mem::take(&mut self.bex.tendrils);
        let mut keep = Vec::new();
        for mut t in tendrils {
            if !self.alive(t.unit) {
                continue;
            }
            if t.windup_ticks > 0 {
                t.windup_ticks -= 1;
                if t.windup_ticks == 0 {
                    if let Some(aim) = t.windup_aim.take() {
                        self.execute_tendril_strike(t.unit, t.caster, aim);
                    }
                    let cd_ms = BEX_TENDRIL_STRIKE
                        .cooldown
                        .first()
                        .copied()
                        .unwrap_or(bota_core::Ms::secs("1.5"));
                    t.cd_ticks = cd_ms.ticks().max(1) as u16;
                }
                keep.push(t);
                continue;
            }
            if t.cd_ticks > 0 {
                t.cd_ticks -= 1;
                keep.push(t);
                continue;
            }
            // Pick visible valid enemy within `attack_range` (800) with highest Madness stacks
            // (heroes prioritized over creeps, then nearest).
            let Some(origin) = self.pos(t.unit) else {
                keep.push(t);
                continue;
            };
            let Some(side) = self.team.get(t.unit).copied() else {
                keep.push(t);
                continue;
            };
            let reach = rules::units(self.lv_int(t.caster, &BEX_TENDRIL_V.attack_range, 0));
            let best = self
                .entities
                .iter()
                .filter(|&u| {
                    self.valid_spell_hit_enemy(side, u, false)
                        && self.can_see_of(t.unit, u)
                        && self.pos(u).is_some_and(|p| p.within(origin, reach))
                })
                .map(|u| {
                    let mad = self.bex_madness_stacks(u);
                    let is_hero = u8::from(self.kind.get(u) == Some(&UnitKind::Hero));
                    let d2 = self.pos(u).map_or(i64::MAX, |p| p.distance_squared(origin));
                    (std::cmp::Reverse(mad), std::cmp::Reverse(is_hero), d2, u)
                })
                .min()
                .map(|(_, _, _, u)| u);

            if let Some(target) = best
                && let Some(aim) = self.pos(target)
            {
                if let Some(tr) = self.transform.get_mut(t.unit)
                    && aim != origin
                {
                    tr.facing = facing_towards(origin, aim);
                }
                let cp_ms = BEX_TENDRIL_STRIKE
                    .cast_point
                    .first()
                    .copied()
                    .unwrap_or(bota_core::Ms::secs("0.36"));
                t.windup_ticks = cp_ms.ticks().max(1) as u16;
                t.windup_aim = Some(aim);
            }
            keep.push(t);
        }
        self.bex.tendrils = keep;
    }

    /// Cleans up all Bex runtime state involving `entity` on death or full reset.
    pub(crate) fn teardown_bex(&mut self, entity: Entity, full: bool) {
        self.end_bex_shriek(entity);
        self.end_bex_howling_mass(entity);
        self.bex
            .madness
            .retain(|m| m.victim != entity && (!full || m.caster != entity));
        self.bex
            .horrors
            .retain(|h| h.unit != entity && (!full || h.caster != entity));
        self.bex
            .tendrils
            .retain(|t| t.unit != entity && (!full || t.caster != entity));
        self.bex
            .grasp_pulls
            .retain(|p| p.victim != entity && p.ally != entity);
        for g in &mut self.bex.grasps {
            g.victims.retain(|&v| v != entity);
        }
        let mut dropped_victims = Vec::new();
        self.bex.grasps.retain(|g| {
            if g.ally == entity || (full && g.caster == entity) {
                dropped_victims.extend_from_slice(&g.victims);
                false
            } else {
                true
            }
        });
        for v in dropped_victims {
            self.remove_modifiers_where(v, RemovalReason::Expired, |m| {
                m.kind.effect_id() == Ef::BEX_ELDRITCH_GRASP_LATCH
            });
        }
        for eng in &mut self.bex.engorges {
            eng.victims.retain(|&v| v != entity);
        }
        if full {
            self.bex.horror_globs.retain(|g| g.caster != entity);
            self.bex.horror_spawns.retain(|s| s.caster != entity);
            self.bex.shriek_waves.retain(|w| w.caster != entity);
            self.bex.tendril_spawns.retain(|s| s.caster != entity);
        }
    }
}

/// Applies Bex's Madness minimum attack range (600) and reports whether the entity wears
/// `BEX_COSMIC_HORROR_BEHAVIOR` so `derive_stats` can run the post-pass shared resistance fold.
pub(super) fn post_derive_bex_stats(
    now: &mut crate::game::Stats,
    modifiers: Option<&crate::game::Modifiers>,
) -> bool {
    let Some(row) = modifiers else {
        return false;
    };
    let mut is_mad = false;
    let mut is_horror = false;
    for held in row.active() {
        let id = held.kind.effect_id();
        if id == Ef::BEX_MADNESS_DEBUFF {
            is_mad = true;
        } else if id == Ef::BEX_COSMIC_HORROR_BEHAVIOR {
            is_horror = true;
        }
    }
    if is_mad && !now.spell_immune {
        let min_range = Fixed::from_int(BEX_MADNESS_V.attack_range_min.first().int());
        if now.attack_range < min_range {
            now.attack_range = min_range;
        }
    }
    is_horror
}

/// Shares 50% of Bex's armor and magic resistance dynamically onto a Cosmic Horror.
pub(super) fn apply_bex_horror_shared_resistances(
    modifiers: &crate::engine::Table<crate::game::Modifiers>,
    stats: &mut crate::engine::Table<crate::game::Stats>,
    horror: Entity,
) {
    let Some(caster) = modifiers.get(horror).and_then(|mods| {
        mods.active()
            .find(|held| held.kind.effect_id() == Ef::BEX_COSMIC_HORROR_BEHAVIOR)
            .and_then(|held| held.source)
    }) else {
        return;
    };
    let Some(owner_stats) = stats.get(caster).copied() else {
        return;
    };
    let share_pct = BEX_COSMIC_HORRORS_V
        .horror_resistance_share_percent
        .first()
        .int();
    let shared_armor = Fixed {
        raw: (i64::from(owner_stats.armor.raw) * i64::from(share_pct) / 100) as i32,
    };
    let shared_mr_bp = owner_stats.magic_resist_bp * share_pct / 100;
    if let Some(horror_stats) = stats.get_mut(horror) {
        horror_stats.armor += shared_armor;
        horror_stats.magic_resist_bp =
            bota_core::resist_both(horror_stats.magic_resist_bp, shared_mr_bp);
    }
}

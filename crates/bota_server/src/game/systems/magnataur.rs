//! Magnus (`npc_dota_hero_magnataur`) abilities: Shockwave, Empower, Skewer,
//! Horn Toss (Scepter), Reverse Polarity, and Solid Core (innate).

use bota_core::heroes::magnataur::data::{
    MAGNATAUR_EMPOWER, MAGNATAUR_HORN_TOSS, MAGNATAUR_REVERSE_POLARITY, MAGNATAUR_SHOCKWAVE,
    MAGNATAUR_SKEWER,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, Strike, facing_gap,
    facing_towards, isqrt64, move_towards, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::cast_helpers::{step_in_direction, unit_direction};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{Landed, RemovalReason, World};

const MAX_SHOCKWAVES: usize = 32;
const MAX_SHOCKWAVE_PULLS: usize = 32;
const MAX_SKEWERS: usize = 16;
const MAX_HORN_TOSSES: usize = 32;
/// Distance in front of Magnus where Reverse Polarity places pulled enemies.
const RP_PULL_FRONT_OFFSET: i32 = 150;
/// Distance in front of Magnus where Skewer drags enemy heroes.
const SKEWER_DRAG_OFFSET: i32 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shockwave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub origin: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub pull_distance: i32,
    pub pull_ticks: u32,
    pub return_damage_pct: i32,
    pub returning: bool,
    pub hit: Vec<Entity>,
}

state_hash!(Shockwave {
    owner,
    team,
    pos,
    origin,
    dir,
    distance_left,
    speed_per_tick,
    width,
    damage,
    damage_amp_bp,
    slow_pct,
    slow_ticks,
    pull_distance,
    pull_ticks,
    return_damage_pct,
    returning,
    hit
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShockwavePull {
    pub target: Entity,
    pub aim: Vec2,
    pub speed_per_tick: Fixed,
    pub ticks_left: u16,
}

state_hash!(ShockwavePull {
    target,
    aim,
    speed_per_tick,
    ticks_left
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkewerPassenger {
    pub unit: Entity,
    pub dragged: Fixed,
}

state_hash!(SkewerPassenger { unit, dragged });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skewer {
    pub owner: Entity,
    pub team: Team,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub tree_radius: i32,
    pub base_damage: i32,
    pub damage_distance_pct: i32,
    pub damage_amp_bp: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub tree_hit_damage: i32,
    pub cliff_hit_damage: i32,
    pub terrain_cd_ticks: u16,
    pub terrain_cd_left: u16,
    pub last_tier: u8,
    pub passengers: Vec<SkewerPassenger>,
}

state_hash!(Skewer {
    owner,
    team,
    dir,
    distance_left,
    speed_per_tick,
    radius,
    tree_radius,
    base_damage,
    damage_distance_pct,
    damage_amp_bp,
    slow_pct,
    slow_ticks,
    tree_hit_damage,
    cliff_hit_damage,
    terrain_cd_ticks,
    terrain_cd_left,
    last_tier,
    passengers
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HornToss {
    pub target: Entity,
    pub owner: Entity,
    pub team: Team,
    pub from: Vec2,
    pub to: Vec2,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub total_ticks: u16,
    pub elapsed: u16,
}

state_hash!(HornToss {
    target,
    owner,
    team,
    from,
    to,
    damage,
    damage_amp_bp,
    stun_ticks,
    slow_pct,
    slow_ticks,
    total_ticks,
    elapsed
});

/// Runtime state for Magnus's projectiles, pulls, Skewers, and Horn Tosses.
/// Emits zero bytes to `StateHash` when empty so existing determinism pins stay unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MagnataurState {
    pub waves: Vec<Shockwave>,
    pub pulls: Vec<ShockwavePull>,
    pub skewers: Vec<Skewer>,
    pub horn_tosses: Vec<HornToss>,
}

impl MagnataurState {
    pub fn is_empty(&self) -> bool {
        self.waves.is_empty()
            && self.pulls.is_empty()
            && self.skewers.is_empty()
            && self.horn_tosses.is_empty()
    }
}

impl StateHash for MagnataurState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.is_empty() {
            h.u8(0x8a);
            self.waves.state_hash(h);
            self.pulls.state_hash(h);
            self.skewers.state_hash(h);
            self.horn_tosses.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MagnataurState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            waves: Vec::new(),
            pulls: vec![ShockwavePull {
                target: crate::engine::Specimen::high(),
                aim: crate::engine::Specimen::high(),
                speed_per_tick: crate::engine::Specimen::high(),
                ticks_left: 1,
            }],
            skewers: Vec::new(),
            horn_tosses: Vec::new(),
        }
    }
}

impl World {
    /// Whether `unit` is actively dashing with Skewer.
    pub(crate) fn is_skewering(&self, unit: Entity) -> bool {
        self.magnataur.skewers.iter().any(|s| s.owner == unit)
    }

    /// Solid Core innate: returns the forced-movement / knockback distance multiplier in percent
    /// (`50` when Solid Core is active and not broken, `100` otherwise).
    pub(crate) fn solid_core_knockback_scale_pct(&self, target: Entity) -> i32 {
        let kb_resist = self.stats.get(target).map_or(0, |s| s.knockback_resist_bp);
        (rules::NOMINAL_BP - kb_resist).clamp(0, rules::NOMINAL_BP) * 100 / rules::NOMINAL_BP
    }

    /// Q — Shockwave: launches a linear wave that deals Magical damage (hits BKB'd enemies),
    /// pulls non-BKB enemies toward Magnus, and slows them. With L25R talent, travels +200
    /// further and returns back to Magnus dealing full damage/pull/slow a second time.
    pub(crate) fn cast_shockwave(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::SHOCKWAVE, target, Some(0))
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let dir = unit_direction(from, to, fallback);
        let speed = self
            .ab_int(caster, &MAGNATAUR_SHOCKWAVE, "shock_speed", level)
            .max(1);
        let width = self.ab_aoe(caster, &MAGNATAUR_SHOCKWAVE, "shock_width", level);
        let damage = self.ab_int(caster, &MAGNATAUR_SHOCKWAVE, "shock_damage", level);
        let slow_pct = self
            .ab_int(caster, &MAGNATAUR_SHOCKWAVE, "movement_slow", level)
            .clamp(0, 100) as i16;
        let slow_ticks = self
            .ab_ticks(caster, &MAGNATAUR_SHOCKWAVE, "basic_slow_duration", level)
            .max(1);
        let pull_distance = self.ab_int(caster, &MAGNATAUR_SHOCKWAVE, "pull_distance", level);
        let pull_ticks = self
            .ab_ticks(caster, &MAGNATAUR_SHOCKWAVE, "pull_duration", level)
            .max(1);
        let return_damage_pct =
            self.ab_int(caster, &MAGNATAUR_SHOCKWAVE, "return_damage_pct", level);
        let bonus_dist = self.ab_int(
            caster,
            &MAGNATAUR_SHOCKWAVE,
            "return_shockwave_bonus_distance",
            level,
        );
        let base_range = MAGNATAUR_SHOCKWAVE
            .cast_range
            .first()
            .copied()
            .unwrap_or(1200);
        let total_dist = (base_range + bonus_dist).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.magnataur.waves.len() >= MAX_SHOCKWAVES {
            self.magnataur.waves.remove(0);
        }
        self.magnataur.waves.push(Shockwave {
            owner: caster,
            team: side,
            pos: from,
            origin: from,
            dir,
            distance_left: rules::units(total_dist),
            speed_per_tick: per_tick(rules::units(speed)),
            width,
            damage,
            damage_amp_bp: amp,
            slow_pct,
            slow_ticks,
            pull_distance,
            pull_ticks,
            return_damage_pct,
            returning: false,
            hit: Vec::new(),
        });
        true
    }

    /// W — Empower: friendly-only buff granting bonus base attack damage and melee cleave.
    /// Grants `+self_multiplier`% (+30%) stronger bonuses when applied to the caster.
    pub(crate) fn cast_empower(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::EMPOWER, target, None, false) else {
            return false;
        };
        let on = cast.target;
        if self.team.get(on) != self.team.get(caster) {
            return false;
        }
        let valid_kind = self.kind.get(on).copied().is_some_and(|k| {
            matches!(
                k,
                UnitKind::Hero
                    | UnitKind::CreepMelee
                    | UnitKind::CreepFlagbearer
                    | UnitKind::CreepRanged
                    | UnitKind::CreepSiege
                    | UnitKind::CreepNeutral
            )
        });
        if !valid_kind {
            return false;
        }
        let base_dmg_pct = self.ab_int(caster, &MAGNATAUR_EMPOWER, "bonus_damage_pct", level);
        let self_mult = self.ab_int(caster, &MAGNATAUR_EMPOWER, "self_multiplier", level);
        let effective_pct = if on == caster {
            base_dmg_pct * (100 + self_mult) / 100
        } else {
            base_dmg_pct
        };
        let dur = self
            .ab_ticks(caster, &MAGNATAUR_EMPOWER, "empower_duration", level)
            .max(1);
        self.apply_ability_mod(
            on,
            Mk::StatMod {
                effect: Ef::MAGNATAUR_EMPOWER,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    damage_pct: effective_pct.clamp(0, i32::from(i16::MAX)) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::EMPOWER,
            Some(dur),
        );
        self.refresh_stats_of(on);
        true
    }

    /// Applies Empower melee cleave on an attack landed by `by` against `on`.
    pub(crate) fn empower_cleave_on_attack(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if self.wears_illusion(by) || !self.foes(by, on) {
            return;
        }
        if self
            .stats
            .get(by)
            .is_none_or(|s| s.projectile_speed.is_some())
        {
            return;
        }
        let buff_source = self.modifiers.get(by).and_then(|mods| {
            mods.active()
                .find(|h| h.kind.effect_id() == Ef::MAGNATAUR_EMPOWER)
                .and_then(|h| h.source)
        });
        let passive_lvl = if !self.broken(by) {
            self.carried_level(by, Ab::EMPOWER)
        } else {
            0
        };
        let (source, lvl, is_self) = if let Some(src) = buff_source {
            let l = self.carried_level(src, Ab::EMPOWER).max(1);
            (src, usize::from(l - 1), src == by)
        } else if passive_lvl > 0 {
            (by, usize::from(passive_lvl - 1), true)
        } else {
            return;
        };
        let base_cleave = self.ab_int(source, &MAGNATAUR_EMPOWER, "cleave_damage_pct", lvl);
        let self_mult = self.ab_int(source, &MAGNATAUR_EMPOWER, "self_multiplier", lvl);
        let cleave_pct = if is_self {
            base_cleave * (100 + self_mult) / 100
        } else {
            base_cleave
        };
        if cleave_pct <= 0 {
            return;
        }
        // World::cleave widens the widths. Empower also scales its length with AoE bonuses.
        let start_radius = self.ab_int(by, &MAGNATAUR_EMPOWER, "cleave_starting_width", lvl);
        let end_radius = self.ab_int(by, &MAGNATAUR_EMPOWER, "cleave_ending_width", lvl);
        let distance = self.ab_aoe(by, &MAGNATAUR_EMPOWER, "cleave_distance", lvl);
        self.cleave(
            by,
            Inflictor::Ability(Ab::EMPOWER),
            blow,
            Strike::Cleave {
                hero_pct: cleave_pct,
                creep_pct: cleave_pct,
                start_radius,
                end_radius,
                distance,
            },
        );
    }

    /// E — Skewer: dashes forward toward target point (clamped to `range`), destroying trees and
    /// dragging enemy heroes in front of Magnus. On arrival (or interrupt), deals base + distance
    /// Magical damage and slows dragged enemies. With Shard, deals bonus damage on tree/cliff hits.
    pub(crate) fn cast_skewer(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::SKEWER, target, Some(0))
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let dir = unit_direction(from, to, fallback);
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = if to == from {
                fallback
            } else {
                facing_towards(from, to)
            };
        }
        let max_range = self
            .ab_int(caster, &MAGNATAUR_SKEWER, "range", level)
            .max(1);
        let req_dist = isqrt64((to - from).length_squared()) as i32;
        let max_raw = rules::units(max_range).raw;
        let actual_raw = if to == from {
            max_raw
        } else {
            req_dist.clamp(rules::units(1).raw, max_raw)
        };
        let skewer = self.prepare_skewer(caster, level, side, from, dir, Fixed { raw: actual_raw });
        self.finish_owned_skewers(caster, true);
        if self.magnataur.skewers.len() >= MAX_SKEWERS {
            let evicted = self.magnataur.skewers.remove(0);
            self.finish_skewer(&evicted, true);
        }
        self.forget_walk(caster);
        self.magnataur.skewers.push(skewer);
        true
    }

    fn prepare_skewer(
        &self,
        caster: Entity,
        level: usize,
        team: Team,
        from: Vec2,
        dir: Vec2,
        distance_left: Fixed,
    ) -> Skewer {
        let data = &MAGNATAUR_SKEWER;
        let speed = self.ab_int(caster, data, "skewer_speed", level).max(1);
        Skewer {
            owner: caster,
            team,
            dir,
            distance_left,
            speed_per_tick: per_tick(rules::units(speed)),
            radius: self.ab_aoe(caster, data, "skewer_radius", level),
            tree_radius: self.ab_aoe(caster, data, "tree_radius", level),
            base_damage: self.ab_int(caster, data, "skewer_damage", level),
            damage_distance_pct: self.ab_int(caster, data, "damage_distance_pct", level),
            slow_pct: self.ab_int(caster, data, "slow_pct", level).clamp(0, 100) as i16,
            slow_ticks: self.ab_ticks(caster, data, "slow_duration", level).max(1),
            tree_hit_damage: self.ab_int(caster, data, "tree_hit_damage", level),
            cliff_hit_damage: self.ab_int(caster, data, "cliff_hit_damage", level),
            terrain_cd_ticks: self
                .ab_ticks(caster, data, "terrain_hit_cooldown", level)
                .min(u32::from(u16::MAX)) as u16,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            terrain_cd_left: 0,
            last_tier: self.ground.tier(from),
            passengers: Vec::new(),
        }
    }

    fn finish_owned_skewers(&mut self, owner: Entity, deal_damage: bool) {
        let owned: Vec<_> = self
            .magnataur
            .skewers
            .extract_if(.., |skewer| skewer.owner == owner)
            .collect();
        for skewer in owned {
            self.finish_skewer(&skewer, deal_damage);
        }
    }

    /// D — Horn Toss (Scepter): tosses enemies in front of Magnus to behind him with airborne
    /// stun, landing Magical damage, stun, and 100% slow. BKB'd enemies still take Magical damage.
    pub(crate) fn cast_horn_toss(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let (Some(t), Some(side)) = (
            self.transform.get(caster).copied(),
            self.team.get(caster).copied(),
        ) else {
            return false;
        };
        let data = &MAGNATAUR_HORN_TOSS;
        let radius = self.ab_int(caster, data, "radius", level);
        let damage = self.ab_int(caster, data, "damage", level);
        let air_ticks = self
            .ab_ticks(caster, data, "air_duration", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stun_ticks = self.ab_ticks(caster, data, "stun_duration", level).max(1);
        let slow_pct = self
            .ab_int(caster, data, "horn_toss_slow_pct", level)
            .clamp(0, 100) as i16;
        let slow_ticks = self.ab_ticks(caster, data, "slow_duration", level).max(1);
        let pull_offset = rules::units(self.ab_int(caster, data, "pull_offset", level));
        let dest_offset = rules::units(self.ab_int(caster, data, "destination_offset", level));
        let pull_angle = self.ab_int(caster, data, "pull_angle", level);
        let half_angle = ((i64::from(pull_angle) * 65536) / 720).clamp(0, 32768) as u16;
        let origin = point_ahead(t.pos, t.facing, pull_offset);
        let behind = Angle {
            brads: t.facing.brads.wrapping_add(32768),
        };
        let landing = bota_core::clamp_to_map(point_ahead(t.pos, behind, dest_offset));
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        // Include debuff-immune enemies for the damage-only hit.
        for target in self.enemies_in_radius(caster, origin, radius, true) {
            let Some(from) = self.pos(target) else {
                continue;
            };
            let in_cone = from == t.pos
                || from.within(t.pos, pull_offset)
                || facing_gap(t.facing, facing_towards(t.pos, from)) <= half_angle;
            if in_cone {
                self.launch_horn_toss(HornToss {
                    target,
                    owner: caster,
                    team: side,
                    from,
                    to: landing,
                    damage,
                    damage_amp_bp,
                    stun_ticks,
                    slow_pct,
                    slow_ticks,
                    total_ticks: air_ticks,
                    elapsed: 0,
                });
            }
        }
        true
    }

    fn launch_horn_toss(&mut self, toss: HornToss) {
        let victim = toss.target;
        if self.is_debuff_immune(victim)
            || self
                .stats
                .get(victim)
                .is_some_and(|s| s.spell_immune || s.forced_move_immune)
        {
            self.push_hit_with_amp(
                Some(toss.owner),
                victim,
                toss.damage,
                Dk::Magical,
                toss.damage_amp_bp,
                Some(Inflictor::Ability(Ab::HORN_TOSS)),
            );
            return;
        }
        if self.magnataur.horn_tosses.len() >= MAX_HORN_TOSSES {
            let evicted = self.magnataur.horn_tosses.remove(0);
            self.land_horn_toss(evicted);
        }
        self.magnataur.horn_tosses.retain(|ht| ht.target != victim);
        self.forget_walk(victim);
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::MAGNATAUR_HORN_TOSS,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(toss.owner),
            Ab::HORN_TOSS,
            Some(u32::from(toss.total_ticks) + 1),
        );
        self.refresh_stats_of(victim);
        self.magnataur.horn_tosses.push(toss);
    }

    /// R — Reverse Polarity: BKB-piercing AoE pull in front of Magnus, stun, and Magical damage.
    /// With L15R talent, grants +14 all stats per enemy hero hit for 20s.
    pub(crate) fn cast_reverse_polarity(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(t) = self.transform.get(caster).copied() else {
            return false;
        };
        let data = &MAGNATAUR_REVERSE_POLARITY;
        let pull_radius = self.ab_int(caster, data, "pull_radius", level);
        let damage = self.ab_int(caster, data, "polarity_damage", level);
        let stun_ticks = self
            .ab_ticks(caster, data, "hero_stun_duration", level)
            .max(1);
        let stat_dur = self.ab_ticks(caster, data, "stat_buff_duration", level);
        let stats_per_stack = self.ab_int(caster, data, "stats_per_stack", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let pull_spot = bota_core::clamp_to_map(point_ahead(
            t.pos,
            t.facing,
            rules::units(RP_PULL_FRONT_OFFSET),
        ));

        let mut heroes_hit: u16 = 0;
        for victim in self.enemies_in_radius(caster, t.pos, pull_radius, true) {
            if self.is_hero(victim) && !self.wears_illusion(victim) {
                heroes_hit = heroes_hit.saturating_add(1);
            }
            self.pull_and_stun_with_reverse_polarity(caster, victim, pull_spot, stun_ticks);
            self.push_hit_with_amp(
                Some(caster),
                victim,
                damage,
                Dk::Magical,
                amp,
                Some(Inflictor::Ability(Ab::REVERSE_POLARITY)),
            );
        }
        self.grant_reverse_polarity_stats(caster, heroes_hit, stats_per_stack, stat_dur);
        true
    }

    fn pull_and_stun_with_reverse_polarity(
        &mut self,
        caster: Entity,
        victim: Entity,
        pull_spot: Vec2,
        stun_ticks: u32,
    ) {
        if !self.stats.get(victim).is_some_and(|s| s.forced_move_immune) {
            let landing = self.resolve_landing_for(victim, pull_spot).at;
            if let Some(vt) = self.transform.get_mut(victim) {
                vt.pos = landing;
            }
            self.forget_walk(victim);
        }
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::MAGNATAUR_RP_STUN,
                dispel: CoreDispel::Strong,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(caster),
            Ab::REVERSE_POLARITY,
            Some(stun_ticks),
        );
        self.refresh_stats_of(victim);
    }

    fn grant_reverse_polarity_stats(
        &mut self,
        caster: Entity,
        heroes_hit: u16,
        stats_per_stack: i32,
        duration: u32,
    ) {
        if heroes_hit == 0 || stats_per_stack <= 0 || duration == 0 {
            return;
        }
        let per = stats_per_stack.clamp(0, i32::from(i16::MAX)) as i16;
        self.apply_ability_mod(
            caster,
            Mk::Stacks {
                effect: Ef::MAGNATAUR_RP_STATS,
                dispel: CoreDispel::Basic,
                stacks: heroes_hit,
                max_stacks: 10,
                per_stack: StatDelta {
                    str_delta: per,
                    agi_delta: per,
                    int_delta: per,
                    ..StatDelta::ZERO
                },
            },
            Some(caster),
            Ab::REVERSE_POLARITY,
            Some(duration),
        );
        self.refresh_stats_of(caster);
    }

    pub(crate) fn tick_magnataur(&mut self) {
        if self.magnataur.is_empty() {
            return;
        }
        self.tick_magnus_shockwaves();
        self.tick_shockwave_pulls();
        self.tick_skewers();
        self.tick_horn_tosses();
    }

    fn tick_magnus_shockwaves(&mut self) {
        let mut waves = std::mem::take(&mut self.magnataur.waves);
        waves.retain_mut(|wave| self.tick_shockwave(wave));
        self.magnataur.waves = waves;
    }

    fn tick_shockwave(&mut self, wave: &mut Shockwave) -> bool {
        let prev = wave.pos;
        if wave.returning {
            let goal = self.pos(wave.owner).unwrap_or(wave.origin);
            wave.dir = unit_direction(prev, goal, Angle::default());
            let rem = Fixed {
                raw: isqrt64((goal - prev).length_squared()) as i32,
            };
            wave.distance_left = rem;
        }
        let step = wave.speed_per_tick.min(wave.distance_left);
        let next = bota_core::clamp_to_map(step_in_direction(prev, wave.dir, step));
        wave.pos = next;
        wave.distance_left = Fixed {
            raw: wave.distance_left.raw.saturating_sub(step.raw).max(0),
        };

        let victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                !wave.hit.contains(&e)
                    && self.valid_area_enemy(wave.team, e, true)
                    && self.pos(e).is_some_and(|p| {
                        let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                        let r = i64::from(rules::units(wave.width).raw + hull.raw);
                        segment_distance_squared(p, prev, next) <= r * r
                    })
            })
            .collect();

        for victim in victims {
            wave.hit.push(victim);
            self.hit_with_shockwave(wave, victim);
        }
        if wave.distance_left > Fixed::ZERO {
            return true;
        }
        if wave.returning || wave.return_damage_pct <= 0 {
            return false;
        }

        wave.returning = true;
        wave.hit.clear();
        wave.damage = wave.damage * wave.return_damage_pct / 100;
        let goal = self.pos(wave.owner).unwrap_or(wave.origin);
        wave.distance_left = Fixed {
            raw: isqrt64((goal - wave.pos).length_squared()) as i32,
        };
        wave.distance_left > Fixed::ZERO
    }

    fn hit_with_shockwave(&mut self, wave: &Shockwave, victim: Entity) {
        self.push_hit_with_amp(
            Some(wave.owner),
            victim,
            wave.damage,
            Dk::Magical,
            wave.damage_amp_bp,
            Some(Inflictor::Ability(Ab::SHOCKWAVE)),
        );
        if !self.alive(victim)
            || self.is_debuff_immune(victim)
            || self.stats.get(victim).is_some_and(|s| s.spell_immune)
        {
            return;
        }
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::MAGNATAUR_SHOCKWAVE,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -wave.slow_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(wave.owner),
            Ab::SHOCKWAVE,
            Some(wave.slow_ticks),
        );
        self.refresh_stats_of(victim);
        self.start_shockwave_pull(wave, victim);
    }

    fn start_shockwave_pull(&mut self, wave: &Shockwave, victim: Entity) {
        if self.stats.get(victim).is_some_and(|s| s.forced_move_immune) {
            return;
        }
        let Some(from) = self.pos(victim) else {
            return;
        };
        let scale = self.solid_core_knockback_scale_pct(victim);
        let pull_distance = wave.pull_distance * scale / 100;
        if pull_distance <= 0 {
            return;
        }

        let goal = self.pos(wave.owner).unwrap_or(wave.origin);
        let direction = unit_direction(from, goal, Angle::default());
        let distance = rules::units(pull_distance);
        let aim = bota_core::clamp_to_map(step_in_direction(from, direction, distance));
        let speed_per_tick = Fixed {
            raw: (i64::from(distance.raw) / i64::from(wave.pull_ticks.max(1))).max(1) as i32,
        };
        if self.magnataur.pulls.len() >= MAX_SHOCKWAVE_PULLS {
            self.magnataur.pulls.remove(0);
        }
        self.magnataur.pulls.retain(|pull| pull.target != victim);
        self.magnataur.pulls.push(ShockwavePull {
            target: victim,
            aim,
            speed_per_tick,
            ticks_left: wave.pull_ticks.min(u32::from(u16::MAX)) as u16,
        });
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::MAGNATAUR_SHOCKWAVE_PULL,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(wave.owner),
            Ab::SHOCKWAVE,
            Some(wave.pull_ticks),
        );
    }

    fn tick_shockwave_pulls(&mut self) {
        let pulls = std::mem::take(&mut self.magnataur.pulls);
        let mut kept = Vec::with_capacity(pulls.len());
        for mut pull in pulls {
            if !self.alive(pull.target) || pull.ticks_left == 0 {
                continue;
            }
            let Some(pos) = self.pos(pull.target) else {
                continue;
            };
            let next = move_towards(pos, pull.aim, pull.speed_per_tick);
            pull.ticks_left = pull.ticks_left.saturating_sub(1);
            let final_pos = if pull.ticks_left == 0 || next == pull.aim {
                self.resolve_landing_for(pull.target, next).at
            } else {
                next
            };
            if let Some(t) = self.transform.get_mut(pull.target) {
                t.pos = final_pos;
            }
            self.forget_walk(pull.target);
            if pull.ticks_left > 0 && next != pull.aim {
                kept.push(pull);
            }
        }
        self.magnataur.pulls = kept;
    }

    fn tick_skewers(&mut self) {
        let mut skewers = std::mem::take(&mut self.magnataur.skewers);
        skewers.retain_mut(|skewer| {
            if self.tick_skewer(skewer) {
                return true;
            }
            self.finish_skewer(skewer, true);
            false
        });
        self.magnataur.skewers = skewers;
    }

    fn tick_skewer(&mut self, skewer: &mut Skewer) -> bool {
        if !self.alive(skewer.owner)
            || self.held(skewer.owner)
            || self.feared(skewer.owner)
            || self.hexed(skewer.owner)
            || self.push.contains(skewer.owner)
        {
            return false;
        }
        let Some(prev) = self.pos(skewer.owner) else {
            return false;
        };
        let step = skewer.speed_per_tick.min(skewer.distance_left);
        let next = bota_core::clamp_to_map(step_in_direction(prev, skewer.dir, step));
        skewer.distance_left = Fixed {
            raw: skewer.distance_left.raw.saturating_sub(step.raw).max(0),
        };
        if let Some(t) = self.transform.get_mut(skewer.owner) {
            t.pos = next;
        }
        self.forget_walk(skewer.owner);

        // Felling a tree emits an event, which records the contact used by Shard.
        let event_count = self.events.len();
        self.fell_trees_along(prev, next, skewer.tree_radius, skewer.owner);
        let hit_tree = self.events.len() > event_count;
        let new_tier = self.ground.tier(next);
        let hit_cliff = new_tier != skewer.last_tier;
        skewer.last_tier = new_tier;

        self.move_skewer_passengers(skewer, next, step);
        self.apply_skewer_terrain_damage(skewer, hit_tree, hit_cliff);
        skewer.distance_left > Fixed::ZERO
    }

    fn move_skewer_passengers(&mut self, skewer: &mut Skewer, next: Vec2, step: Fixed) {
        // Pick up enemy heroes within skewer_radius.
        let pickup_r = rules::units(skewer.radius);
        let new_victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                e != skewer.owner
                    && self.is_hero(e)
                    && self.valid_area_enemy(skewer.team, e, false)
                    && !skewer.passengers.iter().any(|p| p.unit == e)
                    && !self.stats.get(e).is_some_and(|s| s.forced_move_immune)
                    && self.pos(e).is_some_and(|p| {
                        let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                        p.within(next, pickup_r + hull)
                    })
            })
            .collect();
        for v in new_victims {
            skewer.passengers.push(SkewerPassenger {
                unit: v,
                dragged: Fixed::ZERO,
            });
        }

        // Drag all passengers in front of Magnus.
        let drag_pos = bota_core::clamp_to_map(step_in_direction(
            next,
            skewer.dir,
            rules::units(SKEWER_DRAG_OFFSET),
        ));
        skewer.passengers.retain(|p| self.alive(p.unit));
        for p in &mut skewer.passengers {
            p.dragged = Fixed {
                raw: p.dragged.raw.saturating_add(step.raw),
            };
            if let Some(vt) = self.transform.get_mut(p.unit) {
                vt.pos = drag_pos;
            }
            self.forget_walk(p.unit);
            self.apply_ability_mod(
                p.unit,
                Mk::StatMod {
                    effect: Ef::MAGNATAUR_SKEWER_IMPACT,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED,
                },
                Some(skewer.owner),
                Ab::SKEWER,
                Some(2),
            );
        }
    }

    fn apply_skewer_terrain_damage(
        &mut self,
        skewer: &mut Skewer,
        hit_tree: bool,
        hit_cliff: bool,
    ) {
        if skewer.terrain_cd_left > 0 {
            skewer.terrain_cd_left = skewer.terrain_cd_left.saturating_sub(1);
            return;
        }
        if skewer.passengers.is_empty() {
            return;
        }
        let bonus = if hit_cliff && skewer.cliff_hit_damage > 0 {
            skewer.cliff_hit_damage
        } else if hit_tree && skewer.tree_hit_damage > 0 {
            skewer.tree_hit_damage
        } else {
            return;
        };
        for passenger in &skewer.passengers {
            self.push_hit_with_amp(
                Some(skewer.owner),
                passenger.unit,
                bonus,
                Dk::Magical,
                skewer.damage_amp_bp,
                Some(Inflictor::Ability(Ab::SKEWER)),
            );
        }
        skewer.terrain_cd_left = skewer.terrain_cd_ticks;
    }

    fn finish_skewer(&mut self, sk: &Skewer, deal_damage: bool) {
        if self.alive(sk.owner)
            && let Some(pos) = self.pos(sk.owner)
        {
            let landed = self.resolve_landing_for(sk.owner, pos).at;
            if let Some(t) = self.transform.get_mut(sk.owner) {
                t.pos = landed;
            }
        }
        for p in &sk.passengers {
            if !self.alive(p.unit) {
                continue;
            }
            if let Some(pos) = self.pos(p.unit) {
                let landed = self.resolve_landing_for(p.unit, pos).at;
                if let Some(t) = self.transform.get_mut(p.unit) {
                    t.pos = landed;
                }
            }
            self.remove_modifiers_where(p.unit, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::MAGNATAUR_SKEWER_IMPACT
            });
            if deal_damage {
                let dist_bonus = (i64::from(p.dragged.to_int()) * i64::from(sk.damage_distance_pct)
                    / 100)
                    .clamp(0, i64::from(i32::MAX)) as i32;
                let total_dmg = sk.base_damage.saturating_add(dist_bonus);
                self.push_hit_with_amp(
                    Some(sk.owner),
                    p.unit,
                    total_dmg,
                    Dk::Magical,
                    sk.damage_amp_bp,
                    Some(Inflictor::Ability(Ab::SKEWER)),
                );
                if !self.is_debuff_immune(p.unit)
                    && !self.stats.get(p.unit).is_some_and(|s| s.spell_immune)
                {
                    self.apply_ability_mod(
                        p.unit,
                        Mk::StatMod {
                            effect: Ef::MAGNATAUR_SKEWER_SLOW,
                            dispel: CoreDispel::Basic,
                            stackable: false,
                            delta: StatDelta {
                                move_speed_pct: -sk.slow_pct,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                        },
                        Some(sk.owner),
                        Ab::SKEWER,
                        Some(sk.slow_ticks),
                    );
                }
            }
            self.refresh_stats_of(p.unit);
        }
    }

    fn tick_horn_tosses(&mut self) {
        let tosses = std::mem::take(&mut self.magnataur.horn_tosses);
        let mut kept = Vec::with_capacity(tosses.len());
        for mut ht in tosses {
            if !self.alive(ht.target) {
                continue;
            }
            ht.elapsed = ht.elapsed.saturating_add(1);
            let dur = i64::from(ht.total_ticks.max(1));
            let age = i64::from(ht.elapsed.min(ht.total_ticks));
            let interp = |a: Fixed, b: Fixed| Fixed {
                raw: (i64::from(a.raw) + (i64::from(b.raw) - i64::from(a.raw)) * age / dur) as i32,
            };
            let next = Vec2 {
                x: interp(ht.from.x, ht.to.x),
                y: interp(ht.from.y, ht.to.y),
            };
            if ht.elapsed >= ht.total_ticks {
                self.land_horn_toss(ht);
            } else {
                if let Some(t) = self.transform.get_mut(ht.target) {
                    t.pos = next;
                }
                self.forget_walk(ht.target);
                kept.push(ht);
            }
        }
        self.magnataur.horn_tosses = kept;
    }

    fn land_horn_toss(&mut self, ht: HornToss) {
        if !self.alive(ht.target) {
            return;
        }
        let landed = self.resolve_landing_for(ht.target, ht.to).at;
        if let Some(t) = self.transform.get_mut(ht.target) {
            t.pos = landed;
        }
        self.forget_walk(ht.target);
        self.push_hit_with_amp(
            Some(ht.owner),
            ht.target,
            ht.damage,
            Dk::Magical,
            ht.damage_amp_bp,
            Some(Inflictor::Ability(Ab::HORN_TOSS)),
        );
        if !self.is_debuff_immune(ht.target)
            && !self.stats.get(ht.target).is_some_and(|s| s.spell_immune)
        {
            self.apply_ability_mod(
                ht.target,
                Mk::StatMod {
                    effect: Ef::MAGNATAUR_HORN_TOSS,
                    dispel: CoreDispel::Strong,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED,
                },
                Some(ht.owner),
                Ab::HORN_TOSS,
                Some(ht.stun_ticks),
            );
            self.apply_ability_mod(
                ht.target,
                Mk::StatMod {
                    effect: Ef::MAGNATAUR_HORN_TOSS_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -ht.slow_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(ht.owner),
                Ab::HORN_TOSS,
                Some(ht.slow_ticks),
            );
            self.refresh_stats_of(ht.target);
        }
    }

    pub(crate) fn teardown_magnataur(&mut self, entity: Entity, full: bool) {
        self.magnataur.pulls.retain(|p| p.target != entity);
        self.magnataur.horn_tosses.retain(|ht| ht.target != entity);
        for sk in &mut self.magnataur.skewers {
            sk.passengers.retain(|p| p.unit != entity);
        }
        self.finish_owned_skewers(entity, !full);
        if full {
            self.magnataur.waves.retain(|w| w.owner != entity);
            let cancelled: Vec<_> = self
                .magnataur
                .horn_tosses
                .extract_if(.., |toss| toss.owner == entity)
                .collect();
            for toss in cancelled {
                self.remove_modifiers_where(toss.target, RemovalReason::Teardown, |held| {
                    held.kind.effect_id() == Ef::MAGNATAUR_HORN_TOSS && held.source == Some(entity)
                });
                self.refresh_stats_of(toss.target);
            }
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                matches!(
                    h.kind.effect_id(),
                    Ef::MAGNATAUR_EMPOWER
                        | Ef::MAGNATAUR_RP_STATS
                        | Ef::MAGNATAUR_SKEWER_IMPACT
                        | Ef::MAGNATAUR_HORN_TOSS
                )
            });
        }
    }
}

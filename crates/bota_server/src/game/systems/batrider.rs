//! Batrider (`npc_dota_hero_batrider`):
//! - Q — Sticky Napalm (`batrider_sticky_napalm`)
//! - W — Flamebreak (`batrider_flamebreak`)
//! - E — Firefly (`batrider_firefly`)
//! - Innate — Smoldering Resin (`batrider_smoldering_resin`)
//! - R — Flaming Lasso (`batrider_flaming_lasso`)

use bota_core::heroes::batrider::data::{
    BATRIDER_FIREFLY, BATRIDER_FLAMEBREAK, BATRIDER_FLAMING_LASSO, BATRIDER_SMOLDERING_RESIN,
    BATRIDER_STICKY_NAPALM,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, kind_def,
    move_towards, rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{Landed, RemovalReason, World};

const MAX_FLAMEBREAKS: usize = 32;
const MAX_FIREFLY_CASTS: usize = 512;
const MAX_FIREFLY_PATH: usize = 15 * r::TICKS_PER_SECOND as usize + 1;
const MAX_LASSOS: usize = 16;

/// One Flamebreak projectile in flight toward its explosion point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlamebreakShot {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
    pub amp_bp: i32,
}

state_hash!(FlamebreakShot {
    owner,
    team,
    level,
    pos,
    target,
    speed_per_tick,
    amp_bp
});

/// The burning path and values of one Firefly cast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FireflyTrail {
    pub owner: Entity,
    pub team: Team,
    pub path: Vec<Vec2>,
    pub radius: Fixed,
    pub tree_radius: i32,
    pub damage: i32,
    pub interval: u32,
    pub started: u32,
    pub duration: u32,
    pub amp_bp: i32,
    pub drawing: bool,
}

state_hash!(FireflyTrail {
    owner,
    team,
    path,
    radius,
    tree_radius,
    damage,
    interval,
    started,
    duration,
    amp_bp,
    drawing
});

/// One active Flaming Lasso drag (plus optional Scepter secondary tether).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlamingLasso {
    pub caster: Entity,
    pub primary: Entity,
    pub secondary: Option<Entity>,
    pub caster_prev: Vec2,
    pub drag_distance: i32,
    pub break_distance: i32,
    pub damage_left: i32,
    pub pulses_left: u32,
    pub tick_interval: u16,
    pub next_tick_in: u16,
    pub remaining_ticks: u32,
    pub amp_bp: i32,
}

state_hash!(FlamingLasso {
    caster,
    primary,
    secondary,
    caster_prev,
    drag_distance,
    break_distance,
    damage_left,
    pulses_left,
    tick_interval,
    next_tick_in,
    remaining_ticks,
    amp_bp
});

/// Match-scoped runtime state for Batrider's abilities; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatriderState {
    pub flamebreaks: Vec<FlamebreakShot>,
    pub firefly_trails: Vec<FireflyTrail>,
    pub lassos: Vec<FlamingLasso>,
}

impl StateHash for BatriderState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.flamebreaks.is_empty() {
            h.u8(0x20);
            self.flamebreaks.state_hash(h);
        }
        if !self.firefly_trails.is_empty() {
            h.u8(0x21);
            self.firefly_trails.state_hash(h);
        }
        if !self.lassos.is_empty() {
            h.u8(0x22);
            self.lassos.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for BatriderState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            flamebreaks: vec![FlamebreakShot {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                level: 3,
                pos: Vec2::ZERO,
                target: Vec2::ZERO,
                speed_per_tick: Fixed::ONE,
                amp_bp: r::NOMINAL_BP,
            }],
            firefly_trails: vec![FireflyTrail {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                path: vec![Vec2::ZERO],
                radius: r::units(250),
                tree_radius: 100,
                damage: 40,
                interval: 15,
                started: 1,
                duration: 450,
                drawing: true,
                amp_bp: r::NOMINAL_BP,
            }],
            lassos: vec![FlamingLasso {
                caster: crate::engine::Specimen::high(),
                primary: crate::engine::Specimen::low(),
                secondary: Some(crate::engine::Specimen::high()),
                caster_prev: Vec2::ZERO,
                drag_distance: 300,
                break_distance: 425,
                damage_left: 125,
                pulses_left: 6,
                tick_interval: 15,
                next_tick_in: 15,
                remaining_ticks: 90,
                amp_bp: r::NOMINAL_BP,
            }],
        }
    }
}

impl World {
    /// Applies `add_stacks` of Sticky Napalm from `caster` to `victim` at ability level index `lvl`.
    pub(crate) fn apply_sticky_napalm_stacks(
        &mut self,
        caster: Entity,
        victim: Entity,
        lvl: usize,
        add_stacks: u16,
    ) {
        if !self.alive(victim) || add_stacks == 0 {
            return;
        }
        let d = &BATRIDER_STICKY_NAPALM;
        let dur = self.ab_ticks(caster, d, "duration", lvl);
        let slow = self.ab_int(caster, d, "movement_speed_pct", lvl).max(0);
        let max_s = self.ab_int(caster, d, "max_stacks", lvl).max(1);
        let unlimited = self.ab_int(caster, d, "unlimited_stacks", lvl) > 0;
        let cap = if unlimited {
            u16::MAX
        } else {
            max_s.clamp(1, i32::from(u16::MAX)) as u16
        };
        let duration = dur;
        self.add_modifier_stacks(
            victim,
            Some(caster),
            Some(Inflictor::Ability(Ab::STICKY_NAPALM)),
            Ef::STICKY_NAPALM,
            CoreDispel::Basic,
            add_stacks,
            cap,
            StatDelta {
                move_speed_pct: -(slow as i16),
                ..StatDelta::ZERO
            },
            Some(duration),
        );
    }

    fn scale_napalm_damage(
        &self,
        caster: Entity,
        victim: Entity,
        lvl: usize,
        raw_damage: i32,
    ) -> i32 {
        let d = &BATRIDER_STICKY_NAPALM;
        let kind = self.kind.get(victim).copied();
        if kind == Some(UnitKind::Hero) {
            raw_damage
        } else if kind.is_some_and(|k| kind_def(k).structure) {
            let pct = self.ab_int(caster, d, "building_damage_pct", lvl).max(0);
            (raw_damage * pct) / 100
        } else {
            let pct = self.ab_int(caster, d, "creep_damage_pct", lvl).max(0);
            (raw_damage * pct) / 100
        }
    }

    /// Q — Sticky Napalm: coats enemies in radius with a stacking slow/damage-amp debuff
    /// and deals Magical application damage. Shard removes the stack cap and enables building damage.
    pub(crate) fn cast_sticky_napalm(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((_from, to, side)) =
            self.validate_point_cast(caster, Ab::STICKY_NAPALM, target, None)
        else {
            return false;
        };
        let d = &BATRIDER_STICKY_NAPALM;
        let radius = self.ab_int(caster, d, "radius", lvl);
        let stacks_per_cast = self.ab_int(caster, d, "stacks_per_cast", lvl).max(1) as u16;
        let app_dmg = self.ab_int(caster, d, "application_damage", lvl);
        let bldg_pct = self.ab_int(caster, d, "building_damage_pct", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let mut victims = self.enemies_in_radius(caster, to, radius, true);
        if bldg_pct > 0 {
            self.append_enemy_structures_in_radius(caster, side, to, radius, &mut victims);
        }
        for v in victims {
            self.apply_sticky_napalm_stacks(caster, v, lvl, stacks_per_cast);
            let dmg = self.scale_napalm_damage(caster, v, lvl, app_dmg);
            if dmg > 0 {
                self.push_piercing_spell_hit(
                    Some(caster),
                    Ab::STICKY_NAPALM_APPLICATION_DAMAGE,
                    v,
                    dmg,
                    Dk::Magical,
                    amp,
                );
            }
        }
        true
    }

    fn append_enemy_structures_in_radius(
        &self,
        caster: Entity,
        side: Team,
        center: Vec2,
        radius: i32,
        out: &mut Vec<Entity>,
    ) {
        let reach = self.widened_of(caster, radius);
        for other in self.entities.iter() {
            if !self.alive(other)
                || self.team.get(other).is_none_or(|&t| t == side)
                || !self.kind.get(other).is_some_and(|&k| kind_def(k).structure)
                || self
                    .stats
                    .get(other)
                    .is_none_or(|s| s.invulnerable || s.out_of_world)
            {
                continue;
            }
            let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
            if self
                .pos(other)
                .is_some_and(|p| p.within(center, reach + hull))
                && !out.contains(&other)
            {
                out.push(other);
            }
        }
    }

    /// W — Flamebreak: launches an explosive cocktail to the target point.
    pub(crate) fn cast_flamebreak(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::FLAMEBREAK, target, None)
        else {
            return false;
        };
        let speed = self
            .ab_int(caster, &BATRIDER_FLAMEBREAK, "speed", lvl)
            .max(1);
        if self.batrider.flamebreaks.len() >= MAX_FLAMEBREAKS {
            self.batrider.flamebreaks.remove(0);
        }
        self.batrider.flamebreaks.push(FlamebreakShot {
            owner: caster,
            team: side,
            level: lvl as u8,
            pos: from,
            target: to,
            speed_per_tick: Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32),
            amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        });
        true
    }

    fn apply_flamebreak_knockback(&mut self, shot: FlamebreakShot, victim: Entity) {
        if self.is_debuff_immune(victim) || !self.batrider_can_drag(victim) {
            return;
        }
        let Some(from) = self.pos(victim) else { return };
        let caster = shot.owner;
        let data = &BATRIDER_FLAMEBREAK;
        let level = usize::from(shot.level);
        let duration = self
            .ab_ticks(caster, data, "knockback_duration", level)
            .max(1);
        let height = self.ab_int(caster, data, "knockback_height", level);
        let distance = self.ab_aoe(caster, data, "knockback_distance", level);
        let resist = self.stats.get(victim).map_or(0, |s| s.knockback_resist_bp);
        let distance = distance * (r::NOMINAL_BP - resist).max(0) / r::NOMINAL_BP;
        let (dx, dy, _) = super::ground_wave::unit_dir_milli(shot.target, from, Angle::default());
        let aim = clamp_to_map(Vec2 {
            x: from.x + Fixed::from_ratio(dx * distance, 1000),
            y: from.y + Fixed::from_ratio(dy * distance, 1000),
        });
        self.push.insert(
            victim,
            crate::game::Push {
                source: caster,
                inflictor: Inflictor::Ability(Ab::FLAMEBREAK),
                team: shot.team,
                aim,
                speed: Fixed::ZERO,
                clear: from,
                effect: None,
                stuns: true,
                phase: crate::game::PushPhase::Arc {
                    from,
                    started: self.tick,
                    duration,
                    height,
                    tree_radius: 0,
                    landing: None,
                },
            },
        );
        self.apply_ability_mod(
            victim,
            Mk::Stunned,
            Some(caster),
            Ab::FLAMEBREAK,
            Some(duration),
        );
        self.forget_walk(victim);
    }

    fn explode_flamebreak(&mut self, shot: FlamebreakShot) {
        let d = &BATRIDER_FLAMEBREAK;
        let lvl = usize::from(shot.level);
        let caster = shot.owner;
        let radius = self.ab_int(caster, d, "explosion_radius", lvl);
        let dmg_impact = self.ab_int(caster, d, "damage_impact", lvl);
        let dps = self.ab_int(caster, d, "damage_per_second", lvl);
        let burn_dur = self.ab_ticks(caster, d, "damage_duration", lvl);
        let slow = self.ab_int(caster, d, "slow", lvl).max(0);
        let napalm_stacks = self.ab_int(caster, d, "napalm_stacks", lvl).max(0) as u16;
        let napalm_lvl = usize::from(self.carried_level(caster, Ab::STICKY_NAPALM).clamp(1, 4) - 1);

        for v in self.enemies_near_point(shot.team, shot.target, self.widened_of(caster, radius)) {
            if dmg_impact > 0 {
                self.push_piercing_spell_hit(
                    Some(caster),
                    Ab::FLAMEBREAK,
                    v,
                    dmg_impact,
                    Dk::Magical,
                    shot.amp_bp,
                );
            }
            if burn_dur > 0 && (dps > 0 || slow > 0) {
                let burn = Mk::Periodic {
                    effect: Ef::FLAMEBREAK_BURN,
                    dispel: CoreDispel::Basic,
                    interval_ticks: r::TICKS_PER_SECOND as u16,
                    amount: dps,
                    kind: Dk::Magical,
                    is_heal: false,
                    lethal: true,
                    since: self.tick,
                    delta: StatDelta {
                        move_speed_pct: -(slow as i16),
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(v, burn, Some(caster), Ab::FLAMEBREAK, Some(burn_dur));
            }
            self.apply_flamebreak_knockback(shot, v);
            if napalm_stacks > 0 && self.carried_level(caster, Ab::STICKY_NAPALM) > 0 {
                self.apply_sticky_napalm_stacks(caster, v, napalm_lvl, napalm_stacks);
            }
            self.refresh_stats_of(v);
        }
    }

    pub(crate) fn cast_firefly(&mut self, caster: Entity, lvl: usize) -> bool {
        let (Some(at), Some(&team)) = (self.pos(caster), self.team.get(caster)) else {
            return false;
        };
        if !self.alive(caster) || self.batrider.firefly_trails.len() >= MAX_FIREFLY_CASTS {
            return false;
        }
        let data = &BATRIDER_FIREFLY;
        let duration = self.ab_ticks(caster, data, "duration", lvl);
        assert!((duration as usize) < MAX_FIREFLY_PATH);
        let interval = self.ab_ticks(caster, data, "tick_interval", lvl).max(1);
        let tree_radius = self.ab_aoe(caster, data, "tree_radius", lvl);
        let trail = FireflyTrail {
            owner: caster,
            team,
            path: vec![at],
            radius: self.widened_of(caster, self.ab_int(caster, data, "radius", lvl)),
            tree_radius,
            damage: self.ab_int(caster, data, "damage_per_second", lvl) * interval as i32
                / r::TICKS_PER_SECOND as i32,
            interval,
            started: self.tick,
            duration,
            amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            drawing: true,
        };
        for other in &mut self.batrider.firefly_trails {
            if other.owner == caster {
                other.drawing = false;
            }
        }
        self.batrider.firefly_trails.push(trail);
        self.fell_trees_along(at, at, tree_radius, caster);
        let buff = Mk::StatMod {
            effect: Ef::FIREFLY,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: self.ab_int(caster, data, "movement_speed_pct_total", lvl) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::FLYING.and(ModFlags::FREE_PATHING),
        };
        self.apply_ability_mod(caster, buff, Some(caster), Ab::FIREFLY, Some(duration));
        self.refresh_stats_of(caster);
        true
    }

    fn find_scepter_lasso_secondary(
        &self,
        caster: Entity,
        primary: Entity,
        center: Vec2,
        grab_r: i32,
    ) -> Option<Entity> {
        if grab_r <= 0 {
            return None;
        }
        self.enemies_in_radius(caster, center, grab_r, true)
            .into_iter()
            .filter(|&e| e != primary && self.kind.get(e) == Some(&UnitKind::Hero))
            .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| p.distance_squared(center)))
    }

    /// R — Flaming Lasso: BKB-piercing stun dragging the target behind Batrider.
    /// Scepter also tethers the closest secondary enemy hero within `grab_radius_scepter`.
    pub(crate) fn cast_flaming_lasso(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::FLAMING_LASSO, target, None, false)
        else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, Ab::FLAMING_LASSO, true)
        {
            return true;
        }
        if !self.batrider_can_drag(uc.target) || self.is_out_of_world(caster) {
            return false;
        }
        if !self.grimstroke.duplicating_soulbind || self.item_wave_c.reflecting {
            self.end_lassos_where(|lasso| lasso.caster == caster);
        } else if self.lasso_already_holds(caster, uc.target) {
            return true;
        }
        if self.batrider.lassos.len() >= MAX_LASSOS {
            let oldest = self.batrider.lassos.remove(0);
            self.release_lasso(oldest);
        }
        let data = &BATRIDER_FLAMING_LASSO;
        let duration = self.ab_ticks(caster, data, "duration", lvl).max(1);
        let interval = self.ab_ticks(caster, data, "tick_rate", lvl).max(1);
        let secondary = self
            .find_scepter_lasso_secondary(
                caster,
                uc.target,
                uc.to,
                self.ab_int(caster, data, "grab_radius_scepter", lvl),
            )
            .filter(|&unit| {
                self.batrider_can_drag(unit) && !self.lasso_already_holds(caster, unit)
            });
        self.wear_lasso(
            caster,
            caster,
            Ef::FLAMING_LASSO_SELF,
            ModFlags::DISARMED,
            duration,
        );
        for victim in [Some(uc.target), secondary].into_iter().flatten() {
            self.wear_lasso(
                caster,
                victim,
                Ef::FLAMING_LASSO,
                ModFlags::STUNNED,
                duration,
            );
        }
        let mut lasso = FlamingLasso {
            caster,
            primary: uc.target,
            secondary,
            caster_prev: uc.from,
            drag_distance: self.ab_int(caster, data, "drag_distance", lvl),
            break_distance: self.ab_int(caster, data, "break_distance", lvl),
            damage_left: self.ab_int(caster, data, "damage", lvl),
            pulses_left: duration.div_ceil(interval),
            tick_interval: interval as u16,
            next_tick_in: 0,
            remaining_ticks: duration,
            amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        };
        self.pulse_lasso(&mut lasso);
        self.batrider.lassos.push(lasso);
        true
    }

    fn wear_lasso(
        &mut self,
        caster: Entity,
        unit: Entity,
        effect: Ef,
        flags: ModFlags,
        duration: u32,
    ) {
        let dispel = if unit == caster {
            CoreDispel::No
        } else {
            CoreDispel::Strong
        };
        let modifier = Mk::StatMod {
            effect,
            dispel,
            stackable: false,
            delta: StatDelta::ZERO,
            flags,
        };
        self.apply_ability_mod(
            unit,
            modifier,
            Some(caster),
            Ab::FLAMING_LASSO,
            Some(duration),
        );
        self.refresh_stats_of(unit);
    }

    fn batrider_can_drag(&self, unit: Entity) -> bool {
        self.alive(unit)
            && !self.push.contains(unit)
            && !self.held_by_hook(unit)
            && self
                .stats
                .get(unit)
                .is_some_and(|s| !s.out_of_world && !s.forced_move_immune && !s.invulnerable)
    }

    fn place_dragged(&mut self, unit: Entity, at: Vec2) {
        if let Some(transform) = self.transform.get_mut(unit) {
            transform.pos = at;
        }
        self.forget_walk(unit);
    }

    fn lasso_already_holds(&self, caster: Entity, victim: Entity) -> bool {
        self.batrider.lassos.iter().any(|lasso| {
            lasso.caster == caster && (lasso.primary == victim || lasso.secondary == Some(victim))
        })
    }

    fn release_lasso(&mut self, lasso: FlamingLasso) {
        if self.entities.contains(lasso.caster)
            && !self
                .batrider
                .lassos
                .iter()
                .any(|other| other.caster == lasso.caster)
        {
            self.remove_modifiers_where(lasso.caster, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == Ef::FLAMING_LASSO_SELF
            });
            self.refresh_stats_of(lasso.caster);
        }
        for victim in [Some(lasso.primary), lasso.secondary].into_iter().flatten() {
            self.release_lasso_victim(lasso.caster, victim);
        }
    }

    fn release_lasso_victim(&mut self, caster: Entity, victim: Entity) {
        self.remove_modifiers_where(victim, RemovalReason::Removed, |h| {
            h.kind.effect_id() == Ef::FLAMING_LASSO && h.source == Some(caster)
        });
        self.refresh_stats_of(victim);
        if self.batrider_can_drag(victim)
            && let Some(at) = self.pos(victim)
        {
            let landing = self.resolve_landing_for(victim, at).at;
            self.place_dragged(victim, landing);
        }
    }

    fn end_lassos_where(&mut self, pred: impl Fn(&FlamingLasso) -> bool) {
        let mut ended = Vec::new();
        self.batrider.lassos.retain(|l| {
            if pred(l) {
                ended.push(*l);
                false
            } else {
                true
            }
        });
        for l in ended {
            self.release_lasso(l);
        }
    }

    /// Hooks into `land_strikes`: applies Smoldering Resin innate Magical DoT and
    /// L20R talent attack Sticky Napalm stacks.
    pub(crate) fn on_attack_landed_batrider(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if self.wears_illusion(by) || !self.alive(on) {
            return;
        }
        let on_kind = self.kind.get(on).copied();
        if on_kind.is_some_and(|k| k == UnitKind::Ward || k == UnitKind::Courier) {
            return;
        }
        let is_structure = on_kind.is_some_and(|k| kind_def(k).structure);
        if !is_structure && self.carried_level(by, Ab::SMOLDERING_RESIN) > 0 && !self.broken(by) {
            let d = &BATRIDER_SMOLDERING_RESIN;
            let total_ticks = self.ab_int(by, d, "total_ticks", 0).max(1) as u32;
            let tick_rate = self.ab_ticks(by, d, "tick_rate", 0).max(1);
            let tick_dmg = (blow.dealt * self.ab_int(by, d, "tick_attack_damage_pct", 0)) / 100;
            if tick_dmg > 0 {
                let burn = Mk::Periodic {
                    effect: Ef::SMOLDERING_RESIN,
                    dispel: CoreDispel::Basic,
                    interval_ticks: tick_rate as u16,
                    amount: tick_dmg,
                    kind: Dk::Magical,
                    is_heal: false,
                    lethal: true,
                    since: self.tick,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(
                    on,
                    burn,
                    Some(by),
                    Ab::SMOLDERING_RESIN,
                    Some(total_ticks * tick_rate + 1),
                );
            }
        }
        let napalm_lvl = self.carried_level(by, Ab::STICKY_NAPALM);
        if napalm_lvl > 0 {
            let idx = usize::from(napalm_lvl - 1).min(3);
            let d = &BATRIDER_STICKY_NAPALM;
            let on_atk = self.ab_int(by, d, "napalm_stacks_on_attack", idx);
            let bldg_pct = self.ab_int(by, d, "building_damage_pct", idx);
            if on_atk > 0 && (!is_structure || bldg_pct > 0) {
                self.apply_sticky_napalm_stacks(by, on, idx, on_atk as u16);
            }
        }
    }

    /// Hooks into `step_damage`: triggers Sticky Napalm bonus Magical damage on every
    /// non-reflected damage instance dealt by a caster to a Sticky Napalm victim.
    pub(crate) fn on_damage_batrider(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.reflected || blow.removal || blow.amount <= 0 || excludes_napalm(blow.inflictor)
            {
                continue;
            }
            let Some(by) = blow.source.filter(|&u| self.entities.contains(u)) else {
                continue;
            };
            let on = blow.target;
            if !self.alive(on) || self.is_debuff_immune(on) {
                continue;
            }
            let stacks = self
                .modifiers
                .get(on)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        Mk::Stacks {
                            effect: Ef::STICKY_NAPALM,
                            stacks,
                            ..
                        } if h.source == Some(by) && stacks > 0 => Some(stacks),
                        _ => None,
                    })
                })
                .unwrap_or(0);
            if stacks == 0 {
                continue;
            }
            let lvl = usize::from(self.carried_level(by, Ab::STICKY_NAPALM).clamp(1, 4) - 1);
            let per_stack = self.ab_int(by, &BATRIDER_STICKY_NAPALM, "damage", lvl);
            let bonus = self.scale_napalm_damage(by, on, lvl, i32::from(stacks) * per_stack);
            if bonus > 0 {
                let amp = self.outgoing_spell_amp_bp(Some(by), Dk::Magical);
                self.push_piercing_spell_hit(
                    Some(by),
                    Ab::STICKY_NAPALM,
                    on,
                    bonus,
                    Dk::Magical,
                    amp,
                );
            }
        }
    }

    fn tick_flamebreaks(&mut self) {
        if self.batrider.flamebreaks.is_empty() {
            return;
        }
        let shots = std::mem::take(&mut self.batrider.flamebreaks);
        let mut keep = Vec::with_capacity(shots.len());
        let mut exploded = Vec::new();
        for mut shot in shots {
            if shot.pos.within(shot.target, shot.speed_per_tick) {
                shot.pos = shot.target;
                exploded.push(shot);
            } else {
                shot.pos = move_towards(shot.pos, shot.target, shot.speed_per_tick);
                keep.push(shot);
            }
        }
        self.batrider.flamebreaks = keep;
        for shot in exploded {
            self.explode_flamebreak(shot);
        }
    }

    fn tick_firefly_trails(&mut self) {
        let mut trails = std::mem::take(&mut self.batrider.firefly_trails);
        trails.retain_mut(|trail| {
            let age = self.tick.saturating_sub(trail.started);
            if age > trail.duration {
                return false;
            }
            if trail.drawing
                && age > 0
                && self.alive(trail.owner)
                && let Some(at) = self.pos(trail.owner)
            {
                let previous = *trail.path.last().expect("Firefly starts with a point");
                if at != previous {
                    self.fell_trees_along(at, at, trail.tree_radius, trail.owner);
                    assert!(trail.path.len() < MAX_FIREFLY_PATH);
                    trail.path.push(at);
                }
            }
            if age > 0 && age.is_multiple_of(trail.interval) {
                self.pulse_firefly(trail);
            }
            age < trail.duration
        });
        self.batrider.firefly_trails = trails;
    }

    fn pulse_firefly(&mut self, trail: &FireflyTrail) {
        let mut victims = Vec::new();
        for &at in &trail.path {
            victims.extend(self.enemies_near_point(trail.team, at, trail.radius));
        }
        victims.sort_unstable();
        victims.dedup();
        for victim in victims {
            self.push_piercing_spell_hit(
                Some(trail.owner),
                Ab::FIREFLY,
                victim,
                trail.damage,
                Dk::Magical,
                trail.amp_bp,
            );
        }
    }

    fn lasso_holds(&self, lasso: &FlamingLasso, victim: Entity) -> bool {
        self.batrider_can_drag(victim)
            && self.modifiers.get(victim).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind.effect_id() == Ef::FLAMING_LASSO && h.source == Some(lasso.caster)
                })
            })
    }

    fn drag_lasso_victim(&mut self, victim: Entity, anchor: Vec2, distance: Fixed) {
        if let Some(at) = self.pos(victim)
            && !at.within(anchor, distance)
        {
            self.place_dragged(victim, clamp_to_map(move_towards(anchor, at, distance)));
        }
    }

    fn step_one_lasso(&mut self, lasso: &mut FlamingLasso) -> bool {
        let Some(at) = self.pos(lasso.caster) else {
            return false;
        };
        if !self.alive(lasso.caster)
            || self.is_out_of_world(lasso.caster)
            || !self.lasso_holds(lasso, lasso.primary)
            || !at.within(lasso.caster_prev, r::units(lasso.break_distance))
        {
            return false;
        }
        lasso.caster_prev = at;
        let drag = r::units(lasso.drag_distance);
        self.drag_lasso_victim(lasso.primary, at, drag);
        if let Some(secondary) = lasso.secondary {
            if self.lasso_holds(lasso, secondary)
                && let Some(anchor) = self.pos(lasso.primary)
            {
                self.drag_lasso_victim(secondary, anchor, drag);
            } else {
                self.release_lasso_victim(lasso.caster, secondary);
                lasso.secondary = None;
            }
        }
        lasso.remaining_ticks -= 1;
        lasso.next_tick_in -= 1;
        if lasso.next_tick_in == 0 && lasso.pulses_left > 0 {
            self.pulse_lasso(lasso);
        }
        lasso.remaining_ticks > 0
    }

    fn pulse_lasso(&mut self, lasso: &mut FlamingLasso) {
        let damage = lasso.damage_left / lasso.pulses_left as i32;
        lasso.damage_left -= damage;
        lasso.pulses_left -= 1;
        lasso.next_tick_in = lasso.tick_interval;
        for victim in [Some(lasso.primary), lasso.secondary].into_iter().flatten() {
            self.push_piercing_spell_hit(
                Some(lasso.caster),
                Ab::FLAMING_LASSO,
                victim,
                damage,
                Dk::Magical,
                lasso.amp_bp,
            );
        }
    }

    fn tick_lassos(&mut self) {
        if self.batrider.lassos.is_empty() {
            return;
        }
        let lassos = std::mem::take(&mut self.batrider.lassos);
        let mut keep = Vec::with_capacity(lassos.len());
        let mut ended = Vec::new();
        for mut lasso in lassos {
            if self.step_one_lasso(&mut lasso) {
                keep.push(lasso);
            } else {
                ended.push(lasso);
            }
        }
        self.batrider.lassos = keep;
        for l in ended {
            self.release_lasso(l);
        }
    }

    /// Per-tick update for Flamebreak projectiles, Firefly trails, and Flaming Lasso drags.
    pub(crate) fn tick_batrider(&mut self) {
        self.tick_flamebreaks();
        self.tick_firefly_trails();
        self.tick_lassos();
    }

    /// Cleans up Batrider runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_batrider(&mut self, entity: Entity, full: bool) {
        for trail in &mut self.batrider.firefly_trails {
            if trail.owner == entity {
                trail.drawing = false;
            }
        }
        self.end_lassos_where(|l| l.caster == entity || l.primary == entity);
        for lasso in &mut self.batrider.lassos {
            if lasso.secondary == Some(entity) {
                lasso.secondary = None;
            }
        }
        if full {
            self.batrider.flamebreaks.retain(|s| s.owner != entity);
            self.batrider.firefly_trails.retain(|t| t.owner != entity);
            self.remove_batrider_debuffs(entity);
        }
    }
    fn remove_batrider_debuffs(&mut self, entity: Entity) {
        let can_apply = self.abilities.get(entity).is_some_and(|book| {
            book.slots.iter().any(|slot| {
                matches!(
                    slot.id,
                    Ab::STICKY_NAPALM | Ab::SMOLDERING_RESIN | Ab::FLAMEBREAK
                )
            })
        });
        if !can_apply {
            return;
        }
        let targets = self.take_entity_snapshot();
        for &target in &targets {
            self.remove_modifiers_where(target, RemovalReason::Teardown, |held| {
                held.source == Some(entity)
                    && matches!(
                        held.kind.effect_id(),
                        Ef::STICKY_NAPALM | Ef::SMOLDERING_RESIN | Ef::FLAMEBREAK_BURN
                    )
            });
        }
        self.recycle_entity_snapshot(targets);
    }
}

fn excludes_napalm(inflictor: Option<Inflictor>) -> bool {
    match inflictor {
        Some(Inflictor::Ability(Ab::STICKY_NAPALM)) => true,
        Some(Inflictor::Item(item)) => bota_core::item_def(item).is_some_and(|data| {
            matches!(
                data.key,
                "item_radiance"
                    | "item_orb_of_venom"
                    | "item_orb_of_corrosion"
                    | "item_urn_of_shadows"
                    | "item_spirit_vessel"
                    | "item_blood_grenade"
                    | "item_cloak_of_flames"
            )
        }),
        _ => false,
    }
}

//! Batrider (`npc_dota_hero_batrider`):
//! - Q — Sticky Napalm (`batrider_sticky_napalm`)
//! - W — Flamebreak (`batrider_flamebreak`)
//! - E — Firefly (`batrider_firefly`)
//! - Innate — Smoldering Resin (`batrider_smoldering_resin`)
//! - R — Flaming Lasso (`batrider_flaming_lasso`)

use dotaoss_core::heroes::batrider::data::{
    BATRIDER_FIREFLY_V, BATRIDER_FLAMEBREAK_V, BATRIDER_FLAMING_LASSO_V,
    BATRIDER_SMOLDERING_RESIN_V, BATRIDER_STICKY_NAPALM_V,
};
use dotaoss_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, clamp_to_map, kind_def, move_towards,
    rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Period, Target,
    Team, UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::area_scratch::AreaTargets;
use crate::game::{
    AreaQuery, CastOrigin, HitEffect, Landed, Modifier, Pierce, RemovalReason, World,
};

const MAX_FIREFLY_CASTS: usize = 512;
/// Dota's Firefly burns for the first time the third tick after it is cast, a whole beat before
/// its half second interval first falls (`wsb_per1`: ticks 3, 18, 33, ... from the cast's own).
const FIREFLY_FIRST_PULSE_TICKS: u32 = 3;
const MAX_FIREFLY_PATH: usize = 15 * r::TICKS_PER_SECOND as usize + 1;
const MAX_LASSOS: usize = 16;

/// The burning path and values of one Firefly cast.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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
    pub drawing: bool,
}

impl FireflyTrail {
    /// Lengthens the path to `at`, giving up its oldest point once it is as long as any one flight.
    fn draw_to(&mut self, at: Vec2) {
        if self.path.len() + 1 >= MAX_FIREFLY_PATH {
            self.path.remove(0);
        }
        self.path.push(at);
    }
}

/// One active Flaming Lasso drag (plus optional Scepter secondary tether).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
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
    pub origin: CastOrigin,
}

impl FlamingLasso {
    fn holds(&self, victim: Entity) -> bool {
        self.primary == victim || self.secondary == Some(victim)
    }

    /// Lets go of `victim`: the lasso goes on with whoever else it holds. Whether there is anybody.
    fn let_go(&mut self, victim: Entity) -> bool {
        if self.secondary == Some(victim) {
            self.secondary = None;
        } else if self.primary == victim {
            let Some(other) = self.secondary.take() else {
                return false;
            };
            self.primary = other;
        }
        true
    }
}

/// Match-scoped runtime state for Batrider's abilities; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct BatriderState {
    pub firefly_trails: Vec<FireflyTrail>,
    pub lassos: Vec<FlamingLasso>,
}

impl BatriderState {
    pub fn is_idle(&self) -> bool {
        let Self {
            firefly_trails,
            lassos,
        } = self;
        firefly_trails.is_empty() && lassos.is_empty()
    }
}

impl StateHash for BatriderState {
    fn state_hash(&self, h: &mut Fnv) {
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

impl World {
    /// Coats `victim` in `stacks` more stacks of `caster`'s Sticky Napalm at ability level index
    /// `lvl`, and burns it for the damage of an application. The stacks come one by one and the
    /// burn with the last of them, which adds nothing to it yet.
    pub(crate) fn coat_in_sticky_napalm(
        &mut self,
        caster: Entity,
        victim: Entity,
        lvl: usize,
        stacks: u16,
    ) {
        let Some(before_the_last) = stacks.checked_sub(1) else {
            return;
        };
        self.add_sticky_napalm(caster, victim, lvl, before_the_last);
        let applied = self.lv_int(caster, &BATRIDER_STICKY_NAPALM_V.application_damage, lvl);
        let damage = self.scale_napalm_damage(caster, victim, lvl, applied);
        if damage > 0 {
            let bonus = self.sticky_napalm_bonus(caster, victim);
            self.push_hit_with_effect(
                Some(caster),
                victim,
                damage,
                Dk::Magical,
                HitEffect::StickyNapalmApplication { bonus },
                Some(Inflictor::Ability(Ab::STICKY_NAPALM_APPLICATION_DAMAGE)),
            );
        }
        self.add_sticky_napalm(caster, victim, lvl, 1);
    }

    /// Dota 7.42a (build 7029): a unit wears one Sticky Napalm. It stays its first caster's, whoever
    /// adds to it, and keeps the damage it had as a stack was added last.
    fn add_sticky_napalm(&mut self, caster: Entity, victim: Entity, lvl: usize, add: u16) {
        if !self.alive(victim) || add == 0 {
            return;
        }
        let worn = self
            .sticky_napalm_on(victim)
            .and_then(|(stacks, held)| Some((stacks, held.source?)))
            .filter(|&(_, source)| self.entities.contains(source));
        let (held_stacks, owner) = worn.unwrap_or((0, caster));
        let lvl = if owner == caster {
            lvl
        } else {
            self.sticky_napalm_rank(owner)
        };
        let d = &BATRIDER_STICKY_NAPALM_V;
        let cap = if self.lv_int(owner, &d.unlimited_stacks, lvl) > 0 {
            u16::MAX
        } else {
            let most = self.lv_int(owner, &d.max_stacks, lvl);
            most.clamp(1, i32::from(u16::MAX)) as u16
        };
        let coat = Mk::stacks_mod(
            Ef::STICKY_NAPALM,
            CoreDispel::Basic,
            held_stacks.saturating_add(add).min(cap),
            cap,
            self.laid_stat(Ef::STICKY_NAPALM, owner, lvl).delta,
        );
        let coat = Modifier::from_delta(
            coat,
            Some(owner),
            Some(Inflictor::Ability(Ab::STICKY_NAPALM)),
            Some(self.lv_ticks(owner, &d.duration, lvl)),
        )
        .with_cached_radius(Some(self.lv_int(owner, &d.damage, lvl)));
        self.put_stat_modifier(victim, coat);
    }

    fn sticky_napalm_on(&self, victim: Entity) -> Option<(u16, &Modifier)> {
        self.modifiers
            .get(victim)?
            .active()
            .find_map(|held| match held.kind {
                Mk::Stacks {
                    effect: Ef::STICKY_NAPALM,
                    stacks,
                    ..
                } => Some((stacks, held)),
                _ => None,
            })
    }

    fn sticky_napalm_rank(&self, caster: Entity) -> usize {
        usize::from(self.carried_level(caster, Ab::STICKY_NAPALM).clamp(1, 4) - 1)
    }

    fn scale_napalm_damage(
        &self,
        caster: Entity,
        victim: Entity,
        lvl: usize,
        raw_damage: i32,
    ) -> i32 {
        let d = &BATRIDER_STICKY_NAPALM_V;
        let kind = self.kind.get(victim).copied();
        if kind == Some(UnitKind::Hero) {
            raw_damage
        } else if kind.is_some_and(|k| kind_def(k).structure) {
            let pct = self.lv_int(caster, &d.building_damage_pct, lvl).max(0);
            (raw_damage * pct) / 100
        } else {
            let pct = self.lv_int(caster, &d.creep_damage_pct, lvl).max(0);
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
        let d = &BATRIDER_STICKY_NAPALM_V;
        let radius = self.lv_int(caster, &d.radius, lvl);
        let stacks_per_cast = self.lv_int(caster, &d.stacks_per_cast, lvl).max(1) as u16;
        let bldg_pct = self.lv_int(caster, &d.building_damage_pct, lvl);
        let mut victims =
            self.enemy_area_targets(caster, to, crate::game::Radius::aoe(radius), true);
        if bldg_pct > 0 {
            self.append_enemy_structures_in_radius(caster, side, to, radius, &mut victims);
        }
        for v in victims {
            self.coat_in_sticky_napalm(caster, v, lvl, stacks_per_cast);
        }
        true
    }

    fn append_enemy_structures_in_radius(
        &self,
        caster: Entity,
        side: Team,
        center: Vec2,
        radius: i32,
        out: &mut AreaTargets,
    ) {
        let reach = self.ability_reach(caster, Ab::FLAMEBREAK, radius);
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
            .lv_int(caster, &BATRIDER_FLAMEBREAK_V.speed, lvl)
            .max(1);
        self.spawn_point_tracking(
            caster,
            side,
            (from, to),
            speed,
            crate::game::PointSpell::Flamebreak { level: lvl as u8 },
        );
        true
    }

    fn apply_flamebreak_knockback(
        &mut self,
        caster: Entity,
        side: Team,
        at: Vec2,
        level: usize,
        victim: Entity,
    ) {
        if self.blocks_instant_effect(victim, false) || !self.batrider_can_drag(victim) {
            return;
        }
        let Some(from) = self.pos(victim) else { return };
        let data = &BATRIDER_FLAMEBREAK_V;
        let duration = self
            .lv_ticks(caster, &data.knockback_duration, level)
            .max(1);
        let height = self.lv_int(caster, &data.knockback_height, level);
        let distance = self.lv_aoe(caster, &data.knockback_distance, level);
        let (dx, dy, _) = super::ground_wave::unit_dir_milli(at, from, Angle::default());
        let aim = clamp_to_map(Vec2 {
            x: from.x + Fixed::from_ratio(dx * distance, 1000),
            y: from.y + Fixed::from_ratio(dy * distance, 1000),
        });
        let push = crate::game::Push {
            team: side,
            ..self
                .push_from(
                    caster,
                    Inflictor::Ability(Ab::FLAMEBREAK),
                    [from, aim],
                    Fixed::ZERO,
                )
                .in_arc(self.tick, duration, height, 0, None)
        };
        // Whoever it throws back goes on channelling.
        let push = crate::game::Push {
            kind: crate::game::PushKind::Displace,
            ..push
        };
        self.start_forced_motion(victim, push);
    }

    pub(super) fn explode_flamebreak(&mut self, caster: Entity, side: Team, at: Vec2, lvl: usize) {
        let d = &BATRIDER_FLAMEBREAK_V;
        let radius = self.lv_int(caster, &d.explosion_radius, lvl);
        let dmg_impact = self.lv_int(caster, &d.damage_impact, lvl);
        let dps = self.lv_int(caster, &d.damage_per_second, lvl);
        let burn_dur = self.lv_ticks(caster, &d.damage_duration, lvl);
        let slow = self.laid_stat(Ef::FLAMEBREAK_BURN, caster, lvl).delta;
        let napalm_stacks = self.lv_int(caster, &d.napalm_stacks, lvl).max(0) as u16;
        let napalm_lvl = self.sticky_napalm_rank(caster);

        for v in self.walking_area_targets(AreaQuery::enemies(
            side,
            at,
            self.ability_reach(caster, Ab::FLAMEBREAK, radius),
            Pierce::Bkb,
        )) {
            if dmg_impact > 0 {
                self.push_spell_hit(Some(caster), Ab::FLAMEBREAK, v, dmg_impact, Dk::Magical);
            }
            if burn_dur > 0 && (dps > 0 || slow.move_speed_bp < 0) {
                let burn = Mk::periodic(
                    Ef::FLAMEBREAK_BURN,
                    Period::SECOND,
                    dps,
                    Dk::Magical,
                    false,
                    true,
                    self.tick,
                    dotaoss_core::PeriodicStats::of(slow),
                    ModFlags::NONE,
                );
                self.apply_ability_mod(v, burn, Some(caster), Ab::FLAMEBREAK, Some(burn_dur));
            }
            self.apply_flamebreak_knockback(caster, side, at, lvl, v);
            if napalm_stacks > 0 && self.carried_level(caster, Ab::STICKY_NAPALM) > 0 {
                self.coat_in_sticky_napalm(caster, v, napalm_lvl, napalm_stacks);
            }
            self.ensure_stats(v);
        }
    }

    pub(crate) fn cast_firefly(&mut self, caster: Entity, lvl: usize) -> bool {
        let (Some(at), Some(&team)) = (self.pos(caster), self.team.get(caster)) else {
            return false;
        };
        if !self.alive(caster) || self.batrider.firefly_trails.len() >= MAX_FIREFLY_CASTS {
            return false;
        }
        let data = &BATRIDER_FIREFLY_V;
        let duration = self.lv_ticks(caster, &data.duration, lvl);
        assert!((duration as usize) < MAX_FIREFLY_PATH);
        let interval = self.lv_ticks(caster, &data.tick_interval, lvl).max(1);
        let tree_radius = self.lv_aoe(caster, &data.tree_radius, lvl);
        // Flown again, he goes on with the trail he draws, all of it as the new flight burns.
        let drawn = self
            .batrider
            .firefly_trails
            .iter_mut()
            .find(|trail| trail.owner == caster && trail.drawing)
            .map(|trail| std::mem::take(&mut trail.path));
        self.batrider
            .firefly_trails
            .retain(|trail| !trail.path.is_empty());
        let mut trail = FireflyTrail {
            owner: caster,
            team,
            path: drawn.unwrap_or_default(),
            radius: self.ability_reach(caster, Ab::FIREFLY, self.lv_int(caster, &data.radius, lvl)),
            tree_radius,
            damage: self.lv_int(caster, &data.damage_per_second, lvl) * interval as i32
                / r::TICKS_PER_SECOND as i32,
            interval,
            started: self.tick,
            duration,
            drawing: true,
        };
        trail.draw_to(at);
        self.batrider.firefly_trails.push(trail);
        self.fell_trees_along(at, at, tree_radius, caster);
        let buff = Mk::stat_mod(
            Ef::FIREFLY,
            self.laid_stat(Ef::FIREFLY, caster, lvl).delta,
            ModFlags::FLIES.and(ModFlags::FREE_PATHING),
        );
        self.apply_ability_stat_mod(caster, buff, Some(caster), Ab::FIREFLY, Some(duration));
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
        self.enemy_area_targets(caster, center, crate::game::Radius::aoe(grab_r), true)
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
        if !self.batrider_can_lasso(uc.target) || self.is_out_of_world(caster) {
            return false;
        }
        if self.lasso_already_holds(caster, uc.target) {
            if self.grimstroke.soulbound_copy.is_some() && !self.item_wave_c.reflecting {
                return true;
            }
            // Another cast leaves everybody but its own target in the lasso that holds them.
            self.batrider
                .lassos
                .retain_mut(|lasso| lasso.caster != caster || lasso.let_go(uc.target));
        }
        if self.batrider.lassos.len() >= MAX_LASSOS {
            let oldest = self.batrider.lassos.remove(0);
            self.release_lasso(oldest);
        }
        let data = &BATRIDER_FLAMING_LASSO_V;
        let duration = self.lv_ticks(caster, &data.duration, lvl).max(1);
        let interval = self.lv_ticks(caster, &data.tick_rate, lvl).max(1);
        let secondary = self
            .find_scepter_lasso_secondary(
                caster,
                uc.target,
                uc.to,
                self.lv_int(caster, &data.grab_radius_scepter, lvl),
            )
            .filter(|&unit| {
                self.batrider_can_lasso(unit) && !self.lasso_already_holds(caster, unit)
            });
        self.wear_lasso(
            caster,
            caster,
            Ef::FLAMING_LASSO_SELF,
            ModFlags::DISARMED,
            duration,
        );
        for victim in [Some(uc.target), secondary].into_iter().flatten() {
            // Flaming Lasso overrides active horizontal forced movement (e.g. Force Staff).
            self.push.remove(victim);
            self.horizontal_push.remove(victim);
            self.wear_lasso(
                caster,
                victim,
                Ef::FLAMING_LASSO,
                ModFlags::STUNNED.and(ModFlags::PHASED),
                duration,
            );
        }
        let mut lasso = FlamingLasso {
            caster,
            primary: uc.target,
            secondary,
            caster_prev: uc.from,
            drag_distance: self.lv_int(caster, &data.drag_distance, lvl),
            break_distance: self.lv_int(caster, &data.break_distance, lvl),
            damage_left: self.lv_int(caster, &data.damage, lvl),
            pulses_left: duration.div_ceil(interval),
            tick_interval: interval as u16,
            next_tick_in: 0,
            remaining_ticks: duration,
            origin: self.running_cast_origin(Some(caster)),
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
        let modifier = Mk::state(effect, flags);
        self.apply_ability_stat_mod(
            unit,
            modifier,
            Some(caster),
            Ab::FLAMING_LASSO,
            Some(duration),
        );
    }

    fn batrider_can_lasso(&self, unit: Entity) -> bool {
        self.alive(unit)
            && !self.held_by_hook(unit)
            && self
                .stats
                .get(unit)
                .is_some_and(|s| !s.out_of_world && !s.forced_move_immune && !s.invulnerable)
    }

    fn batrider_can_drag(&self, unit: Entity) -> bool {
        !self.push.contains(unit) && self.batrider_can_lasso(unit)
    }

    fn place_dragged(&mut self, unit: Entity, at: Vec2) {
        self.move_pushed_unit(unit, at);
        self.forget_walk(unit);
    }

    fn lasso_already_holds(&self, caster: Entity, victim: Entity) -> bool {
        self.batrider
            .lassos
            .iter()
            .any(|lasso| lasso.caster == caster && lasso.holds(victim))
    }

    fn release_lasso(&mut self, lasso: FlamingLasso) {
        if self.entities.contains(lasso.caster)
            && !self
                .batrider
                .lassos
                .iter()
                .any(|other| other.caster == lasso.caster)
        {
            self.remove_stat_modifiers_where(lasso.caster, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == Ef::FLAMING_LASSO_SELF
            });
        }
        for victim in [Some(lasso.primary), lasso.secondary].into_iter().flatten() {
            self.release_lasso_victim(lasso.caster, victim);
        }
    }

    fn release_lasso_victim(&mut self, caster: Entity, victim: Entity) {
        self.remove_stat_modifiers_where(victim, RemovalReason::Removed, |h| {
            h.kind.effect_id() == Ef::FLAMING_LASSO && h.source == Some(caster)
        });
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

    /// Hooks into `land_strikes`: applies Smoldering Resin innate Physical DoT and
    /// L20R talent attack Sticky Napalm stacks.
    pub(crate) fn on_attack_landed_batrider(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if !self.alive(on) {
            return;
        }
        let on_kind = self.kind.get(on).copied();
        if on_kind.is_some_and(|k| k == UnitKind::Ward || k == UnitKind::Courier) {
            return;
        }
        let is_structure = on_kind.is_some_and(|k| kind_def(k).structure);
        if !is_structure
            && self.carried_level(by, Ab::SMOLDERING_RESIN) > 0
            && self.passive_active(by, Ab::SMOLDERING_RESIN)
        {
            let d = &BATRIDER_SMOLDERING_RESIN_V;
            let total_ticks = self.lv_int(by, &d.total_ticks, 0).max(1) as u32;
            let tick_rate = self.lv_ticks(by, &d.tick_rate, 0).max(1);
            let tick_dmg = blow
                .dealt_damage
                .percent(self.lv_int(by, &d.tick_attack_damage_pct, 0));
            if tick_dmg > dotaoss_core::Damage::ZERO {
                let (tick_dmg, fraction) = crate::game::Modifier::split_damage_amount(tick_dmg);
                let burn = Mk::periodic(
                    Ef::SMOLDERING_RESIN,
                    period_of(tick_rate),
                    tick_dmg,
                    Dk::Physical,
                    false,
                    true,
                    self.tick,
                    dotaoss_core::PeriodicStats::ZERO,
                    ModFlags::NONE,
                );
                self.put_modifier(
                    on,
                    crate::game::Modifier::from_delta(
                        burn,
                        Some(by),
                        Some(Inflictor::Ability(Ab::SMOLDERING_RESIN)),
                        Some(total_ticks * tick_rate + 1),
                    )
                    .with_damage_fraction(fraction),
                );
            }
        }
        let napalm_lvl = self.carried_level(by, Ab::STICKY_NAPALM);
        if napalm_lvl > 0 && !self.wears_illusion(by) {
            let idx = usize::from(napalm_lvl - 1).min(3);
            let d = &BATRIDER_STICKY_NAPALM_V;
            let on_atk = self.lv_int(by, &d.napalm_stacks_on_attack, idx);
            let bldg_pct = self.lv_int(by, &d.building_damage_pct, idx);
            if on_atk > 0 && (!is_structure || bldg_pct > 0) {
                self.coat_in_sticky_napalm(by, on, idx, on_atk as u16);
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
            if !self.alive(on) || self.blocks_instant_effect(on, false) {
                continue;
            }
            let bonus = match blow.effect {
                HitEffect::StickyNapalmApplication { bonus } => bonus,
                _ => self.sticky_napalm_bonus(by, on),
            };
            if bonus > 0 {
                self.push_spell_hit(Some(by), Ab::STICKY_NAPALM, on, bonus, Dk::Magical);
            }
        }
    }

    fn sticky_napalm_bonus(&self, by: Entity, on: Entity) -> i32 {
        let Some((stacks, held)) = self
            .sticky_napalm_on(on)
            .filter(|(_, held)| held.source == Some(by))
        else {
            return 0;
        };
        let per_stack = self.modifiers.cached_radius(held).unwrap_or(0);
        let lvl = self.sticky_napalm_rank(by);
        self.scale_napalm_damage(by, on, lvl, i32::from(stacks) * per_stack)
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
                    trail.draw_to(at);
                }
            }
            if age
                .checked_sub(FIREFLY_FIRST_PULSE_TICKS)
                .is_some_and(|since_first| beats(since_first, period_of(trail.interval)))
            {
                self.pulse_firefly(trail);
            }
            age < trail.duration
        });
        self.batrider.firefly_trails = trails;
    }

    fn pulse_firefly(&mut self, trail: &FireflyTrail) {
        let mut victims = Vec::new();
        for &at in &trail.path {
            victims.extend(self.walking_area_targets(AreaQuery::enemies(
                trail.team,
                at,
                trail.radius,
                Pierce::Bkb,
            )));
        }
        victims.sort_unstable();
        victims.dedup();
        for victim in victims {
            self.push_spell_hit(
                Some(trail.owner),
                Ab::FIREFLY,
                victim,
                trail.damage,
                Dk::Magical,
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

    /// Constrain the victim against the caster's resolved position for this movement tick.
    pub(crate) fn constrain_lasso_positions(&mut self) {
        for index in 0..self.batrider.lassos.len() {
            let lasso = self.batrider.lassos[index];
            let Some(at) = self.pos(lasso.caster) else {
                continue;
            };
            if !self.lasso_holds(&lasso, lasso.primary)
                || !at.within(lasso.caster_prev, r::units(lasso.break_distance))
            {
                continue;
            }
            let distance = r::units(lasso.drag_distance);
            self.drag_lasso_victim(lasso.primary, at, distance);
            if let Some(secondary) = lasso
                .secondary
                .filter(|&unit| self.lasso_holds(&lasso, unit))
                && let Some(anchor) = self.pos(lasso.primary)
            {
                self.drag_lasso_victim(secondary, anchor, distance);
            }
        }
    }

    fn step_one_lasso(&mut self, lasso: &mut FlamingLasso) -> bool {
        let Some(at) = self.pos(lasso.caster) else {
            return false;
        };
        if !self.alive(lasso.caster)
            || self.is_out_of_world(lasso.caster)
            || !at.within(lasso.caster_prev, r::units(lasso.break_distance))
        {
            return false;
        }
        lasso.caster_prev = at;
        for victim in [lasso.secondary, Some(lasso.primary)].into_iter().flatten() {
            if self.lasso_holds(lasso, victim) {
                continue;
            }
            if !lasso.let_go(victim) {
                return false;
            }
            self.release_lasso_victim(lasso.caster, victim);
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
            self.push_late_spell_hit(
                lasso.origin,
                Some(lasso.caster),
                Ab::FLAMING_LASSO,
                victim,
                damage,
                Dk::Magical,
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
    #[inline(never)]
    pub(crate) fn tick_batrider(&mut self) {
        self.tick_firefly_trails();
        self.tick_lassos();
    }

    /// Cleans up Batrider runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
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
        Some(Inflictor::Item(item)) => dotaoss_core::item_def(item).is_some_and(|data| {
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

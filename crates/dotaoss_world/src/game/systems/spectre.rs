//! Spectre (`npc_dota_hero_spectre`): Spectral Dagger, Shadow Step, Dispersion,
//! Reality, Desolate (innate), and Haunt.

use dotaoss_core::heroes::spectre::SHADOW_STEP_START;
use dotaoss_core::heroes::spectre::data::SPECTRE_SPECTRAL_DAGGER;
use dotaoss_core::{
    ItemPotency, Laying, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, facing_towards,
    move_towards, point_ahead, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::{Entity, Specimen, StateHash, Table};
use crate::game::{AbilityBook, CastOrigin, Hit, Landed, Modifiers, UnitOrder, World};

use super::illusion::{IllusionLifetime, IllusionSpec};
use dotaoss_core::heroes::spectre::data::{
    SPECTRE_DESOLATE_V, SPECTRE_DISPERSION_V, SPECTRE_HAUNT_V, SPECTRE_REALITY_V,
    SPECTRE_SHADOW_STEP_V, SPECTRE_SPECTRAL_DAGGER_V,
};

pub(crate) const MAX_SPECTRAL_DAGGERS: usize = 16;
pub(crate) const MAX_SPECTRAL_PATHS: usize = 256;
pub(crate) const MAX_SPECTRAL_TRACKED: usize = 16;
pub(crate) const MAX_SPECTRE_ILLUSIONS: usize = 16;
const MAX_DAGGER_FLIGHT_TICKS: u32 = 10 * rules::TICKS_PER_SECOND;
const MAX_DAGGER_HITS: usize = 128;
const SPECTRE_ILLUSION_VISION: i32 = 400;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct SpectralDaggerFlight {
    pub caster: Entity,
    pub team: Team,
    pub ticks_left: u32,
    pub pos: Vec2,
    pub last_node: Vec2,
    pub target_unit: Option<Entity>,
    pub dest: Vec2,
    pub speed_per_tick: Fixed,
    pub damage: i32,
    pub dagger_radius: i32,
    pub path_radius: i32,
    pub path_duration: u32,
    pub vision_radius: i32,
    pub hero_path_duration: u32,
    pub bonus_ms_pct: i16,
    pub origin: CastOrigin,
    pub hit: Vec<Entity>,
}

impl SpectralDaggerFlight {
    fn node(&self, pos: Vec2) -> SpectralPathNode {
        SpectralPathNode {
            caster: self.caster,
            team: self.team,
            pos,
            radius: self.path_radius,
            vision_radius: self.vision_radius,
            bonus_ms_pct: self.bonus_ms_pct,
            ticks_left: self.path_duration,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct SpectralPathNode {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub radius: i32,
    pub vision_radius: i32,
    pub bonus_ms_pct: i16,
    pub ticks_left: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct SpectreIllusionEntry {
    pub owner: Entity,
    pub illusion: Entity,
    pub target: Entity,
    /// World units a second it still runs at to get to its target: Shadow Step's, which sets out
    /// from its caster. Zero once there.
    pub run_speed: i32,
    pub haunt: Option<HauntCast>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct HauntCast {
    serial: u32,
    used_reality: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct RealityFlight {
    pub caster: Entity,
    pub entry: SpectreIllusionEntry,
    pub start_pos: Vec2,
    pub dest_pos: Vec2,
    pub total_ticks: u16,
    pub elapsed_ticks: u16,
}

/// Active Spectre runtime state (Spectral Dagger flights, tracked trail targets,
/// dark path nodes, Shadow Step / Haunt illusions, and Reality flights).
/// Empty by default, contributing zero bytes to `StateHash` when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x76)]
pub struct SpectreState {
    pub(crate) daggers: Vec<SpectralDaggerFlight>,
    pub(crate) tracked: Vec<(Entity, Entity)>,
    pub(crate) paths: Vec<SpectralPathNode>,
    pub(crate) illusions: Vec<SpectreIllusionEntry>,
    pub(crate) reality_flights: Vec<RealityFlight>,
}

impl SpectreState {
    pub fn is_idle(&self) -> bool {
        self.daggers.is_empty()
            && self.tracked.is_empty()
            && self.paths.is_empty()
            && self.illusions.is_empty()
            && self.reality_flights.is_empty()
    }
}

/// Computes Spectre's active Dispersion reflection/reduction percentage (`0` when unlearned,
/// broken, or on an illusion). Shared by `hitting.rs` (pre-mitigation reduction) and
/// `on_damage_spectre` (AoE reflection).
pub(crate) fn dispersion_pct_of(
    book: Option<&AbilityBook>,
    modifiers: Option<&Modifiers>,
    is_illusion: bool,
    spell_immune: bool,
) -> u8 {
    if is_illusion {
        return 0;
    }
    let Some(book) = book else {
        return 0;
    };
    let Some(slot) = book
        .slots
        .iter()
        .find(|s| s.id == Ab::DISPERSION && s.level > 0)
    else {
        return 0;
    };
    let broken = modifiers.is_some_and(|m| crate::game::break_with_immunity(m, spell_immune));
    if broken {
        return 0;
    }
    let lvl = usize::from(slot.level - 1);
    let base = SPECTRE_DISPERSION_V
        .damage_reflection_pct
        .value
        .talented(lvl, |k| book.has_talent_key(k))
        .int()
        .clamp(0, 100);
    let boosted = modifiers.is_some_and(|m| {
        m.active()
            .any(|h| h.kind.effect_id() == Ef::DISPERSION_BOOST)
    });
    if boosted {
        let bonus_pct = SPECTRE_DISPERSION_V
            .activation_bonus_pct
            .value
            .talented(lvl, |k| k == "special_bonus_shard")
            .int()
            .max(0);
        (base * (100 + bonus_pct) / 100).clamp(0, 100) as u8
    } else {
        base as u8
    }
}

struct SpectreIllusionSpawn {
    at: Vec2,
    run_speed: i32,
    owner: Entity,
    target: Entity,
    dealt_bp: i32,
    taken_bp: i32,
    duration: u32,
    haunt: Option<HauntCast>,
    item_potency: ItemPotency,
    inflictor: Ab,
}

impl World {
    fn push_spectral_path_node(&mut self, node: SpectralPathNode) {
        if self.spectre.paths.len() >= MAX_SPECTRAL_PATHS {
            self.spectre.paths.remove(0);
        }
        self.spectre.paths.push(node);
    }

    fn resolve_dagger_aim(
        &self,
        caster: Entity,
        from: Vec2,
        target: Target,
    ) -> Option<(Option<Entity>, Vec2)> {
        let max_range = rules::units(
            self.reach_of(
                caster,
                SPECTRE_SPECTRAL_DAGGER
                    .cast_range
                    .first()
                    .copied()
                    .unwrap_or(1800),
            ),
        );
        match target {
            Target::Unit(wire) => {
                let cast = self.validate_unit_cast(
                    caster,
                    Ab::SPECTRAL_DAGGER,
                    Target::Unit(wire),
                    None,
                    false,
                )?;
                Some((Some(cast.target), cast.to))
            }
            Target::Pos(raw) => {
                let aim = if raw == from {
                    let facing = self
                        .transform
                        .get(caster)
                        .map_or(Angle::default(), |t| t.facing);
                    point_ahead(from, facing, max_range)
                } else {
                    point_ahead(from, facing_towards(from, raw), max_range)
                };
                Some((None, clamp_to_map(aim)))
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }

    /// Q — Spectral Dagger: throws a shadow dagger (point or unit target) leaving a dark path
    /// that grants phased unobstructed movement + bonus MS to caster and slows enemies.
    pub(crate) fn cast_spectral_dagger(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let (Some(from), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let Some((target_unit, dest)) = self.resolve_dagger_aim(caster, from, target) else {
            return false;
        };
        let speed = self
            .lv_int(caster, &SPECTRE_SPECTRAL_DAGGER_V.speed, lvl)
            .max(1);
        let path_radius = self.lv_int(caster, &SPECTRE_SPECTRAL_DAGGER_V.path_radius, lvl);
        let path_duration = self
            .lv_ticks(caster, &SPECTRE_SPECTRAL_DAGGER_V.dagger_path_duration, lvl)
            .max(1);
        let bonus_ms_pct = self
            .lv_int(caster, &SPECTRE_SPECTRAL_DAGGER_V.bonus_movespeed, lvl)
            .clamp(0, 100) as i16;
        let vision_radius = self.lv_aoe(caster, &SPECTRE_SPECTRAL_DAGGER_V.vision_radius, lvl);
        let flight = SpectralDaggerFlight {
            caster,
            team: side,
            ticks_left: MAX_DAGGER_FLIGHT_TICKS,
            pos: from,
            last_node: from,
            target_unit,
            dest,
            speed_per_tick: Fixed::from_ratio(speed, rules::TICKS_PER_SECOND as i32),
            damage: self.lv_int(caster, &SPECTRE_SPECTRAL_DAGGER_V.damage, lvl),
            dagger_radius: self.lv_int(caster, &SPECTRE_SPECTRAL_DAGGER_V.dagger_radius, lvl),
            path_radius,
            path_duration,
            vision_radius,
            hero_path_duration: self
                .lv_ticks(caster, &SPECTRE_SPECTRAL_DAGGER_V.hero_path_duration, lvl)
                .max(1),
            bonus_ms_pct,
            origin: self.running_cast_origin(Some(caster)),
            hit: Vec::new(),
        };
        self.push_spectral_path_node(flight.node(from));
        if self.spectre.daggers.len() >= MAX_SPECTRAL_DAGGERS {
            self.spectre.daggers.remove(0);
        }
        self.spectre.daggers.push(flight);
        true
    }

    fn spawn_spectre_illusion(&mut self, cfg: SpectreIllusionSpawn) -> Option<Entity> {
        let target_tf = self.transform.get(cfg.target).copied()?;
        let pos = clamp_to_map(cfg.at);
        let facing = facing_towards(pos, target_tf.pos);
        if self.spectre.illusions.len() >= MAX_SPECTRE_ILLUSIONS {
            let old = self.spectre.illusions.remove(0);
            self.despawn(old.illusion);
        }
        let ill = self.spawn_illusion(IllusionSpec {
            owner: cfg.owner,
            template_unit: cfg.owner,
            pos,
            facing,
            dealt_bp: cfg.dealt_bp,
            taken_bp: cfg.taken_bp,
            item_potency: cfg.item_potency,
            inflictor: Some(Inflictor::Ability(cfg.inflictor)),
            lifetime: IllusionLifetime::OnIllusion(cfg.duration),
            bounty_override: Some((0, 0)),
            copy_hp_mana: true,
        })?;
        self.set_order(
            ill,
            UnitOrder::Attack {
                target: cfg.target,
                last_seen: target_tf.pos,
            },
        );
        self.set_target(ill, cfg.target);
        self.spectre.illusions.push(SpectreIllusionEntry {
            owner: cfg.owner,
            illusion: ill,
            target: cfg.target,
            run_speed: cfg.run_speed,
            haunt: cfg.haunt,
        });
        Some(ill)
    }

    pub(crate) fn cast_shadow_step(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::SHADOW_STEP, target, None, false)
        else {
            return false;
        };
        self.summon_spectre_illusion(caster, cast.target, lvl, None);
        true
    }

    fn summon_spectre_illusion(
        &mut self,
        owner: Entity,
        target: Entity,
        lvl: usize,
        haunt: Option<HauntCast>,
    ) {
        let (ability, duration, effectiveness, outgoing, incoming) = if haunt.is_some() {
            let haunt = &SPECTRE_HAUNT_V;
            (
                Ab::HAUNT,
                &haunt.duration,
                &haunt.illusion_effectiveness,
                &haunt.tooltip_outgoing,
                &haunt.tooltip_illusion_total_damage_incoming,
            )
        } else {
            let step = &SPECTRE_SHADOW_STEP_V;
            (
                Ab::SHADOW_STEP,
                &step.duration,
                &step.illusion_effectiveness,
                &step.illusion_outgoing_damage,
                &step.tooltip_illusion_total_damage_incoming,
            )
        };
        let duration = self.lv_ticks(owner, duration, lvl).max(1);
        let potency = self.lv_int(owner, effectiveness, lvl).clamp(0, 100) as u8;
        let (Some(from), Some(to)) = (self.pos(owner), self.transform.get(target).copied()) else {
            return;
        };
        let (at, run_speed) = if haunt.is_some() {
            let back = Angle::from_brads(to.facing.brads().wrapping_add(1 << 15));
            (point_ahead(to.pos, back, rules::units(72)), 0)
        } else {
            (
                move_towards(from, to.pos, rules::units(SHADOW_STEP_START)),
                self.lv_int(owner, &SPECTRE_SHADOW_STEP_V.move_speed, lvl),
            )
        };
        let Some(illusion) = self.spawn_spectre_illusion(SpectreIllusionSpawn {
            at,
            run_speed,
            owner,
            target,
            haunt,
            duration,
            inflictor: ability,
            dealt_bp: self.lv_int(owner, outgoing, lvl).max(0) * 100,
            taken_bp: self.lv_int(owner, incoming, lvl).max(100) * 100,
            item_potency: ItemPotency::from_percent(potency),
        }) else {
            return;
        };
        let (effect, delta) = if haunt.is_none() {
            let values = self.caster_values(owner);
            let laying = Laying::new(lvl, &values);
            (
                Ef::SHADOW_STEP_ILLUSION,
                Self::effect_stat(Ef::SHADOW_STEP_ILLUSION, &laying).delta,
            )
        } else {
            (Ef::HAUNT, StatDelta::ZERO)
        };
        self.apply_spectral_path_effect(
            illusion,
            owner,
            ability,
            effect,
            delta,
            ModFlags::FREE_PATHING,
            duration,
        );
        self.ensure_stats(illusion);
    }

    fn apply_haunt_scepter_fear(&mut self, caster: Entity, center: Vec2, lvl: usize) {
        let fear_ticks = self.lv_ticks(caster, &SPECTRE_HAUNT_V.fear_duration, lvl);
        let fear_aoe = self.lv_int(caster, &SPECTRE_HAUNT_V.fear_aoe, lvl);
        if fear_ticks == 0 || fear_aoe <= 0 {
            return;
        }
        let slow = self.laid_stat(Ef::HAUNT_FEAR, caster, lvl).delta;
        for enemy in
            self.enemy_area_targets(caster, center, crate::game::Radius::aoe(fear_aoe), true)
        {
            self.apply_ability_stat_mod(
                enemy,
                Mk::stat_mod(Ef::HAUNT_FEAR, slow, ModFlags::FEARED),
                Some(caster),
                Ab::HAUNT,
                Some(fear_ticks),
            );
        }
    }

    pub(crate) fn cast_haunt(&mut self, caster: Entity, lvl: usize) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let serial = self
            .spectre
            .illusions
            .iter()
            .filter(|entry| entry.owner == caster)
            .filter_map(|entry| entry.haunt.map(|cast| cast.serial))
            .max()
            .map_or(0, |serial| serial.wrapping_add(1));
        let haunt = Some(HauntCast {
            serial,
            used_reality: false,
        });
        let targets: Vec<_> = self
            .entities
            .iter()
            .filter(|&entity| {
                self.alive(entity)
                    && self.is_non_illusion_hero(entity)
                    && self.team.get(entity).is_some_and(|&team| side != team)
            })
            .take(MAX_SPECTRE_ILLUSIONS)
            .collect();
        for target in targets {
            self.summon_spectre_illusion(caster, target, lvl, haunt);
        }
        true
    }

    /// D — Reality: flies invulnerably (`travel_time = 0.2s`) to the nearest active Shadow Step
    /// or Haunt illusion, replacing it on arrival.
    pub(crate) fn cast_reality(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, aim, _)) = self.validate_point_cast(caster, Ab::REALITY, target, None)
        else {
            return false;
        };
        let best = self
            .spectre
            .illusions
            .iter()
            .enumerate()
            .filter(|(_, e)| e.owner == caster && self.alive(e.illusion))
            .filter_map(|(i, e)| {
                let p = self.pos(e.illusion)?;
                Some((p.distance_squared(aim), e.illusion.index().0, i, p, *e))
            })
            .min_by_key(|&(d2, idx, _, _, _)| (d2, idx));
        let Some((_, _, idx, ill_pos, entry)) = best else {
            return false;
        };
        self.spectre.illusions.remove(idx);
        let travel_ticks = self
            .lv_ticks(caster, &SPECTRE_REALITY_V.travel_time, 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        self.disjoint(caster);
        self.forget_walk(caster);
        self.spectre.reality_flights.retain(|f| f.caster != caster);
        self.spectre.reality_flights.push(RealityFlight {
            caster,
            entry,
            start_pos: from,
            dest_pos: ill_pos,
            total_ticks: travel_ticks,
            elapsed_ticks: 0,
        });
        self.apply_ability_stat_mod(
            caster,
            Mk::state(
                Ef::REALITY,
                ModFlags::INVULNERABLE
                    .and(ModFlags::STUNNED)
                    .and(ModFlags::PHASED),
            ),
            Some(caster),
            Ab::REALITY,
            Some(u32::from(travel_ticks).saturating_add(1)),
        );
        true
    }

    fn tick_reality_flights(&mut self) {
        if self.spectre.reality_flights.is_empty() {
            return;
        }
        let flights = std::mem::take(&mut self.spectre.reality_flights);
        let mut kept = Vec::with_capacity(flights.len());
        let mut arrived = Vec::new();
        for mut flight in flights {
            if !self.alive(flight.caster) {
                self.remove_stat_modifiers_where(
                    flight.caster,
                    crate::game::RemovalReason::Teardown,
                    |m| m.inflictor == Some(Inflictor::Ability(Ab::REALITY)),
                );
                continue;
            }
            if self.alive(flight.entry.illusion)
                && let Some(ill_pos) = self.pos(flight.entry.illusion)
            {
                flight.dest_pos = ill_pos;
            }
            flight.elapsed_ticks = flight.elapsed_ticks.saturating_add(1);
            if flight.elapsed_ticks >= flight.total_ticks {
                arrived.push(flight);
            } else {
                let num = i64::from(flight.elapsed_ticks);
                let den = i64::from(flight.total_ticks.max(1));
                let pos = clamp_to_map(Vec2 {
                    x: Fixed {
                        raw: flight.start_pos.x.raw
                            + ((i64::from(flight.dest_pos.x.raw)
                                - i64::from(flight.start_pos.x.raw))
                                * num
                                / den) as i32,
                    },
                    y: Fixed {
                        raw: flight.start_pos.y.raw
                            + ((i64::from(flight.dest_pos.y.raw)
                                - i64::from(flight.start_pos.y.raw))
                                * num
                                / den) as i32,
                    },
                });
                if let Some(tf) = self.transform.get_mut(flight.caster) {
                    tf.step_to(pos);
                    if flight.dest_pos != pos {
                        tf.facing = facing_towards(pos, flight.dest_pos);
                    }
                }
                kept.push(flight);
            }
        }
        self.spectre.reality_flights = kept;
        for flight in arrived {
            self.finish_reality_flight(flight);
        }
    }

    fn finish_reality_flight(&mut self, flight: RealityFlight) {
        let caster = flight.caster;
        let entry = flight.entry;
        self.remove_stat_modifiers_where(caster, crate::game::RemovalReason::Expired, |m| {
            m.inflictor == Some(Inflictor::Ability(Ab::REALITY))
        });
        if !self.alive(caster) {
            return;
        }
        let ill_pos = if self.alive(entry.illusion) {
            self.pos(entry.illusion).unwrap_or(flight.dest_pos)
        } else {
            flight.dest_pos
        };
        let landing = self.resolve_landing_for(caster, ill_pos).at;
        let target_pos = self.pos(entry.target);
        self.place_unit(caster, landing, dotaoss_proto::RelocationCause::Blink);
        if let Some(tf) = self.transform.get_mut(caster)
            && let Some(tpos) = target_pos
            && tpos != landing
        {
            tf.facing = facing_towards(landing, tpos);
        }
        if self.entities.contains(entry.illusion) {
            self.despawn(entry.illusion);
        }
        if let Some(cast) = entry.haunt.filter(|cast| !cast.used_reality) {
            self.finish_first_haunt_reality(caster, cast, ill_pos);
        }
        if self.lv_int(caster, &SPECTRE_REALITY_V.cast_dagger_on_target, 0) > 0
            && let Some(level) = self
                .carried_level(caster, Ab::SPECTRAL_DAGGER)
                .checked_sub(1)
            && self.alive(entry.target)
        {
            self.cast_spectral_dagger(
                caster,
                usize::from(level),
                Target::Unit(crate::game::wire_id(entry.target)),
            );
        }
    }

    fn finish_first_haunt_reality(&mut self, caster: Entity, cast: HauntCast, center: Vec2) {
        for illusion in &mut self.spectre.illusions {
            if illusion.owner == caster
                && let Some(haunt) = &mut illusion.haunt
                && haunt.serial == cast.serial
            {
                haunt.used_reality = true;
            }
        }
        if self.has_scepter(caster)
            && let Some(level) = self.carried_level(caster, Ab::HAUNT).checked_sub(1)
        {
            self.apply_haunt_scepter_fear(caster, center, usize::from(level));
        }
    }

    pub(crate) fn is_scripted_illusion(&self, unit: Entity) -> bool {
        self.spectre
            .illusions
            .iter()
            .any(|entry| entry.illusion == unit)
            || self
                .bane
                .grips
                .iter()
                .any(|grip| grip.illusions.contains(&unit))
    }

    /// E — Dispersion (Shard active): boosts Dispersion reflection for 5 seconds.
    pub(crate) fn cast_dispersion(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.has_shard(caster) || !self.alive(caster) {
            return false;
        }
        let dur = self
            .lv_ticks(caster, &SPECTRE_DISPERSION_V.activation_duration, lvl)
            .max(1);
        self.apply_ability_stat_mod(
            caster,
            Mk::state(Ef::DISPERSION_BOOST, ModFlags::NONE),
            Some(caster),
            Ab::DISPERSION,
            Some(dur),
        );
        true
    }

    /// Per-tick Spectre update: early-returns immediately when no Spectre state is active.
    pub(crate) fn tick_spectre(&mut self) {
        if self.spectre.daggers.is_empty()
            && self.spectre.tracked.is_empty()
            && self.spectre.paths.is_empty()
            && self.spectre.illusions.is_empty()
            && self.spectre.reality_flights.is_empty()
        {
            return;
        }
        self.tick_reality_flights();
        self.tick_spectral_daggers();
        self.tick_spectral_tracked_trails();
        self.tick_spectral_path_auras();
        self.tick_spectre_illusions();
    }

    fn tick_spectral_daggers(&mut self) {
        let mut daggers = std::mem::take(&mut self.spectre.daggers);
        daggers.retain_mut(|flight| self.advance_spectral_dagger(flight));
        debug_assert!(self.spectre.daggers.is_empty());
        self.spectre.daggers = daggers;
    }

    fn advance_spectral_dagger(&mut self, flight: &mut SpectralDaggerFlight) -> bool {
        flight.ticks_left -= 1;
        flight.target_unit = flight.target_unit.filter(|&unit| self.alive(unit));
        if let Some(pos) = flight.target_unit.and_then(|unit| self.pos(unit)) {
            flight.dest = pos;
        }
        flight.pos = move_towards(flight.pos, flight.dest, flight.speed_per_tick);
        let arrived = flight.pos == flight.dest;
        if arrived || !flight.pos.within(flight.last_node, rules::units(90)) {
            flight.last_node = flight.pos;
            self.push_spectral_path_node(flight.node(flight.pos));
        }
        self.apply_spectral_dagger_hits(flight);
        !arrived && flight.ticks_left > 0
    }

    fn spectral_enemies_near(&self, caster: Entity, center: Vec2, radius: i32) -> Vec<Entity> {
        let Some(side) = self.team.get(caster).copied() else {
            return Vec::new();
        };
        let reach = self.resolve_radius(caster, crate::game::Radius::aoe(radius));
        let mut targets = Vec::new();
        self.bodies.near(center, reach, |body| {
            if self.valid_area_enemy(side, body.entity, true)
                && self
                    .pos(body.entity)
                    .is_some_and(|pos| pos.within(center, reach + body.bound))
            {
                targets.push(body.entity);
            }
        });
        targets.sort_unstable_by_key(|unit| unit.index().0);
        targets
    }

    fn apply_spectral_dagger_hits(&mut self, d: &mut SpectralDaggerFlight) {
        for enemy in self.spectral_enemies_near(d.caster, d.pos, d.dagger_radius) {
            if d.hit.len() == MAX_DAGGER_HITS {
                break;
            }
            if d.hit.contains(&enemy) {
                continue;
            }
            d.hit.push(enemy);
            if d.target_unit == Some(enemy) && self.try_spell_block(enemy, d.team) {
                continue;
            }
            self.push_late_spell_hit(
                d.origin,
                Some(d.caster),
                Ab::SPECTRAL_DAGGER,
                enemy,
                d.damage,
                Dk::Magical,
            );
            if self.is_hero(enemy) {
                self.apply_ability_mod(
                    enemy,
                    Mk::state(Ef::SPECTRAL_DAGGER_TRACK, ModFlags::NONE),
                    Some(d.caster),
                    Ab::SPECTRAL_DAGGER,
                    Some(d.hero_path_duration),
                );
                if !self.spectre.tracked.contains(&(enemy, d.caster)) {
                    if self.spectre.tracked.len() >= MAX_SPECTRAL_TRACKED {
                        self.spectre.tracked.remove(0);
                    }
                    self.spectre.tracked.push((enemy, d.caster));
                }
            }
        }
    }

    fn tick_spectral_tracked_trails(&mut self) {
        if self.spectre.tracked.is_empty() {
            return;
        }
        let mut tracked = std::mem::take(&mut self.spectre.tracked);
        tracked.retain(|&(victim, _)| {
            self.alive(victim) && self.has_effect(victim, Ef::SPECTRAL_DAGGER_TRACK)
        });
        if beats(self.tick, period_of(10_u32)) {
            for &(victim, caster) in &tracked {
                let (Some(pos), Some(team)) = (self.pos(victim), self.team.get(caster).copied())
                else {
                    continue;
                };
                let lvl = usize::from(self.carried_level(caster, Ab::SPECTRAL_DAGGER).max(1) - 1);
                let path_radius = self.lv_int(caster, &SPECTRE_SPECTRAL_DAGGER_V.path_radius, lvl);
                let path_duration = self
                    .lv_ticks(caster, &SPECTRE_SPECTRAL_DAGGER_V.dagger_path_duration, lvl)
                    .max(1);
                let bonus_ms_pct = self
                    .lv_int(caster, &SPECTRE_SPECTRAL_DAGGER_V.bonus_movespeed, lvl)
                    .clamp(0, 100) as i16;
                self.push_spectral_path_node(SpectralPathNode {
                    caster,
                    team,
                    pos,
                    radius: path_radius,
                    vision_radius: self.lv_aoe(
                        caster,
                        &SPECTRE_SPECTRAL_DAGGER_V.vision_radius,
                        lvl,
                    ),
                    bonus_ms_pct,
                    ticks_left: path_duration,
                });
            }
        }
        self.spectre.tracked = tracked;
    }

    fn tick_spectral_path_auras(&mut self) {
        self.spectre.paths.retain_mut(|path| {
            path.ticks_left -= 1;
            path.ticks_left > 0
        });
        let mut beneficiaries = Vec::new();
        let mut enemies = Vec::new();
        for path in &self.spectre.paths {
            let reach = self.ability_reach(path.caster, Ab::SPECTRAL_DAGGER, path.radius);
            if self.alive(path.caster)
                && self
                    .pos(path.caster)
                    .is_some_and(|pos| pos.within(path.pos, reach))
                && !beneficiaries
                    .iter()
                    .any(|&(unit, _, _)| unit == path.caster)
            {
                beneficiaries.push((path.caster, path.caster, path.bonus_ms_pct));
            }
            for illusion in self.owned_illusions(path.caster) {
                if self.alive(illusion)
                    && self
                        .pos(illusion)
                        .is_some_and(|pos| pos.within(path.pos, reach))
                    && !beneficiaries.iter().any(|&(unit, _, _)| unit == illusion)
                {
                    beneficiaries.push((illusion, path.caster, path.bonus_ms_pct));
                }
            }
            for enemy in self.spectral_enemies_near(path.caster, path.pos, path.radius) {
                if !enemies.iter().any(|&(target, _, _)| target == enemy) {
                    enemies.push((enemy, path.caster, path.bonus_ms_pct));
                }
            }
        }
        for (unit, caster, speed) in beneficiaries {
            self.refresh_spectral_path_buffs(unit, caster, speed);
        }
        for (enemy, caster, speed) in enemies {
            self.apply_spectral_path_effect(
                enemy,
                caster,
                Ab::SPECTRAL_DAGGER,
                Ef::SPECTRAL_DAGGER_PATH,
                self.trail_stat(Ef::SPECTRAL_DAGGER_PATH, caster, speed),
                ModFlags::NONE,
                15,
            );
            self.ensure_stats(enemy);
        }
    }

    fn refresh_spectral_path_buffs(&mut self, unit: Entity, caster: Entity, speed: i16) {
        let data = &SPECTRE_SPECTRAL_DAGGER_V;
        let haste = self.lv_ticks(caster, &data.buff_persistence, 0).max(1);
        let grace = self.lv_ticks(caster, &data.dagger_grace_period, 0).max(1);
        self.apply_spectral_path_effect(
            unit,
            caster,
            Ab::SPECTRAL_DAGGER,
            Ef::SPECTRAL_DAGGER_HASTE,
            self.trail_stat(Ef::SPECTRAL_DAGGER_HASTE, caster, speed),
            ModFlags::NONE,
            haste,
        );
        self.apply_spectral_path_effect(
            unit,
            caster,
            Ab::SPECTRAL_DAGGER,
            Ef::SPECTRAL_DAGGER_PATH_PHASED,
            StatDelta::ZERO,
            ModFlags::FREE_PATHING,
            grace,
        );
        self.ensure_stats(unit);
    }

    /// What `effect` does for the trail of a Spectral Dagger of `caster` whose speed number is
    /// `speed`, which the trail took as the dagger flew.
    fn trail_stat(&self, effect: Ef, caster: Entity, speed: i16) -> StatDelta {
        let kept = [i32::from(speed)];
        let values = self.caster_values(caster);
        let laying = Laying::new(0, &values).with_kept(&kept);
        Self::effect_stat(effect, &laying).delta
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_spectral_path_effect(
        &mut self,
        target: Entity,
        caster: Entity,
        ability: Ab,
        effect: Ef,
        delta: StatDelta,
        flags: ModFlags,
        ticks: u32,
    ) {
        self.apply_ability_mod(
            target,
            Mk::stat_mod(effect, delta, flags),
            Some(caster),
            ability,
            Some(ticks),
        );
    }

    pub(super) fn spectral_path_sights(
        &self,
    ) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.spectre
            .paths
            .iter()
            .map(|path| (path.team, path.pos, path.vision_radius, true))
    }

    fn tick_spectre_illusions(&mut self) {
        if self.spectre.illusions.is_empty() {
            return;
        }
        let mut to_despawn = Vec::new();
        let mut ills = std::mem::take(&mut self.spectre.illusions);
        ills.retain(|entry| {
            if !self.alive(entry.illusion) {
                return false;
            }
            if !self.alive(entry.target) {
                to_despawn.push(entry.illusion);
                return false;
            }
            true
        });
        self.spectre.illusions = ills;
        for ill in to_despawn {
            self.despawn(ill);
        }
    }

    pub(crate) fn tend_spectre_illusions(&mut self) {
        for index in 0..self.spectre.illusions.len() {
            let entry = self.spectre.illusions[index];
            let sight = self
                .can_see_of(entry.illusion, entry.target)
                .then(|| self.pos(entry.target))
                .flatten();
            let Some(at) = sight else {
                self.set_order(entry.illusion, UnitOrder::Stand);
                self.target.remove(entry.illusion);
                continue;
            };
            if entry.run_speed > 0 && self.run_to_target(entry, at) {
                continue;
            }
            self.spectre.illusions[index].run_speed = 0;
            // An order given anew has the illusion set out anew.
            if matches!(
                self.orders.get(entry.illusion).map(|orders| orders.current),
                Some(UnitOrder::Attack { target, .. }) if target == entry.target
            ) {
                continue;
            }
            self.set_order(
                entry.illusion,
                UnitOrder::Attack {
                    target: entry.target,
                    last_seen: at,
                },
            );
            self.set_target(entry.illusion, entry.target);
        }
    }

    /// Runs a Shadow Step illusion on to its target at `at`, straight through everything. Answers
    /// whether it was still further from him than it reaches.
    fn run_to_target(&mut self, entry: SpectreIllusionEntry, at: Vec2) -> bool {
        let runner = entry.illusion;
        let reach = self
            .stats
            .get(runner)
            .map_or(Fixed::ZERO, |stats| stats.attack_range);
        let Some(from) = self.pos(runner).filter(|from| !from.within(at, reach)) else {
            return false;
        };
        self.set_order(runner, UnitOrder::Stand);
        if self.held(runner) || self.rooted(runner) {
            return true;
        }
        let step = dotaoss_core::per_tick(rules::units(entry.run_speed));
        if let Some(transform) = self.transform.get_mut(runner) {
            transform.facing = facing_towards(from, at);
            transform.step_to(clamp_to_map(move_towards(from, at, step)));
        }
        self.forget_walk(runner);
        true
    }

    #[inline(never)]
    pub(crate) fn on_damage_spectre(&mut self, felt: &[Landed]) {
        for blow in felt
            .iter()
            .filter(|blow| blow.dispersed > dotaoss_core::Damage::ZERO)
        {
            self.reflect_dispersion(blow);
        }
    }

    fn reflect_dispersion(&mut self, blow: &Landed) {
        let victim = blow.target;
        let lvl = usize::from(self.carried_level(victim, Ab::DISPERSION).max(1) - 1);
        let min_radius = self.lv_int(victim, &SPECTRE_DISPERSION_V.min_radius, lvl);
        let max_radius = self.lv_int(victim, &SPECTRE_DISPERSION_V.max_radius, lvl);
        let inner = self.ability_reach(victim, Ab::DISPERSION, min_radius);
        let outer = self.ability_reach(victim, Ab::DISPERSION, max_radius);
        for enemy in
            self.enemy_area_targets(victim, blow.at, crate::game::Radius::aoe(max_radius), true)
        {
            let Some(pos) = self.pos(enemy) else { continue };
            let distance = Fixed {
                raw: dotaoss_core::isqrt64(pos.distance_squared(blow.at)) as i32,
            };
            let amount = if distance <= inner {
                blow.dispersed
            } else if distance >= outer {
                dotaoss_core::Damage::ZERO
            } else {
                blow.dispersed.ratio(
                    i64::from((outer - distance).raw),
                    i64::from((outer - inner).raw),
                )
            };
            if amount > dotaoss_core::Damage::ZERO {
                let mut hit = Hit::spell_damage(
                    Some(victim),
                    Some(Inflictor::Ability(Ab::DISPERSION)),
                    enemy,
                    amount.health(),
                    blow.kind,
                )
                .unamplified();
                hit.spell = false;
                hit.reflected = true;
                hit.pierces_immunity = true;
                hit.no_lifesteal = true;
                self.hits.push_back(hit);
            }
        }
    }

    /// Cleans up Spectre runtime state on death, reincarnation, ResetHero, or despawn.
    #[inline(never)]
    pub(crate) fn teardown_spectre(&mut self, entity: Entity, full: bool) {
        self.spectre.reality_flights.retain(|f| f.caster != entity);
        if full {
            self.spectre.daggers.retain(|d| d.caster != entity);
            self.spectre
                .tracked
                .retain(|&(v, c)| v != entity && c != entity);
            self.spectre.paths.retain(|p| p.caster != entity);
            let mut drop_ills = Vec::new();
            self.spectre.illusions.retain(|e| {
                if e.owner == entity {
                    drop_ills.push(e.illusion);
                    false
                } else {
                    e.illusion != entity
                }
            });
            for ill in drop_ills {
                self.despawn(ill);
            }
        } else {
            self.spectre.tracked.retain(|&(v, _)| v != entity);
            self.spectre.illusions.retain(|e| e.illusion != entity);
        }
    }
}

pub(super) fn spectre_illusion_vision(modifiers: Option<&Modifiers>) -> Option<Fixed> {
    modifiers?
        .active()
        .any(|held| {
            held.kind == Mk::Illusion
                && matches!(
                    held.inflictor,
                    Some(Inflictor::Ability(Ab::SHADOW_STEP | Ab::HAUNT))
                )
        })
        .then(|| rules::units(SPECTRE_ILLUSION_VISION))
}

pub(super) fn illusion_damage_bonus(book: Option<&AbilityBook>) -> i32 {
    SPECTRE_DESOLATE_V
        .illusion_damage_outgoing
        .value
        .talented(0, |key| book.is_some_and(|book| book.has_talent_key(key)))
        .int()
        * 100
}

pub(super) struct DesolateContext<'a> {
    pub bodies: &'a crate::game::BodyIndex,
    pub abilities: &'a Table<AbilityBook>,
    pub health: &'a Table<crate::game::Health>,
    pub illusion: &'a Table<crate::game::Illusion>,
    pub kind: &'a Table<UnitKind>,
    pub level: &'a Table<crate::game::Level>,
    pub modifiers: &'a Table<Modifiers>,
    pub stats: &'a Table<crate::game::Stats>,
    pub team: &'a Table<Team>,
    pub transform: &'a Table<crate::game::Transform>,
}

pub(super) fn desolate_hit(
    cx: &DesolateContext<'_>,
    blow: Hit,
    enemy_team: Team,
    at: Vec2,
) -> Option<Hit> {
    let DesolateContext {
        illusion,
        abilities,
        kind,
        modifiers,
        stats,
        team,
        level,
        ..
    } = cx;
    let attacker = blow.source?;
    let owner = illusion
        .get(attacker)
        .map_or(attacker, |illusion| illusion.owner());
    let book = abilities.get(owner)?;
    if !book
        .slots
        .iter()
        .any(|slot| slot.id == Ab::DESOLATE && slot.level > 0)
        || team.get(attacker) == Some(&enemy_team)
        || !kind
            .get(blow.target)
            .is_some_and(|&kind| desolate_unit(kind))
        || modifiers.get(attacker).is_some_and(|mods| {
            let immune = stats.get(attacker).is_some_and(|stat| stat.spell_immune);
            crate::game::break_with_immunity(mods, immune)
        })
    {
        return None;
    }
    if !desolate_isolated(cx, blow.target, enemy_team, at) {
        return None;
    }
    let hero_level = level.get(owner).map_or(1, |level| level.0);
    let damage = SPECTRE_DESOLATE_V
        .bonus_damage
        .held_at_hero_level(0, hero_level, |bonus| match bonus {
            dotaoss_core::BonusRef::Talent { key, .. } => book.has_talent_key(key),
            _ => false,
        })
        .0
        / 1000;
    let mut hit = Hit::spell_damage(
        Some(attacker),
        Some(Inflictor::Ability(Ab::DESOLATE)),
        blow.target,
        damage,
        Dk::Pure,
    )
    .unamplified();
    hit.spell = false;
    hit.pierces_immunity = true;
    Some(hit)
}

fn desolate_isolated(cx: &DesolateContext<'_>, target: Entity, side: Team, at: Vec2) -> bool {
    let DesolateContext {
        bodies,
        kind,
        transform,
        team,
        health,
        stats,
        ..
    } = cx;
    let radius = rules::units(SPECTRE_DESOLATE_V.radius.first().int());
    let mut isolated = true;
    bodies.near(at, radius, |body| {
        let unit = body.entity;
        if isolated
            && unit != target
            && team.get(unit) == Some(&side)
            && kind.get(unit).is_some_and(|&kind| desolate_unit(kind))
            && health.get(unit).is_some_and(|pool| pool.hp > Fixed::ZERO)
            && stats.get(unit).is_some_and(|stat| !stat.out_of_world)
            && transform
                .get(unit)
                .is_some_and(|transform| transform.pos.within(at, radius + body.bound))
        {
            isolated = false;
        }
    });
    isolated
}

fn desolate_unit(kind: dotaoss_proto::UnitKind) -> bool {
    !dotaoss_core::kind_def(kind).structure
        && !matches!(
            kind,
            dotaoss_proto::UnitKind::Ward | dotaoss_proto::UnitKind::Courier
        )
}

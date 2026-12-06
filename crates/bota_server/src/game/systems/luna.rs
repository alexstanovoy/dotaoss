//! Luna (`npc_dota_hero_luna`) abilities: Lucent Beam, Lunar Orbit, Moon Glaives,
//! Lunar Blessing (innate), and Eclipse.

use bota_core::{Damage, ItemPotency, ModFlags, ModifierKind, StatDelta, UnitTargets, rules};
use bota_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    AreaQuery, Category, ContactClock, GroundZone, Hit, InstantAttackSpec, Landed, Modifier,
    Pierce, Purpose, World, wire_id,
};
use bota_core::heroes::luna::data::{
    LUNA_ECLIPSE_V, LUNA_LUCENT_BEAM_V, LUNA_LUNAR_BLESSING_V, LUNA_LUNAR_ORBIT_V,
    LUNA_MOON_GLAIVE_V,
};

const MOON_GLAIVE_DELAY: u32 = 3;
const MOON_GLAIVE: Inflictor = Inflictor::Ability(AbilityId::MOON_GLAIVE);

#[derive(Clone, Debug, PartialEq, Eq, Specimen, StateHash)]
struct MoonGlaiveChain {
    marker: Entity,
    attacker: Entity,
    at: Vec2,
    struck: Vec<Entity>,
    leaps_left: u8,
    damage: Fixed,
    keep_pct: i32,
    radius: Fixed,
    wait: u32,
    item_potency: ItemPotency,
    keep_potency_pct: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x9a)]
pub struct MoonGlaiveState {
    chains: Vec<MoonGlaiveChain>,
}

impl MoonGlaiveState {
    pub(crate) fn is_empty(&self) -> bool {
        self.chains.is_empty()
    }
}

impl World {
    /// Strikes `victim` with a single Lucent Beam from `caster` at 0-based `beam_level`,
    /// dealing Magical `beam_damage` and optionally stunning for `stun_duration`.
    fn strike_lucent_beam(
        &mut self,
        caster: Entity,
        ability: AbilityId,
        victim: Entity,
        beam_level: usize,
        stun: bool,
    ) {
        let dmg = self.lv_int(caster, &LUNA_LUCENT_BEAM_V.beam_damage, beam_level);
        self.push_hit(
            Some(caster),
            victim,
            dmg,
            DamageKind::Magical,
            Some(Inflictor::Ability(ability)),
        );
        if stun {
            let stun_ticks = self.lv_ticks(caster, &LUNA_LUCENT_BEAM_V.stun_duration, beam_level);
            self.apply_ability_mod(
                victim,
                ModifierKind::Stunned,
                Some(caster),
                ability,
                Some(stun_ticks),
            );
        }
    }

    /// Casts Lucent Beam: Magical damage and mini-stun on the target (with L25 Left talent,
    /// bounces to the closest 2 additional enemies within `lucent_beam_bounce_range`).
    pub(crate) fn cast_lucent_beam(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::LUCENT_BEAM, target, None, false)
        else {
            return false;
        };
        self.strike_lucent_beam(caster, AbilityId::LUCENT_BEAM, uc.target, level, true);

        let extra = self
            .lv_int(
                caster,
                &LUNA_LUCENT_BEAM_V.lucent_beam_additional_targets,
                level,
            )
            .max(0) as usize;
        let bounce_r = self.lv_int(caster, &LUNA_LUCENT_BEAM_V.lucent_beam_bounce_range, level);
        if extra > 0 && bounce_r > 0 {
            let mut candidates: Vec<(i64, Entity)> = self
                .enemy_area_targets(caster, uc.to, crate::game::Radius::aoe(bounce_r), false)
                .into_iter()
                .filter(|&e| e != uc.target)
                .filter_map(|e| {
                    let pos = self.pos(e)?;
                    Some((pos.distance_squared(uc.to), e))
                })
                .collect();
            candidates.sort_by_key(|&(distance, unit)| (distance, self.tie_key(caster, unit)));
            for (_, extra_victim) in candidates.into_iter().take(extra) {
                self.strike_lucent_beam(caster, AbilityId::LUCENT_BEAM, extra_victim, level, true);
            }
        }
        true
    }

    /// Casts Lunar Orbit: grants incoming damage reduction (plus Shard extra reduction and MS)
    /// and revolves collision-damaging glaives around Luna for `rotating_glaives_duration`.
    pub(crate) fn cast_lunar_orbit(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let duration = self.lv_ticks(caster, &LUNA_LUNAR_ORBIT_V.rotating_glaives_duration, level);
        let dmg_red = self.lv_int(
            caster,
            &LUNA_LUNAR_ORBIT_V.rotating_glaives_damage_reduction,
            level,
        );
        let bonus_ms = self.lv_int(caster, &LUNA_LUNAR_ORBIT_V.bonus_movement_speed, level);
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::LUNAR_ORBIT,
                StatDelta {
                    incoming_damage_pct: -(dmg_red as i16),
                    move_speed_pct: bonus_ms as i16,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(caster),
            AbilityId::LUNAR_ORBIT,
            Some(duration),
        );
        self.pulse_lunar_orbit(caster, level);
        true
    }

    fn pulse_lunar_orbit(&mut self, caster: Entity, level: usize) {
        let Some(at) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return;
        };
        let orbit_r = self.lv_int(
            caster,
            &LUNA_LUNAR_ORBIT_V.rotating_glaives_movement_radius,
            level,
        );
        let hit_r = self.lv_int(
            caster,
            &LUNA_LUNAR_ORBIT_V.rotating_glaives_hit_radius,
            level,
        );
        let dmg_pct = self.lv_int(
            caster,
            &LUNA_LUNAR_ORBIT_V.rotating_glaives_collision_damage,
            level,
        );
        let atk_dmg = self
            .stats
            .get(caster)
            .map_or(0, |s| s.damage + s.damage_spread / 2);
        let damage = (atk_dmg * dmg_pct / 100).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Physical);
        for victim in self.enemy_area_targets(
            caster,
            at,
            crate::game::Radius::fixed(orbit_r + hit_r),
            true,
        ) {
            let mut hit = Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::LUNAR_ORBIT)),
                victim,
                damage,
                DamageKind::Physical,
                amp,
            );
            hit.pierces_immunity = true;
            self.hits.push_back(hit);
        }
    }

    /// Moon Glaives starts a chain with the attack's damage and item potency.
    pub(crate) fn on_attack_landed_moon_glaives(&mut self, blow: &Landed) {
        let Some(attacker) = blow.source else {
            return;
        };
        let target = blow.target;
        let lvl = self.carried_level(attacker, AbilityId::MOON_GLAIVE);
        if lvl == 0 || self.broken(attacker) || blow.inflictor == Some(MOON_GLAIVE) {
            return;
        }
        let (Some(at), Some(side)) = (self.pos(target), self.team.get(attacker).copied()) else {
            return;
        };
        let idx = usize::from(lvl - 1);
        let owner = self.illusion.get(attacker).map_or(attacker, |i| i.owner());
        let values = &LUNA_MOON_GLAIVE_V;
        let bounces = self.lv_int(owner, &values.bounces, idx).clamp(0, 32) as u8;
        let keep_pct = 100
            - self
                .lv_int(owner, &values.damage_reduction_percent, idx)
                .clamp(0, 100);
        let keep_potency_pct = 100
            - self
                .lv_int(owner, &values.effectiveness_reduction_percent, idx)
                .clamp(0, 100);
        // Patch 7.42: Moon Glaives bounces do not inherit primary-target critical strike multipliers.
        let base_damage = if blow.critical {
            self.stats.get(attacker).map_or(blow.dealt_damage, |s| {
                Damage::whole((s.damage + s.damage_spread / 2).max(0))
            })
        } else {
            blow.dealt_damage
        };
        let damage = base_damage.percent(keep_pct).health();
        if bounces == 0 || damage <= Fixed::ZERO {
            return;
        }
        let radius = rules::units(self.lv_aoe(owner, &values.range, idx));
        let marker = self.spawn_placed(at, Angle::default(), side);
        self.moon_glaives.chains.push(MoonGlaiveChain {
            marker,
            attacker,
            at,
            struck: vec![target],
            leaps_left: bounces,
            damage,
            keep_pct,
            radius,
            wait: 1,
            item_potency: diminished_potency(blow.item_potency, keep_potency_pct),
            keep_potency_pct,
        });
    }

    pub(crate) fn tick_moon_glaives(&mut self) {
        if self.moon_glaives.is_empty() {
            return;
        }
        let mut chains = std::mem::take(&mut self.moon_glaives.chains);
        chains.sort_by_key(|chain| chain.marker.index().0);
        chains.retain_mut(|chain| {
            chain.wait = chain.wait.saturating_sub(1);
            if chain.wait != 0 {
                return true;
            }
            if chain.leaps_left > 0 && self.leap_moon_glaive(chain) && chain.leaps_left > 0 {
                return true;
            }
            self.discard(chain.marker);
            false
        });
        self.moon_glaives.chains = chains;
    }

    /// Hero reset retires the same projectile chains as every other cast.
    pub(crate) fn reset_moon_glaives(&mut self, source: Entity) {
        let mut removed = Vec::new();
        self.moon_glaives.chains.retain(|chain| {
            let keep = chain.attacker != source;
            if !keep {
                removed.push(chain.marker);
            }
            keep
        });
        for marker in removed {
            self.discard(marker);
        }
    }

    fn leap_moon_glaive(&mut self, chain: &mut MoonGlaiveChain) -> bool {
        let from = chain
            .struck
            .last()
            .filter(|&&last| self.alive(last))
            .and_then(|&last| self.pos(last))
            .unwrap_or(chain.at);
        let nearest = |struck: &[Entity]| {
            self.entities
                .iter()
                .filter_map(|unit| {
                    if struck.contains(&unit)
                        || !self.hostile(chain.marker, unit)
                        || !self.is_foe(chain.marker, unit)
                    {
                        return None;
                    }
                    let position = self.pos(unit)?;
                    position
                        .within(from, chain.radius)
                        .then(|| (position.distance_squared(from), unit))
                })
                .min_by_key(|&(distance, unit)| (distance, self.tie_key(chain.marker, unit)))
                .map(|(_, unit)| unit)
        };
        let mut next = nearest(&chain.struck);
        if next.is_none() && chain.struck.len() > 1 {
            let last = *chain
                .struck
                .last()
                .expect("a glaive has hit at least one target");
            chain.struck.clear();
            chain.struck.push(last);
            next = nearest(&chain.struck);
        }
        let Some(next) = next else {
            return false;
        };
        if self.stats.get(chain.attacker).is_some() {
            self.perform_instant_attack(InstantAttackSpec {
                fixed_damage_override: Some(Damage::fixed(chain.damage)),
                item_potency: Some(chain.item_potency),
                inflictor: Some(MOON_GLAIVE),
                can_miss: false,
                no_crit: true,
                no_lifesteal: true,
                no_cleave: true,
                ..InstantAttackSpec::with_procs(chain.attacker, next)
            });
        } else {
            // A glaive in flight can outlive the attacker's entity and equipment.
            self.push_splash_fixed(
                Some(chain.attacker),
                next,
                chain.damage,
                Some(MOON_GLAIVE),
                Category::Plain,
            );
        }
        chain.struck.push(next);
        chain.at = self.pos(next).unwrap_or(chain.at);
        chain.leaps_left -= 1;
        chain.wait = MOON_GLAIVE_DELAY;
        chain.damage = chain.damage.scale_pct(chain.keep_pct);
        chain.item_potency = diminished_potency(chain.item_potency, chain.keep_potency_pct);
        true
    }

    /// Casts Eclipse: requires Lucent Beam learned; turns day into temporary night for 10s and
    /// calls down `beams` Lucent Beams (no stun) on random nearby enemies capped at `hit_count`
    /// per target. With Scepter, can target an allied unit or ground spot within 2500u.
    pub(crate) fn cast_eclipse(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if !self.alive(caster)
            || (!self.drafted_kits.enabled
                && self.carried_level(caster, AbilityId::LUCENT_BEAM) == 0)
        {
            return false;
        }
        let Some(team) = self.team.get(caster).copied() else {
            return false;
        };
        let scepter = self.has_scepter(caster);
        let (host, ground_pos) = match target {
            Target::None => (caster, None),
            Target::Unit(wid) if scepter => {
                let Some(ally) = self
                    .of_wire(wid)
                    .filter(|&u| self.alive(u) && self.team.get(u) == Some(&team))
                else {
                    return false;
                };
                (ally, None)
            }
            Target::Pos(spot) if scepter => (caster, Some(bota_core::clamp_to_map(spot))),
            _ => return false,
        };

        self.clear_previous_eclipse(caster);
        self.start_eclipse(caster, team, host, ground_pos, level);
        true
    }

    fn start_eclipse(
        &mut self,
        caster: Entity,
        team: Team,
        host: Entity,
        ground_pos: Option<Vec2>,
        level: usize,
    ) {
        let total_beams = self.lv_int(caster, &LUNA_ECLIPSE_V.beams, level).max(1) as u32;
        let interval = self
            .lv_ticks(caster, &LUNA_ECLIPSE_V.beam_interval, level)
            .max(1);
        let radius = self.lv_int(caster, &LUNA_ECLIPSE_V.radius, level);
        let night_ticks = self.lv_ticks(caster, &LUNA_ECLIPSE_V.night_duration, level);
        let eclipse_ticks = total_beams.saturating_sub(1) * interval + 1;

        self.put_modifier(
            host,
            Modifier::new(
                ModifierKind::state(EffectId::ECLIPSE, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ECLIPSE)),
                Some(eclipse_ticks),
            )
            .with_cached_radius(Some(level as i32)),
        );
        self.spawn_ground_zone(GroundZone {
            interval_ticks: u16::MAX,
            next_tick_in: u16::MAX,
            damage: level as i32,
            heroes_only: ground_pos.is_some(),
            modifier_ticks: if ground_pos.is_some() {
                eclipse_ticks
            } else {
                0
            },
            vision_radius: if ground_pos.is_some() { radius } else { 0 },
            ..GroundZone::new(
                caster,
                team,
                AbilityId::ECLIPSE,
                ground_pos.unwrap_or(Vec2::ZERO),
                radius,
                night_ticks.max(eclipse_ticks),
            )
        });
        self.refresh_stats();

        let center = ground_pos.or_else(|| self.pos(host));
        if let Some(at) = center {
            self.fire_eclipse_beam(caster, level, at, 0);
        }
    }

    fn clear_previous_eclipse(&mut self, caster: Entity) {
        let entities = self.take_entity_snapshot();
        for e in entities.iter().copied() {
            if let Some(c) = self.contacts.get_mut(e) {
                c.0.retain(|k| !(k.source == caster && k.ability == AbilityId::ECLIPSE));
            }
            self.remove_modifiers_where(e, crate::game::RemovalReason::Replaced, |h| {
                h.kind.effect_id() == EffectId::ECLIPSE && h.source == Some(caster)
            });
        }
        self.recycle_entity_snapshot(entities);
        self.owned_effects
            .records
            .ground_zones
            .retain(|z| !(z.owner == caster && z.ability == AbilityId::ECLIPSE));
    }

    pub(in crate::game) fn has_eclipse_night(&self) -> bool {
        self.owned_effects
            .records
            .ground_zones
            .iter()
            .any(|zone| zone.ability == AbilityId::ECLIPSE && zone.remaining_ticks > 0)
    }

    fn fire_eclipse_beam(&mut self, caster: Entity, level: usize, center: Vec2, step_seq: u8) {
        let beam_lvl = usize::from(self.carried_level(caster, AbilityId::LUCENT_BEAM).max(1) - 1);
        let radius = self.lv_int(caster, &LUNA_ECLIPSE_V.radius, level);
        let max_hits = self.lv_int(caster, &LUNA_ECLIPSE_V.hit_count, level).max(1) as u32;
        let Some(query) =
            self.enemy_area_query(caster, center, crate::game::Radius::aoe(radius), false)
        else {
            return;
        };
        let mut candidates = self.area_targets(query.seen_by(query.side));
        candidates.retain(|&e| {
            let hits = self
                .contacts
                .get(e)
                .and_then(|c| {
                    c.0.iter()
                        .find(|k| k.source == caster && k.ability == AbilityId::ECLIPSE)
                        .map(|k| k.until)
                })
                .unwrap_or(0);
            hits < max_hits
        });
        if candidates.is_empty() {
            return;
        }
        let pick = self
            .rng
            .for_unit(
                Purpose::DamageRoll,
                wire_id(caster),
                (self.clock() as u8).wrapping_add(step_seq),
            )
            .below(candidates.len() as u32) as usize;
        let victim = candidates[pick];
        let contacts = self.contacts.get_or_insert_with(victim, Default::default);
        if let Some(clock) = contacts
            .0
            .iter_mut()
            .find(|k| k.source == caster && k.ability == AbilityId::ECLIPSE)
        {
            clock.until += 1;
        } else {
            contacts.0.push(ContactClock {
                source: caster,
                ability: AbilityId::ECLIPSE,
                effect: EffectId::ECLIPSE,
                until: 1,
            });
        }
        self.strike_lucent_beam(caster, AbilityId::ECLIPSE, victim, beam_lvl, false);
    }

    /// Per-tick pass for Luna: Lunar Blessing aura, active Lunar Orbit revolving glaives,
    /// and active Eclipse beam pulses.
    pub(crate) fn tick_luna(&mut self) {
        let mut lunas: Vec<(Entity, Team, Vec2)> = Vec::new();
        let mut orbits: Vec<(Entity, usize)> = Vec::new();
        let mut eclipses: Vec<(Entity, Entity, usize, u32)> = Vec::new();

        for e in self.entities.iter() {
            if self.carried_level(e, AbilityId::LUNAR_BLESSING) > 0
                && self.can_emit_aura(e)
                && !self.broken(e)
                && !self.wears_illusion(e)
                && let (Some(&side), Some(pos)) = (self.team.get(e), self.pos(e))
            {
                lunas.push((e, side, pos));
            }
            let Some(mods) = self.modifiers.get(e) else {
                continue;
            };
            for held in mods.active() {
                if held.kind.effect_id() == EffectId::LUNAR_ORBIT
                    && let (Some(left), Some(total)) = (held.ticks_left, held.ticks_total)
                {
                    let lvl = usize::from(self.carried_level(e, AbilityId::LUNAR_ORBIT).max(1) - 1);
                    let count = self
                        .lv_int(e, &LUNA_LUNAR_ORBIT_V.rotating_glaives, lvl)
                        .max(1);
                    let speed = self
                        .lv_int(e, &LUNA_LUNAR_ORBIT_V.rotating_glaives_speed, lvl)
                        .max(1);
                    let beat =
                        ((360 * rules::TICKS_PER_SECOND as i32) / (speed * count)).max(1) as u32;
                    let elapsed = total.saturating_sub(left);
                    if elapsed > 0 && elapsed.is_multiple_of(beat) {
                        orbits.push((e, lvl));
                    }
                }
                if held.kind.effect_id() == EffectId::ECLIPSE
                    && let (Some(caster), Some(left), Some(total)) =
                        (held.source, held.ticks_left, held.ticks_total)
                {
                    let lvl = self.modifiers.cached_radius(held).unwrap_or(0).max(0) as usize;
                    let interval = self
                        .lv_ticks(caster, &LUNA_ECLIPSE_V.beam_interval, lvl)
                        .max(1);
                    let elapsed = total.saturating_sub(left);
                    if elapsed > 0 && elapsed.is_multiple_of(interval) {
                        eclipses.push((e, caster, lvl, elapsed / interval));
                    }
                }
            }
        }

        self.apply_lunar_blessing(lunas);

        for (caster, lvl) in orbits {
            self.pulse_lunar_orbit(caster, lvl);
        }

        self.tick_eclipse_beams(eclipses);
    }

    fn apply_lunar_blessing(&mut self, lunas: Vec<(Entity, Team, Vec2)>) {
        let global = self.time_of_day().night;
        for (luna, side, from) in lunas {
            let reach = rules::units(self.lv_aoe(luna, &LUNA_LUNAR_BLESSING_V.radius, 0));
            let ally_dmg = self.lv_int(luna, &LUNA_LUNAR_BLESSING_V.bonus_damage, 0);
            let self_dmg = self.lv_int(luna, &LUNA_LUNAR_BLESSING_V.self_bonus_damage, 0);
            let query = AreaQuery::allies(
                side,
                from,
                if global { Fixed::MAX } else { reach },
                Pierce::Bkb,
            )
            .of_kinds(UnitTargets::HERO);
            for u in self.area_targets(query) {
                if !global && self.pos(u).is_none_or(|at| !at.within(from, reach)) {
                    continue;
                }
                let dmg = if u == luna { self_dmg } else { ally_dmg };
                let fresh = Modifier::new(
                    ModifierKind::stat_mod(
                        EffectId::LUNAR_BLESSING,
                        StatDelta {
                            damage: dmg as i16,
                            ..StatDelta::ZERO
                        },
                        ModFlags::NONE,
                    ),
                    Some(luna),
                    Some(Inflictor::Ability(AbilityId::LUNAR_BLESSING)),
                    Some(rules::AURA_LINGER_TICKS),
                )
                .with_breakable(true);
                self.apply_modifier(super::modifiers::ApplyCtx::fixed(u), fresh);
            }
        }
    }

    fn tick_eclipse_beams(&mut self, eclipses: Vec<(Entity, Entity, usize, u32)>) {
        let mut ground_eclipse_casters: Vec<Entity> = Vec::new();
        let mut ground_beams: Vec<(Entity, usize, Vec2, u32)> = Vec::new();
        let ground_zones = self
            .owned_effects
            .records
            .ground_zones
            .iter_mut()
            .filter_map(|zone| {
                if zone.ability != AbilityId::ECLIPSE
                    || !zone.heroes_only
                    || zone.modifier_ticks == 0
                {
                    return None;
                }
                zone.modifier_ticks -= 1;
                Some((
                    zone.owner,
                    zone.damage.max(0) as usize,
                    zone.center,
                    zone.modifier_ticks,
                ))
            })
            .collect::<Vec<_>>();
        for (caster, lvl, center, left) in ground_zones {
            ground_eclipse_casters.push(caster);
            let total_beams = self.lv_int(caster, &LUNA_ECLIPSE_V.beams, lvl).max(1) as u32;
            let interval = self
                .lv_ticks(caster, &LUNA_ECLIPSE_V.beam_interval, lvl)
                .max(1);
            let total = total_beams.saturating_sub(1) * interval + 1;
            let elapsed = total.saturating_sub(left);
            if elapsed > 0 && elapsed.is_multiple_of(interval) {
                ground_beams.push((caster, lvl, center, elapsed / interval));
            }
        }

        for (host, caster, lvl, step) in eclipses {
            if ground_eclipse_casters.contains(&caster) {
                continue;
            }
            if let Some(at) = self.pos(host).filter(|_| self.alive(host)) {
                self.fire_eclipse_beam(caster, lvl, at, step as u8);
            }
        }
        for (caster, lvl, at, step) in ground_beams {
            self.fire_eclipse_beam(caster, lvl, at, step as u8);
        }
    }
}

fn diminished_potency(potency: ItemPotency, keep_pct: i32) -> ItemPotency {
    ItemPotency::from_bp(potency.scale(keep_pct * 100).clamp(0, i32::from(u16::MAX)) as u16)
}

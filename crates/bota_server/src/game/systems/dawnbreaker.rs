//! Dawnbreaker (`npc_dota_hero_dawnbreaker`) abilities: Break of Dawn (innate),
//! Starbreaker, Celestial Hammer & Converge, Luminosity, and Solar Guardian & Land.

use bota_core::heroes::dawnbreaker::{
    BREAK_OF_DAWN_DATA, CELESTIAL_HAMMER_DATA, LUMINOSITY_DATA, SOLAR_GUARDIAN_DATA,
    STARBREAKER_DATA,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, facing_towards,
    isqrt64, move_towards, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    CelestialHammerFlight, CooldownAdjust, GroundZone, HammerPhase, InstantAttackSpec,
    MAX_CELESTIAL_HAMMERS, MAX_SOLAR_GUARDIANS, MAX_STARBREAKERS, RemovalReason,
    SolarGuardianFlight, StarbreakerCombo, World, level_of, plain,
};

/// Normalizes `to - from` into a unit `Vec2` direction vector (falling back to `facing`).
fn unit_dir(from: Vec2, to: Vec2, facing: bota_proto::Angle) -> Vec2 {
    if to == from {
        return point_ahead(Vec2::ZERO, facing, Fixed::ONE);
    }
    let delta = to - from;
    let len = isqrt64(delta.length_squared()).max(1);
    Vec2 {
        x: Fixed {
            raw: (i64::from(delta.x.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
        },
        y: Fixed {
            raw: (i64::from(delta.y.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
        },
    }
}

impl World {
    /// Whether `entity` is currently in a Dawnbreaker movement-locking state (non-Shard
    /// Starbreaker, Converge pull, or airborne Solar Guardian) where normal `Order::Move`
    /// walking must not stack onto the spell's movement.
    pub(crate) fn blocks_normal_walk_dawnbreaker(&self, entity: Entity) -> bool {
        self.dawnbreaker
            .starbreakers
            .iter()
            .any(|s| s.caster == entity && !s.shard)
            || self
                .dawnbreaker
                .hammers
                .iter()
                .any(|h| h.owner == entity && h.phase == HammerPhase::Converging)
            || self
                .dawnbreaker
                .guardians
                .iter()
                .any(|g| g.owner == entity && g.airborne)
    }

    /// Q — Starbreaker: 3-stage melee combo (2 swipes + 1 overhead smash with bonus damage &
    /// stun). Shard grants Debuff Immunity, +50% MR, and free movement at -35% speed.
    pub(crate) fn cast_starbreaker(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::STARBREAKER, target, Some(0))
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(bota_proto::Angle::default(), |t| t.facing);
        let aim_facing = if to == from {
            fallback
        } else {
            facing_towards(from, to)
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = aim_facing;
        }
        let dir = unit_dir(from, to, aim_facing);
        let total_ticks = self
            .ab_ticks(caster, STARBREAKER_DATA, "duration", level)
            .clamp(3, u32::from(u16::MAX)) as u16;
        let move_speed = self.ab_int(caster, STARBREAKER_DATA, "movement_speed", level);
        let shard = self.has_shard(caster);

        self.dawnbreaker.starbreakers.retain(|s| s.caster != caster);
        if self.dawnbreaker.starbreakers.len() >= MAX_STARBREAKERS {
            let evicted = self.dawnbreaker.starbreakers.remove(0);
            self.end_starbreaker_mod(evicted.caster);
        }
        self.begin_starbreaker_mod(caster, level, shard, total_ticks);
        self.dawnbreaker.starbreakers.push(StarbreakerCombo {
            caster,
            level: level as u8,
            facing: aim_facing,
            dir,
            speed_per_tick: per_tick(rules::units(move_speed)),
            shard,
            elapsed_ticks: 0,
            total_ticks,
            hits_done: 0,
        });
        true
    }

    fn begin_starbreaker_mod(
        &mut self,
        caster: Entity,
        level: usize,
        shard: bool,
        total_ticks: u16,
    ) {
        let shard_mr = self
            .ab_int(caster, STARBREAKER_DATA, "immunity_resist", level)
            .clamp(0, 100) as i16;
        let shard_slow = self
            .ab_int(caster, STARBREAKER_DATA, "shard_movement_penalty", level)
            .clamp(0, 100) as i16;
        let (flags, delta) = if shard {
            (
                ModFlags::DEBUFF_IMMUNE.and(ModFlags::DISARMED),
                StatDelta {
                    magic_resist_pct: shard_mr,
                    move_speed_pct: -shard_slow,
                    ..StatDelta::ZERO
                },
            )
        } else {
            (ModFlags::DISARMED.and(ModFlags::SILENCED), StatDelta::ZERO)
        };
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::STARBREAKER_CASTER,
                dispel: CoreDispel::No,
                stackable: false,
                delta,
                flags,
            },
            Some(caster),
            Ab::STARBREAKER,
            Some(u32::from(total_ticks) + 1),
        );
        self.refresh_stats_of(caster);
        if !shard {
            self.forget_walk(caster);
        }
    }

    fn end_starbreaker_mod(&mut self, caster: Entity) {
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::STARBREAKER_CASTER
        });
        self.refresh_stats_of(caster);
    }

    /// W — Celestial Hammer: throws hammer toward target up to `range`, dealing Magical damage
    /// outbound, pausing, and returning. Casting Converge pulls caster and hammer together leaving
    /// a burning slow trail.
    pub(crate) fn cast_celestial_hammer(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::CELESTIAL_HAMMER, target, Some(0))
        else {
            return false;
        };
        let dest = self.celestial_hammer_destination(caster, level, from, to);
        let speed = self
            .ab_int(caster, CELESTIAL_HAMMER_DATA, "projectile_speed", level)
            .max(1);
        let radius = self.ab_int(caster, CELESTIAL_HAMMER_DATA, "projectile_radius", level);
        let damage = self.ab_int(caster, CELESTIAL_HAMMER_DATA, "hammer_damage", level);
        let pause_left = self
            .ab_ticks(caster, CELESTIAL_HAMMER_DATA, "pause_duration", level)
            .min(u32::from(u16::MAX)) as u16;
        let burn_dps = self.ab_int(caster, CELESTIAL_HAMMER_DATA, "burn_damage", level);
        let burn_interval = self
            .ab_ticks(caster, CELESTIAL_HAMMER_DATA, "burn_interval", level)
            .max(1) as u16;
        let burn_ticks = self
            .ab_ticks(
                caster,
                CELESTIAL_HAMMER_DATA,
                "flare_debuff_duration",
                level,
            )
            .max(1);
        let flare_radius = self.ab_int(caster, CELESTIAL_HAMMER_DATA, "flare_radius", level);
        let move_slow_pct = self
            .ab_int(caster, CELESTIAL_HAMMER_DATA, "move_slow", level)
            .clamp(0, 100) as i16;
        let targets_allies =
            self.ab_int(caster, CELESTIAL_HAMMER_DATA, "targets_allies", level) > 0;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        self.dawnbreaker.hammers.retain(|h| h.owner != caster);
        if self.dawnbreaker.hammers.len() >= MAX_CELESTIAL_HAMMERS {
            self.dawnbreaker.hammers.remove(0);
        }
        self.dawnbreaker.hammers.push(CelestialHammerFlight {
            owner: caster,
            team: side,
            level: level as u8,
            phase: HammerPhase::Outbound,
            pos: from,
            target: dest,
            midpoint: dest,
            speed_per_tick: per_tick(rules::units(speed)),
            radius,
            damage,
            damage_amp_bp: amp,
            pause_left,
            burn_dps,
            burn_interval,
            burn_ticks,
            flare_radius,
            move_slow_pct,
            targets_allies,
            hit_out: Vec::new(),
            hit_back: Vec::new(),
            trail_accum: Fixed::ZERO,
        });
        true
    }

    fn celestial_hammer_destination(
        &self,
        caster: Entity,
        level: usize,
        from: Vec2,
        to: Vec2,
    ) -> Vec2 {
        let fallback = self
            .transform
            .get(caster)
            .map_or(bota_proto::Angle::default(), |t| t.facing);
        let dir = unit_dir(from, to, fallback);
        let max_range = rules::units(
            self.ab_int(caster, CELESTIAL_HAMMER_DATA, "range", level)
                .max(1),
        );
        if to == from {
            clamp_to_map(Vec2 {
                x: Fixed {
                    raw: from.x.raw
                        + ((i64::from(dir.x.raw) * i64::from(max_range.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
                y: Fixed {
                    raw: from.y.raw
                        + ((i64::from(dir.y.raw) * i64::from(max_range.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
            })
        } else if from.within(to, max_range) {
            clamp_to_map(to)
        } else {
            clamp_to_map(move_towards(from, to, max_range))
        }
    }

    /// D — Converge: pulls Dawnbreaker and her active Celestial Hammer together, leaving a
    /// burning slow fire trail along Dawnbreaker's path.
    pub(crate) fn cast_converge(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let Some(cpos) = self.pos(caster) else {
            return false;
        };
        let Some(h) = self.dawnbreaker.hammers.iter_mut().find(|h| {
            h.owner == caster && matches!(h.phase, HammerPhase::Outbound | HammerPhase::Paused)
        }) else {
            return false;
        };
        h.midpoint = Vec2 {
            x: Fixed {
                raw: ((i64::from(cpos.x.raw) + i64::from(h.pos.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(cpos.y.raw) + i64::from(h.pos.y.raw)) / 2) as i32,
            },
        };
        h.phase = HammerPhase::Converging;
        h.trail_accum = Fixed::ZERO;
        self.forget_walk(caster);
        true
    }

    /// E — Luminosity crit multiplier lookup for `strike.rs` highest-crit resolution.
    pub(crate) fn apply_luminosity_crit(
        &self,
        attacker: Entity,
        on: Entity,
        boost: &mut super::strike::Boost,
    ) {
        if self.broken(attacker) || self.wears_illusion(attacker) || !self.foes(attacker, on) {
            return;
        }
        let lvl = self.carried_level(attacker, Ab::LUMINOSITY);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let needed = self
            .ab_int(attacker, LUMINOSITY_DATA, "attack_count", idx)
            .max(1) as u16;
        let stacks = self.luminosity_stacks(attacker);
        if stacks >= needed {
            let mult = self.ab_int(attacker, LUMINOSITY_DATA, "bonus_damage", idx);
            if mult > boost.crit_pct {
                boost.crit_pct = mult;
            }
            boost.critical = true;
        }
    }

    #[cfg(test)]
    pub(crate) fn luminosity_crit_check(
        &self,
        attacker: Entity,
        on: Entity,
        existing_crit_pct: i32,
    ) -> (bool, i32) {
        let mut boost = super::strike::Boost {
            crit_pct: existing_crit_pct,
            critical: existing_crit_pct > 100,
            phantom: None,
            chain: None,
            split: None,
            accurate: false,
            proc: None,
            chaos_strike: false,
            marksmanship_bonus: 0,
            ignore_base_armor: false,
        };
        self.apply_luminosity_crit(attacker, on, &mut boost);
        (boost.critical, boost.crit_pct)
    }

    fn luminosity_stacks(&self, unit: Entity) -> u16 {
        self.modifiers
            .get(unit)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::LUMINOSITY_BUFF,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    /// E — Luminosity on-attack-landed: accumulates stacks or consumes empowered crit buff to heal
    /// Dawnbreaker and nearby allied heroes via `restoration::heal`.
    pub(crate) fn on_attack_landed_dawnbreaker(
        &mut self,
        attacker: Entity,
        target: Entity,
        dealt: i32,
    ) {
        if self.broken(attacker)
            || self.wears_illusion(attacker)
            || !self.alive(attacker)
            || !self.foes(attacker, target)
        {
            return;
        }
        let lvl = self.carried_level(attacker, Ab::LUMINOSITY);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let needed = self
            .ab_int(attacker, LUMINOSITY_DATA, "attack_count", idx)
            .max(1) as u16;
        let stacks = self.luminosity_stacks(attacker);

        if stacks >= needed {
            // Consume Luminosity buff and heal self + nearby allied heroes.
            self.remove_modifiers_where(attacker, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::LUMINOSITY_BUFF
            });
            self.heal_with_luminosity(attacker, target, dealt, idx);
        } else {
            let next = (stacks + 1).min(needed);
            self.remove_modifiers_where(attacker, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == Ef::LUMINOSITY_BUFF
            });
            self.apply_ability_mod(
                attacker,
                Mk::Stacks {
                    effect: Ef::LUMINOSITY_BUFF,
                    dispel: CoreDispel::No,
                    stacks: next,
                    max_stacks: needed,
                    per_stack: StatDelta::ZERO,
                },
                Some(attacker),
                Ab::LUMINOSITY,
                None,
            );
        }
    }

    fn heal_with_luminosity(&mut self, attacker: Entity, target: Entity, dealt: i32, idx: usize) {
        if dealt > 0 {
            let heal_pct = self.ab_int(attacker, LUMINOSITY_DATA, "heal_pct", idx);
            let creep_pct = self.ab_int(attacker, LUMINOSITY_DATA, "heal_from_creeps", idx);
            let ally_pct = self.ab_int(attacker, LUMINOSITY_DATA, "allied_healing_pct", idx);
            let heal_radius = self.ab_int(attacker, LUMINOSITY_DATA, "heal_radius", idx);

            let mut self_heal = (i64::from(dealt) * i64::from(heal_pct) / 100) as i32;
            if !self.is_hero(target) {
                self_heal = (i64::from(self_heal) * i64::from(creep_pct) / 100) as i32;
            }
            if self_heal > 0 {
                let healed = super::restoration::heal(
                    attacker,
                    Fixed::from_int(self_heal),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (attacker, Inflictor::Ability(Ab::LUMINOSITY)),
                        attacker,
                        healed.to_int(),
                        0,
                    );
                }
                let ally_heal = (i64::from(self_heal) * i64::from(ally_pct) / 100) as i32;
                if ally_heal > 0
                    && let Some(pos) = self.pos(attacker)
                {
                    let allies = self.allies_in_radius(attacker, pos, heal_radius, true);
                    for ally in allies {
                        if ally == attacker || !self.is_hero(ally) {
                            continue;
                        }
                        let a_healed = super::restoration::heal(
                            ally,
                            Fixed::from_int(ally_heal),
                            None,
                            &self.stats,
                            &mut self.health,
                            &mut self.modifiers,
                        );
                        if a_healed > Fixed::ZERO {
                            self.tell_healed(
                                (attacker, Inflictor::Ability(Ab::LUMINOSITY)),
                                ally,
                                a_healed.to_int(),
                                0,
                            );
                        }
                    }
                }
            }
        }
    }

    /// R — Solar Guardian channel start: anchors on nearest living allied hero (within
    /// `max_offset_distance` of target point), forces daytime, and begins pulsing damage & heal.
    pub(crate) fn solar_guardian_start(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let level = level_of(self, caster, Ab::SOLAR_GUARDIAN);
        let (_, to, side) =
            self.validate_point_cast(caster, Ab::SOLAR_GUARDIAN, target, Some(0))?;
        let center = self.solar_guardian_center(caster, level, side, to)?;
        let radius = self.ab_int(caster, SOLAR_GUARDIAN_DATA, "radius", level);
        let pulse_damage = self.ab_int(caster, SOLAR_GUARDIAN_DATA, "base_damage", level);
        let pulse_heal = self.ab_int(caster, SOLAR_GUARDIAN_DATA, "base_heal", level);
        let land_damage = self.ab_int(caster, SOLAR_GUARDIAN_DATA, "land_damage", level);
        let land_stun_ticks = self
            .ab_ticks(caster, SOLAR_GUARDIAN_DATA, "land_stun_duration", level)
            .max(1);
        let pulse_interval = self
            .ab_ticks(caster, SOLAR_GUARDIAN_DATA, "pulse_interval", level)
            .max(1) as u16;
        let base_air = self
            .ab_ticks(caster, SOLAR_GUARDIAN_DATA, "airtime_duration", level)
            .max(1);
        let scepter = self.has_scepter(caster);
        let scepter_air = if scepter {
            self.ab_ticks(caster, SOLAR_GUARDIAN_DATA, "airtime_scepter_bonus", level)
        } else {
            0
        };
        let airtime_left = base_air
            .saturating_add(scepter_air)
            .min(u32::from(u16::MAX)) as u16;
        let scepter_speed = self.ab_int(
            caster,
            SOLAR_GUARDIAN_DATA,
            "airtime_scepter_movement_speed",
            level,
        );
        let scepter_aura_ticks = if scepter {
            self.ab_ticks(caster, SOLAR_GUARDIAN_DATA, "scepter_aura_duration", level)
        } else {
            0
        };
        self.extend_solar_day(caster, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        self.dawnbreaker.guardians.retain(|g| g.owner != caster);
        if self.dawnbreaker.guardians.len() >= MAX_SOLAR_GUARDIANS {
            self.dawnbreaker.guardians.remove(0);
        }
        self.dawnbreaker.guardians.push(SolarGuardianFlight {
            owner: caster,
            team: side,
            level: level as u8,
            center,
            radius,
            pulse_damage,
            pulse_heal,
            land_damage,
            land_stun_ticks,
            damage_amp_bp: amp,
            pulse_interval,
            next_pulse_in: 1,
            airborne: false,
            airtime_left,
            scepter,
            scepter_move_speed: per_tick(rules::units(scepter_speed)),
            scepter_aura_ticks,
        });
        plain(true)
    }

    fn extend_solar_day(&mut self, caster: Entity, level: usize) {
        let day_ticks = self.ab_ticks(caster, SOLAR_GUARDIAN_DATA, "daytime_duration", level);
        if day_ticks > 0 {
            let until = self.tick.saturating_add(day_ticks);
            self.dawnbreaker.solar_day_until = self.dawnbreaker.solar_day_until.max(until);
        }
    }

    fn solar_guardian_center(
        &self,
        caster: Entity,
        level: usize,
        side: bota_proto::Team,
        to: Vec2,
    ) -> Option<Vec2> {
        let max_offset =
            rules::units(self.ab_int(caster, SOLAR_GUARDIAN_DATA, "max_offset_distance", level));
        // Find nearest living allied hero (excluding caster).
        let nearest_ally = self
            .entities
            .iter()
            .filter(|&e| {
                e != caster
                    && self.alive(e)
                    && self.team.get(e) == Some(&side)
                    && self.is_hero(e)
                    && !self.wears_illusion(e)
            })
            .filter_map(|e| {
                let p = self.pos(e)?;
                Some((p.distance_squared(to), e.index().0, p))
            })
            .min_by_key(|&(d2, idx, _)| (d2, idx))
            .map(|(_, _, p)| p)?;

        Some(if nearest_ally.within(to, max_offset) {
            clamp_to_map(to)
        } else {
            clamp_to_map(move_towards(nearest_ally, to, max_offset))
        })
    }

    /// R — Solar Guardian per-tick channel hook: pulses Magical damage + allied heal every 0.5s.
    pub(crate) fn solar_guardian_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self
            .dawnbreaker
            .guardians
            .iter()
            .position(|g| g.owner == caster && !g.airborne)
        else {
            return false;
        };
        let fire = {
            let g = &mut self.dawnbreaker.guardians[idx];
            if g.next_pulse_in <= 1 {
                g.next_pulse_in = g.pulse_interval;
                true
            } else {
                g.next_pulse_in -= 1;
                false
            }
        };
        if fire {
            let g = self.dawnbreaker.guardians[idx].clone();
            self.pulse_solar_guardian(&g);
        }
        true
    }

    /// R — Solar Guardian channel cancelled: aborts before takeoff.
    pub(crate) fn solar_guardian_cancel(&mut self, caster: Entity, _target: Target) {
        self.dawnbreaker
            .guardians
            .retain(|g| !(g.owner == caster && !g.airborne));
    }

    /// R — Solar Guardian channel completed: Dawnbreaker leaps into the air (invulnerable) until
    /// `airtime_left` expires or `DAWNBREAKER_LAND` is cast.
    pub(crate) fn solar_guardian_complete(&mut self, caster: Entity, _target: Target) {
        let Some(g) = self
            .dawnbreaker
            .guardians
            .iter_mut()
            .find(|g| g.owner == caster && !g.airborne)
        else {
            return;
        };
        g.airborne = true;
        let dur = u32::from(g.airtime_left) + 2;
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::SOLAR_GUARDIAN_AIR,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::OUT_OF_WORLD.and(ModFlags::FLYING),
            },
            Some(caster),
            Ab::SOLAR_GUARDIAN,
            Some(dur),
        );
        self.forget_walk(caster);
        self.refresh_stats_of(caster);
    }

    /// F — Land (`dawnbreaker_land`): lands immediately while airborne during Solar Guardian.
    pub(crate) fn cast_dawnbreaker_land(&mut self, caster: Entity) -> bool {
        let Some(idx) = self
            .dawnbreaker
            .guardians
            .iter()
            .position(|g| g.owner == caster && g.airborne)
        else {
            return false;
        };
        let flight = self.dawnbreaker.guardians.remove(idx);
        self.finish_solar_guardian_landing(&flight);
        true
    }

    fn pulse_solar_guardian(&mut self, g: &SolarGuardianFlight) {
        let enemies = self.enemy_area_targets(g.owner, g.center, g.radius, true);
        for enemy in enemies {
            self.push_spell_hit(
                Some(g.owner),
                Ab::SOLAR_GUARDIAN,
                enemy,
                g.pulse_damage,
                Dk::Magical,
                g.damage_amp_bp,
            );
        }
        let allies = self.allies_in_radius(g.owner, g.center, g.radius, true);
        for ally in allies {
            if !self.is_hero(ally) {
                continue;
            }
            let healed = super::restoration::heal(
                ally,
                Fixed::from_int(g.pulse_heal),
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (g.owner, Inflictor::Ability(Ab::SOLAR_GUARDIAN)),
                    ally,
                    healed.to_int(),
                    0,
                );
            }
        }
    }

    fn finish_solar_guardian_landing(&mut self, g: &SolarGuardianFlight) {
        self.remove_modifiers_where(g.owner, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::SOLAR_GUARDIAN_AIR
        });
        if self.alive(g.owner) {
            let landed = self.resolve_landing_for(g.owner, clamp_to_map(g.center)).at;
            if let Some(t) = self.transform.get_mut(g.owner) {
                t.pos = landed;
            }
            self.forget_walk(g.owner);
            self.refresh_stats_of(g.owner);
        }
        let enemies = self.enemy_area_targets(g.owner, g.center, g.radius, true);
        for enemy in enemies {
            self.push_spell_hit(
                Some(g.owner),
                Ab::SOLAR_GUARDIAN,
                enemy,
                g.land_damage,
                Dk::Magical,
                g.damage_amp_bp,
            );
            if self.alive(enemy) && !self.is_debuff_immune(enemy) {
                self.apply_ability_mod(
                    enemy,
                    Mk::StatMod {
                        effect: Ef::SOLAR_GUARDIAN_STUN,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(g.owner),
                    Ab::SOLAR_GUARDIAN,
                    Some(g.land_stun_ticks),
                );
                self.refresh_stats_of(enemy);
            }
        }
        self.spawn_solar_guardian_aura(g);
    }

    fn spawn_solar_guardian_aura(&mut self, g: &SolarGuardianFlight) {
        if g.scepter && g.scepter_aura_ticks > 0 {
            self.spawn_ground_zone(GroundZone {
                owner: g.owner,
                team: g.team,
                ability: Ab::SOLAR_GUARDIAN,
                center: g.center,
                radius: g.radius,
                remaining_ticks: g.scepter_aura_ticks,
                interval_ticks: g.pulse_interval,
                next_tick_in: g.pulse_interval,
                damage: g.pulse_damage,
                damage_kind: Dk::Magical,
                damage_amp_bp: g.damage_amp_bp,
                is_heal: false,
                affect_enemies: true,
                affect_allies: false,
                pierces_bkb: true,
                heroes_only: false,
                modifier: None,
                modifier_ticks: 0,
                vision_radius: 0,
            });
            self.spawn_ground_zone(GroundZone {
                owner: g.owner,
                team: g.team,
                ability: Ab::SOLAR_GUARDIAN,
                center: g.center,
                radius: g.radius,
                remaining_ticks: g.scepter_aura_ticks,
                interval_ticks: g.pulse_interval,
                next_tick_in: g.pulse_interval,
                damage: g.pulse_heal,
                damage_kind: Dk::Magical,
                damage_amp_bp: 0,
                is_heal: true,
                affect_enemies: false,
                affect_allies: true,
                pierces_bkb: true,
                heroes_only: true,
                modifier: None,
                modifier_ticks: 0,
                vision_radius: 0,
            });
        }
    }

    /// Per-tick Dawnbreaker update: advances Starbreaker combos, Celestial Hammer flights,
    /// Solar Guardian airborne flights, and Break of Dawn daytime passive.
    pub(crate) fn tick_dawnbreaker(&mut self) {
        if self.dawnbreaker.solar_day_until > 0 && self.tick >= self.dawnbreaker.solar_day_until {
            self.dawnbreaker.solar_day_until = 0;
        }
        self.tick_starbreakers();
        self.tick_celestial_hammers();
        self.tick_solar_guardians();
        self.tick_break_of_dawn();
    }

    fn tick_starbreakers(&mut self) {
        if self.dawnbreaker.starbreakers.is_empty() {
            return;
        }
        let combos = std::mem::take(&mut self.dawnbreaker.starbreakers);
        let mut kept = Vec::with_capacity(combos.len());
        for mut sb in combos {
            if !self.alive(sb.caster) {
                self.end_starbreaker_mod(sb.caster);
                continue;
            }
            if !sb.shard && (self.held(sb.caster) || self.rooted(sb.caster)) {
                self.end_starbreaker_mod(sb.caster);
                continue;
            }
            sb.elapsed_ticks += 1;
            if !sb.shard
                && let Some(pos) = self.pos(sb.caster)
            {
                let next = clamp_to_map(Vec2 {
                    x: Fixed {
                        raw: pos.x.raw
                            + ((i64::from(sb.dir.x.raw) * i64::from(sb.speed_per_tick.raw))
                                >> Fixed::FRAC_BITS) as i32,
                    },
                    y: Fixed {
                        raw: pos.y.raw
                            + ((i64::from(sb.dir.y.raw) * i64::from(sb.speed_per_tick.raw))
                                >> Fixed::FRAC_BITS) as i32,
                    },
                });
                if let Some(t) = self.transform.get_mut(sb.caster) {
                    t.pos = next;
                }
                self.moved(sb.caster, pos, next);
            }

            let t1 = sb.total_ticks / 3;
            let t2 = (sb.total_ticks * 2) / 3;
            let t3 = sb.total_ticks;
            let lvl = usize::from(sb.level);

            if sb.hits_done == 0 && sb.elapsed_ticks >= t1 {
                sb.hits_done = 1;
                self.starbreaker_swipe(sb.caster, lvl);
            } else if sb.hits_done == 1 && sb.elapsed_ticks >= t2 {
                sb.hits_done = 2;
                self.starbreaker_swipe(sb.caster, lvl);
            } else if sb.hits_done == 2 && sb.elapsed_ticks >= t3 {
                sb.hits_done = 3;
                self.starbreaker_smash(sb.caster, lvl, sb.facing);
            }

            if sb.elapsed_ticks >= sb.total_ticks {
                self.end_starbreaker_mod(sb.caster);
            } else {
                kept.push(sb);
            }
        }
        self.dawnbreaker.starbreakers = kept;
    }

    fn starbreaker_swipe(&mut self, caster: Entity, level: usize) {
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let radius = self.ab_int(caster, STARBREAKER_DATA, "swipe_radius", level);
        let bonus = self.ab_int(caster, STARBREAKER_DATA, "swipe_damage", level);
        let slow_ticks = self
            .ab_ticks(caster, STARBREAKER_DATA, "sweep_stun_duration", level)
            .max(1);
        let slow_pct = self
            .ab_int(caster, STARBREAKER_DATA, "swipe_slow", level)
            .abs()
            .clamp(0, 100) as i16;
        let victims = self.enemy_area_targets(caster, pos, radius, true);
        for victim in victims {
            self.perform_instant_attack(InstantAttackSpec {
                true_strike: true,
                can_miss: false,
                roll_damage: true,
                bonus_flat_damage: bonus,
                reveal_attacker: true,
                ..InstantAttackSpec::with_procs(caster, victim)
            });
            if self.alive(victim) && !self.is_debuff_immune(victim) {
                self.apply_ability_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::STARBREAKER_SLOW,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(caster),
                    Ab::STARBREAKER,
                    Some(slow_ticks),
                );
                self.refresh_stats_of(victim);
            }
        }
    }

    fn starbreaker_smash(&mut self, caster: Entity, level: usize, facing: bota_proto::Angle) {
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let dist =
            rules::units(self.ab_int(caster, STARBREAKER_DATA, "smash_distance_from_hero", level));
        let smash_center = clamp_to_map(point_ahead(pos, facing, dist));
        let radius = self.ab_int(caster, STARBREAKER_DATA, "smash_radius", level);
        let bonus = self.ab_int(caster, STARBREAKER_DATA, "smash_damage", level);
        let stun_ticks = self
            .ab_ticks(caster, STARBREAKER_DATA, "smash_stun_duration", level)
            .max(1);
        let victims = self.enemy_area_targets(caster, smash_center, radius, true);
        for victim in victims {
            self.perform_instant_attack(InstantAttackSpec {
                true_strike: true,
                can_miss: false,
                roll_damage: true,
                bonus_flat_damage: bonus,
                reveal_attacker: true,
                ..InstantAttackSpec::with_procs(caster, victim)
            });
            if self.alive(victim) && !self.is_debuff_immune(victim) {
                self.apply_ability_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::STARBREAKER_SMASH_STUN,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(caster),
                    Ab::STARBREAKER,
                    Some(stun_ticks),
                );
                self.refresh_stats_of(victim);
            }
        }
    }

    fn tick_celestial_hammers(&mut self) {
        if self.dawnbreaker.hammers.is_empty() {
            return;
        }
        let hammers = std::mem::take(&mut self.dawnbreaker.hammers);
        let mut kept = Vec::with_capacity(hammers.len());
        for mut h in hammers {
            if !self.alive(h.owner) {
                continue;
            }
            match h.phase {
                HammerPhase::Outbound => {
                    let prev = h.pos;
                    let next = move_towards(prev, h.target, h.speed_per_tick);
                    h.pos = next;
                    self.hammer_hit_along(&mut h, prev, next, true);
                    if h.pos == h.target {
                        h.phase = HammerPhase::Paused;
                    }
                    kept.push(h);
                }
                HammerPhase::Paused => {
                    self.add_fow_viewer(h.team, h.pos, h.radius, 2);
                    if h.pause_left <= 1 {
                        h.phase = HammerPhase::Returning;
                    } else {
                        h.pause_left -= 1;
                    }
                    kept.push(h);
                }
                HammerPhase::Returning => {
                    let Some(cpos) = self.pos(h.owner) else {
                        continue;
                    };
                    let prev = h.pos;
                    let next = move_towards(prev, cpos, h.speed_per_tick);
                    h.pos = next;
                    self.hammer_hit_along(&mut h, prev, next, false);
                    if !h.pos.within(cpos, h.speed_per_tick) {
                        kept.push(h);
                    }
                }
                HammerPhase::Converging => {
                    let Some(cpos) = self.pos(h.owner) else {
                        continue;
                    };
                    if !self.converge_celestial_hammer(&mut h, cpos) {
                        kept.push(h);
                    }
                }
            }
        }
        self.dawnbreaker.hammers = kept;
    }

    fn converge_celestial_hammer(&mut self, h: &mut CelestialHammerFlight, cpos: Vec2) -> bool {
        let prev_h = h.pos;
        let next_h = move_towards(prev_h, h.midpoint, h.speed_per_tick);
        h.pos = next_h;
        self.hammer_hit_along(h, prev_h, next_h, false);

        let next_c = clamp_to_map(move_towards(cpos, h.midpoint, h.speed_per_tick));
        if let Some(t) = self.transform.get_mut(h.owner) {
            t.pos = next_c;
        }
        self.moved(h.owner, cpos, next_c);
        self.spawn_hammer_trail(h, cpos, next_c);

        let arrived = next_c == h.midpoint && next_h == h.midpoint;
        if arrived {
            let landed = self.resolve_landing_for(h.owner, next_c).at;
            if let Some(t) = self.transform.get_mut(h.owner) {
                t.pos = landed;
            }
            self.forget_walk(h.owner);
        }
        arrived
    }

    fn hammer_hit_along(
        &mut self,
        h: &mut CelestialHammerFlight,
        prev: Vec2,
        next: Vec2,
        outbound: bool,
    ) {
        let reach = self.widened_of(h.owner, h.radius);
        let hit_list = if outbound {
            &mut h.hit_out
        } else {
            &mut h.hit_back
        };
        let candidates = self.take_entity_snapshot();
        for other in candidates.iter().copied() {
            if hit_list.contains(&other) || !self.valid_area_enemy(h.team, other, true) {
                continue;
            }
            let Some(vpos) = self.pos(other) else {
                continue;
            };
            let hull = self.hull.get(other).map_or(Fixed::ZERO, |hl| hl.bound);
            if segment_distance_squared(vpos, prev, next) <= (reach + hull).squared_raw() {
                hit_list.push(other);
                self.push_spell_hit(
                    Some(h.owner),
                    Ab::CELESTIAL_HAMMER,
                    other,
                    h.damage,
                    Dk::Magical,
                    h.damage_amp_bp,
                );
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn spawn_hammer_trail(&mut self, h: &mut CelestialHammerFlight, from: Vec2, to: Vec2) {
        let moved_sq = (to - from).length_squared();
        let moved = Fixed {
            raw: isqrt64(moved_sq) as i32,
        };
        h.trail_accum += moved;
        let spacing = rules::units(h.flare_radius).max(Fixed::ONE);
        if h.trail_accum < spacing && to != h.midpoint {
            return;
        }
        h.trail_accum = Fixed::ZERO;
        let pulse_dmg = (i64::from(h.burn_dps) * i64::from(h.burn_interval)
            / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;
        let slow_mod = Mk::StatMod {
            effect: Ef::CELESTIAL_HAMMER_BURN,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -h.move_slow_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.spawn_ground_zone(GroundZone {
            owner: h.owner,
            team: h.team,
            ability: Ab::CELESTIAL_HAMMER,
            center: to,
            radius: h.flare_radius,
            remaining_ticks: h.burn_ticks,
            interval_ticks: h.burn_interval,
            next_tick_in: 1,
            damage: pulse_dmg,
            damage_kind: Dk::Magical,
            damage_amp_bp: h.damage_amp_bp,
            is_heal: false,
            affect_enemies: true,
            affect_allies: false,
            pierces_bkb: true,
            heroes_only: false,
            modifier: Some(slow_mod),
            modifier_ticks: u32::from(h.burn_interval) + 2,
            vision_radius: 0,
        });
        if h.targets_allies {
            self.spawn_ground_zone(GroundZone {
                owner: h.owner,
                team: h.team,
                ability: Ab::CELESTIAL_HAMMER,
                center: to,
                radius: h.flare_radius,
                remaining_ticks: h.burn_ticks,
                interval_ticks: h.burn_interval,
                next_tick_in: 1,
                damage: pulse_dmg,
                damage_kind: Dk::Magical,
                damage_amp_bp: 0,
                is_heal: true,
                affect_enemies: false,
                affect_allies: true,
                pierces_bkb: true,
                heroes_only: true,
                modifier: None,
                modifier_ticks: 0,
                vision_radius: 0,
            });
        }
    }

    fn tick_solar_guardians(&mut self) {
        if self.dawnbreaker.guardians.is_empty() {
            return;
        }
        let guardians = std::mem::take(&mut self.dawnbreaker.guardians);
        let mut kept = Vec::with_capacity(guardians.len());
        for mut g in guardians {
            if !self.alive(g.owner) {
                self.remove_modifiers_where(g.owner, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::SOLAR_GUARDIAN_AIR
                });
                continue;
            }
            if !g.airborne {
                kept.push(g);
                continue;
            }
            if g.scepter
                && g.scepter_move_speed > Fixed::ZERO
                && let Some(crate::game::UnitOrder::Move { pos: dest }) =
                    self.orders.get(g.owner).map(|o| o.current)
            {
                g.center = clamp_to_map(move_towards(g.center, dest, g.scepter_move_speed));
            }
            if g.next_pulse_in <= 1 {
                g.next_pulse_in = g.pulse_interval;
                self.pulse_solar_guardian(&g);
            } else {
                g.next_pulse_in -= 1;
            }
            if g.airtime_left <= 1 {
                self.finish_solar_guardian_landing(&g);
            } else {
                g.airtime_left -= 1;
                kept.push(g);
            }
        }
        self.dawnbreaker.guardians = kept;
    }

    fn tick_break_of_dawn(&mut self) {
        let is_day = !self.time_of_day().night;
        let candidates = self.snapshot_carrier(Carrier::Ability(Ab::BREAK_OF_DAWN), self.backwards);
        for unit in candidates.iter().copied() {
            if !self.alive(unit)
                || self.wears_illusion(unit)
                || self.carried_level(unit, Ab::BREAK_OF_DAWN) == 0
            {
                continue;
            }
            let had = self
                .modifiers
                .get(unit)
                .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::BREAK_OF_DAWN));
            if !is_day || self.broken(unit) {
                if had {
                    self.remove_modifiers_where(unit, RemovalReason::Expired, |h| {
                        h.kind.effect_id() == Ef::BREAK_OF_DAWN
                    });
                    self.refresh_stats_of(unit);
                }
                continue;
            }
            let dmg_pct = self
                .ab_int(unit, BREAK_OF_DAWN_DATA, "max_dmg_pct", 0)
                .clamp(0, 500) as i16;
            let heal_amp = self
                .ab_int(unit, BREAK_OF_DAWN_DATA, "heal_amp", 0)
                .clamp(0, 100) as i16;
            self.apply_ability_mod(
                unit,
                Mk::StatMod {
                    effect: Ef::BREAK_OF_DAWN,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        damage_pct: dmg_pct,
                        heal_amp_pct: heal_amp,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(unit),
                Ab::BREAK_OF_DAWN,
                Some(2),
            );
            if !had {
                self.refresh_stats_of(unit);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Clean teardown of all Dawnbreaker state on death, reincarnation, or ResetHero.
    pub(crate) fn teardown_dawnbreaker(&mut self, entity: Entity, full: bool) {
        self.dawnbreaker.starbreakers.retain(|s| s.caster != entity);
        self.dawnbreaker.hammers.retain(|h| h.owner != entity);
        self.dawnbreaker.guardians.retain(|g| g.owner != entity);
        if full {
            self.dawnbreaker.solar_day_until = 0;
        }
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::STARBREAKER_CASTER
                    | Ef::SOLAR_GUARDIAN_AIR
                    | Ef::LUMINOSITY_BUFF
                    | Ef::BREAK_OF_DAWN
            )
        });
    }
}

//! Execution systems for generic [`GroundZone`] and [`LinearWave`] spell primitives.

use bota_core::{ModifierKind, isqrt64, kind_def, segment_distance_squared};
use bota_proto::{Fixed, Inflictor, Team, UnitKind, Vec2};

use crate::game::{Entity, GroundZone, Hit, LinearWave, MAX_LINEAR_WAVE_HITS, World};

impl World {
    /// Spawns a bounded [`GroundZone`], evicting the oldest active zone (FIFO) when at
    /// [`MAX_GROUND_ZONES`](crate::game::MAX_GROUND_ZONES).
    pub fn spawn_ground_zone(&mut self, zone: GroundZone) {
        if zone.remaining_ticks == 0 {
            return;
        }
        self.register_owned_record(zone);
    }

    /// Advances all active [`GroundZone`] instances by one tick, firing periodic pulses and
    /// expiring zones whose `remaining_ticks` reach zero.
    pub(crate) fn tick_ground_zones(&mut self) {
        self.advance_owned_records(|world, zone: &mut GroundZone| {
            if zone.remaining_ticks == 0 {
                return false;
            }
            if zone.next_tick_in <= 1 {
                world.pulse_ground_zone(zone);
                zone.next_tick_in = zone.interval_ticks.max(1);
            } else {
                zone.next_tick_in -= 1;
            }
            zone.remaining_ticks -= 1;
            zone.remaining_ticks > 0
        });
    }

    fn pulse_ground_zone(&mut self, zone: &GroundZone) {
        if zone.ability == bota_proto::AbilityId::ECLIPSE {
            return;
        }
        let reach = self.widened_of(zone.owner, zone.radius);
        let with = Inflictor::Ability(zone.ability);
        if zone.ability == bota_proto::AbilityId::MIDNIGHT_PULSE {
            self.pulse_midnight_pulse(zone, reach);
            return;
        }
        if zone.ability == bota_proto::AbilityId::MYSTIC_FLARE {
            self.pulse_mystic_flare(zone, reach);
            return;
        }
        let candidates = self.take_entity_snapshot();
        for unit in candidates.iter().copied() {
            if self.valid_ground_zone_target(zone, unit, reach) {
                self.apply_ground_zone(zone, unit, with);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn valid_ground_zone_target(&self, zone: &GroundZone, unit: Entity, reach: Fixed) -> bool {
        if !self.alive(unit) {
            return false;
        }
        let (Some(u_team), Some(u_kind)) =
            (self.team.get(unit).copied(), self.kind.get(unit).copied())
        else {
            return false;
        };
        if zone.heroes_only {
            if u_kind != UnitKind::Hero {
                return false;
            }
        } else if !kind_def(u_kind).struck_by_area_spells || !kind_def(u_kind).selectable {
            return false;
        }
        let is_ally = u_team == zone.team;
        if (is_ally && !zone.affect_allies) || (!is_ally && !zone.affect_enemies) {
            return false;
        }
        if self
            .stats
            .get(unit)
            .is_none_or(|s| s.out_of_world || s.invulnerable)
        {
            return false;
        }
        if !is_ally {
            if self.is_spell_blocked(unit, zone.pierces_bkb) {
                return false;
            }
            let immune =
                self.is_debuff_immune(unit) || self.stats.get(unit).is_some_and(|s| s.spell_immune);
            // Under Dota 7.42 Debuff Immunity, Magical AoE spell damage hits BKB'd enemies
            // (mitigated by BKB's +60% MR), while non-piercing debuffs attach dormantly
            // and remain suppressed via `modifier_suppressed_by_immunity`.
            if !zone.pierces_bkb
                && immune
                && (zone.is_heal || zone.damage_kind != bota_proto::DamageKind::Magical)
            {
                return false;
            }
        }
        let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
        if !self
            .pos(unit)
            .is_some_and(|p| p.within(zone.center, reach + hull))
        {
            return false;
        }
        true
    }

    fn apply_ground_zone(&mut self, zone: &GroundZone, unit: Entity, with: Inflictor) {
        if zone.damage > 0 {
            if zone.is_heal {
                let healed = super::restoration::heal_from(
                    Some(zone.owner),
                    unit,
                    Fixed::from_int(zone.damage),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed((zone.owner, with), unit, healed.to_int(), 0);
                }
            } else {
                let mut hit = Hit::spell(
                    Some(zone.owner),
                    Some(with),
                    unit,
                    zone.damage,
                    zone.damage_kind,
                    zone.damage_amp_bp,
                );
                if zone.pierces_bkb {
                    hit = hit.with_pierces_immunity(true);
                }
                self.hits.push_back(hit);
            }
        }

        if let Some(mut mod_kind) = zone.modifier {
            if let ModifierKind::Periodic { ref mut since, .. } = mod_kind {
                *since = self.tick;
            }
            let dur = (zone.modifier_ticks > 0).then_some(zone.modifier_ticks);
            self.apply_ability_stat_mod(unit, mod_kind, Some(zone.owner), zone.ability, dur);
        }
    }

    pub(in crate::game) fn ground_zone_sights(
        &self,
    ) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.owned_effects
            .records
            .ground_zones
            .iter()
            .filter(|zone| zone.vision_radius > 0 && zone.remaining_ticks > 0)
            .map(|zone| (zone.team, zone.center, zone.vision_radius, false))
    }

    pub(crate) fn linear_wave_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.owned_effects
            .records
            .linear_waves
            .iter()
            .filter(|wave| wave.vision_radius > 0)
            .map(|wave| (wave.team, wave.pos, wave.vision_radius, false))
    }

    /// Spawns a bounded [`LinearWave`], evicting the oldest active wave (FIFO) when at
    /// [`MAX_LINEAR_WAVES`](crate::game::MAX_LINEAR_WAVES).
    pub fn spawn_linear_wave(&mut self, wave: LinearWave) {
        if wave.distance_left <= Fixed::ZERO || wave.speed_per_tick <= Fixed::ZERO {
            return;
        }
        self.register_owned_record(wave);
    }

    /// Advances all active [`LinearWave`] instances by one tick, applying damage, stun, and
    /// modifiers once per struck enemy along the expanding cone trajectory.
    pub(crate) fn tick_linear_waves(&mut self) {
        self.advance_owned_records(Self::advance_linear_wave);
    }

    fn advance_linear_wave(&mut self, wave: &mut LinearWave) -> bool {
        if wave.distance_left <= Fixed::ZERO || wave.speed_per_tick <= Fixed::ZERO {
            return false;
        }
        let prev_pos = wave.pos;
        let step = wave
            .speed_per_tick
            .max(Fixed::EPSILON)
            .min(wave.distance_left);
        let next_pos = advance_along_dir(prev_pos, wave.dir, step);
        let total = wave.total_distance.raw.max(1);
        let prev_traveled = (total - wave.distance_left.raw).clamp(0, total);
        wave.pos = next_pos;
        wave.distance_left = (wave.distance_left - step).max(Fixed::ZERO);
        let cur_traveled = (total - wave.distance_left.raw).clamp(0, total);

        let prev_base_r = wave.start_radius
            + (i64::from(wave.end_radius - wave.start_radius) * i64::from(prev_traveled)
                / i64::from(total)) as i32;
        let cur_base_r = wave.start_radius
            + (i64::from(wave.end_radius - wave.start_radius) * i64::from(cur_traveled)
                / i64::from(total)) as i32;
        let prev_r = self.widened_of(wave.owner, prev_base_r);
        let cur_r = self.widened_of(wave.owner, cur_base_r);
        let seg_r = prev_r.max(cur_r);
        if wave.ability == bota_proto::AbilityId::WAVE_OF_TERROR {
            self.on_wave_of_terror_step(wave.owner, wave.team, next_pos);
        }

        let candidates = self.take_entity_snapshot();
        for other in candidates.iter().copied() {
            if wave.hit.len() >= MAX_LINEAR_WAVE_HITS {
                break;
            }
            if wave.hit.contains(&other) || !self.valid_linear_wave_enemy(wave, other) {
                continue;
            }
            let Some(vpos) = self.pos(other) else {
                continue;
            };
            let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
            let hits = vpos.within(next_pos, cur_r + hull)
                || vpos.within(prev_pos, prev_r + hull)
                || segment_distance_squared(vpos, prev_pos, next_pos)
                    <= (seg_r + hull).squared_raw();
            if !hits {
                continue;
            }
            wave.hit.push(other);
            self.hit_with_linear_wave(wave, other);
        }
        self.recycle_entity_snapshot(candidates);

        wave.distance_left > Fixed::ZERO
    }

    fn hit_with_linear_wave(&mut self, wave: &LinearWave, other: Entity) {
        let with = Inflictor::Ability(wave.ability);
        if wave.damage > 0 {
            let mut hit = Hit::spell(
                Some(wave.owner),
                Some(with),
                other,
                wave.damage,
                wave.damage_kind,
                wave.damage_amp_bp,
            );
            if wave.pierces_bkb {
                hit = hit.with_pierces_immunity(true);
            }
            self.hits.push_back(hit);
        }
        if let Some(level) = wave.shadow_poison_level {
            self.apply_shadow_poison_stack(wave.owner, other, usize::from(level));
        }
        if wave.stun_ticks > 0 && (wave.pierces_bkb || !self.is_debuff_immune(other)) {
            self.apply_ability_mod(
                other,
                ModifierKind::Stunned,
                Some(wave.owner),
                wave.ability,
                Some(u32::from(wave.stun_ticks)),
            );
        }
        if let Some(mut mod_kind) = wave.modifier {
            if let ModifierKind::Periodic { ref mut since, .. } = mod_kind {
                *since = self.tick;
            }
            let dur = (wave.modifier_ticks > 0).then_some(wave.modifier_ticks);
            self.apply_ability_mod(other, mod_kind, Some(wave.owner), wave.ability, dur);
        }
        if wave.stun_ticks > 0 || wave.modifier.is_some() {
            self.ensure_stats(other);
        }
        if wave.ability == bota_proto::AbilityId::WAVE_OF_TERROR {
            self.on_wave_of_terror_hit_hero(wave.owner, other);
        }
    }

    fn valid_linear_wave_enemy(&self, wave: &LinearWave, other: Entity) -> bool {
        if wave.shadow_poison_level.is_some() {
            return self.valid_area_enemy(wave.team, other, true)
                || (self.alive(other)
                    && self.team.get(other).is_some_and(|&team| team != wave.team)
                    && self.stats.get(other).is_some_and(|stats| stats.disrupted));
        }
        let allow_bkb = wave.pierces_bkb || wave.damage_kind == bota_proto::DamageKind::Magical;
        self.valid_area_enemy(wave.team, other, allow_bkb)
    }
}

fn advance_along_dir(pos: Vec2, dir: Vec2, step: Fixed) -> Vec2 {
    let dx = i64::from(dir.x.raw);
    let dy = i64::from(dir.y.raw);
    let len = isqrt64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    if len <= 0 {
        return Vec2 {
            x: pos.x + step,
            y: pos.y,
        };
    }
    let sx = (i128::from(dx) * i128::from(step.raw) / i128::from(len))
        .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    let sy = (i128::from(dy) * i128::from(step.raw) / i128::from(len))
        .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    Vec2 {
        x: Fixed {
            raw: pos.x.raw.saturating_add(sx),
        },
        y: Fixed {
            raw: pos.y.raw.saturating_add(sy),
        },
    }
}

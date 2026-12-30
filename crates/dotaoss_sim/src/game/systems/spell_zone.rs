//! Execution systems for generic [`GroundZone`] spell primitives.

use dotaoss_core::{ModifierKind, kind_def};
use dotaoss_proto::{AbilityId, Fixed, Inflictor, Team, UnitKind, Vec2};

use super::modifiers::ApplyCtx;
use crate::game::{
    Entity, GroundImpact, GroundImpactPayload, GroundZone, Hit, Modifier, ModifierWithExtra, World,
};

impl World {
    /// Spawns a bounded [`GroundZone`], evicting the oldest active zone (FIFO) when at
    /// [`MAX_GROUND_ZONES`](crate::game::MAX_GROUND_ZONES).
    pub fn spawn_ground_zone(&mut self, zone: GroundZone) {
        if zone.remaining_ticks == 0 {
            return;
        }
        let zones = &self.owned_effects.records.ground_zones;
        let oldest = (zones.iter().len() >= crate::game::MAX_GROUND_ZONES)
            .then(|| zones.iter().next().copied())
            .flatten();
        self.dirty_stats.water_changed |= oldest.is_some_and(|zone| zone.water.is_some());
        self.register_owned_record(zone);
        if let Some(GroundImpact {
            payload: GroundImpactPayload::Mad(barrel),
            ..
        }) = oldest.and_then(|zone| zone.impact)
            && let Some(unit) = barrel.unit.filter(|&unit| self.alive(unit))
        {
            self.despawn(unit);
        }
    }

    /// Advances all active [`GroundZone`] instances by one tick, firing periodic pulses and
    /// expiring zones whose `remaining_ticks` reach zero.
    pub fn tick_ground_zones(&mut self) {
        self.advance_owned_records(|world, zone: &mut GroundZone| {
            if let Some(host) = zone.host
                && let Some(at) = world.pos(host)
            {
                zone.center = at;
            }
            if let Some(water) = zone.water {
                zone.remaining_ticks = water.expires_at.saturating_sub(world.tick);
                world.dirty_stats.water_changed |= zone.remaining_ticks == 0;
                return zone.remaining_ticks != 0;
            }
            if let Some(impact) = zone.impact {
                zone.remaining_ticks = impact.land_at.saturating_sub(world.tick);
                return zone.remaining_ticks > 0 || world.land_ground_impact(zone, impact);
            }
            if zone.remaining_ticks == 0 {
                return false;
            }
            if zone.keeps_modifier {
                world.keep_zone_modifier(zone);
            }
            if let Some(period) = zone.period {
                if zone.next_tick_in <= 1 {
                    world.pulse_ground_zone(zone);
                    zone.next_tick_in = period.nearest_ticks().max(1);
                } else {
                    zone.next_tick_in -= 1;
                }
            }
            zone.remaining_ticks -= 1;
            zone.remaining_ticks > 0
        });
    }

    fn land_ground_impact(&mut self, zone: &mut GroundZone, impact: GroundImpact) -> bool {
        self.fell_ground_zone_trees(zone);
        match impact.payload {
            GroundImpactPayload::SplitEarth {
                repeats_left,
                interval,
                radius_increase,
            } => {
                self.land_split_earth(
                    zone.owner,
                    zone.center,
                    zone.radius,
                    zone.damage,
                    zone.modifier_ticks,
                );
                if repeats_left > 0 && interval > 0 {
                    zone.radius = zone.radius.saturating_add(radius_increase);
                    zone.remaining_ticks = interval;
                    zone.impact = Some(GroundImpact {
                        land_at: self.tick + interval,
                        payload: GroundImpactPayload::SplitEarth {
                            repeats_left: repeats_left - 1,
                            interval,
                            radius_increase,
                        },
                    });
                    return true;
                }
            }
            GroundImpactPayload::Starfall { target, secondary } => {
                self.land_starfall(zone, target, secondary)
            }
            GroundImpactPayload::Mad(barrel) => self.land_mad_barrel(barrel),
            GroundImpactPayload::Turret { level, scepter } => {
                self.land_turret_zone(zone, level, scepter)
            }
            GroundImpactPayload::Offering { level } => {
                self.land_chaotic_offering(
                    zone.owner,
                    usize::from(level),
                    zone.center,
                    zone.radius,
                    zone.modifier_ticks,
                );
            }
        }
        false
    }

    fn fell_ground_zone_trees(&mut self, zone: &GroundZone) {
        if zone.fells_trees {
            let reach = self.ability_reach_units(zone.owner, zone.ability, zone.radius);
            self.fell_trees_along(zone.center, zone.center, reach, zone.owner);
        }
    }

    fn pulse_ground_zone(&mut self, zone: &GroundZone) {
        let refresh: Option<fn(&mut World, &GroundZone)> = match zone.ability {
            AbilityId::ECLIPSE => return,
            AbilityId::CHRONOSPHERE => Some(Self::apply_chronosphere),
            AbilityId::SMOKE_SCREEN => Some(Self::apply_smoke_screen),
            _ => None,
        };
        if let Some(refresh) = refresh {
            if zone.remaining_ticks > 1 {
                refresh(self, zone);
            }
            return;
        }
        self.fell_ground_zone_trees(zone);
        let reach = self.ground_zone_reach(zone);
        let with = Inflictor::Ability(zone.ability);
        if zone.ability == dotaoss_proto::AbilityId::MIDNIGHT_PULSE {
            self.pulse_midnight_pulse(zone, reach);
            return;
        }
        if zone.ability == dotaoss_proto::AbilityId::MYSTIC_FLARE {
            self.pulse_mystic_flare(zone, reach);
            return;
        }
        self.each_in_ground_zone(zone, reach, |world, unit| {
            world.apply_ground_zone(zone, unit, with);
        });
    }

    fn ground_zone_reach(&self, zone: &GroundZone) -> Fixed {
        self.ability_reach(zone.owner, zone.ability, zone.radius)
    }

    /// Does `act` to everything the zone affects within `reach` of its centre.
    fn each_in_ground_zone(
        &mut self,
        zone: &GroundZone,
        reach: Fixed,
        mut act: impl FnMut(&mut Self, Entity),
    ) {
        let candidates = self.take_entity_snapshot();
        for unit in candidates.iter().copied() {
            if self.valid_ground_zone_target(zone, unit, reach) {
                act(self, unit);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Keeps a zone's modifier on everything that stands in it for another `modifier_ticks`. Whoever
    /// did not wear it yet takes the zone's `damage` as well.
    fn keep_zone_modifier(&mut self, zone: &GroundZone) {
        let Some(modifier) = zone.modifier else {
            return;
        };
        let reach = self.ground_zone_reach(zone);
        self.each_in_ground_zone(zone, reach, |world, unit| {
            let mut worn = Modifier::from_delta(
                modifier,
                Some(zone.owner),
                Some(Inflictor::Ability(zone.ability)),
                Some(zone.modifier_ticks),
            );
            if zone.damage_fraction != 0 && matches!(modifier.kind, ModifierKind::Periodic { .. }) {
                worn = worn.with_damage_fraction(zone.damage_fraction);
            }
            if world.keep_worn(unit, worn) {
                world.damage_in_ground_zone(zone, unit, Inflictor::Ability(zone.ability));
            }
        });
    }

    /// Keeps on `unit` what a zone or an aura lays on whoever stands in it, for as long as `fresh`
    /// lasts: one instance however many overlap, beating by the clock it has. Tells whether `unit`
    /// has come to wear it just now. One that refuses it has not, nor has one with no room left:
    /// what makes room for it there comes back for its place, and the two would take turns.
    pub fn keep_worn(&mut self, unit: Entity, mut fresh: ModifierWithExtra) -> bool {
        if let ModifierKind::Periodic { ref mut since, .. } = fresh.modifier.kind {
            *since = self.tick;
        }
        let mut newcomer = true;
        if let Some(on_it) = self.modifiers.get(unit) {
            if on_it.kept_by_another(&fresh.modifier) {
                return false;
            }
            newcomer = !on_it.is_replaced_by(&fresh.modifier);
            on_it.go_on_beating(&mut fresh.modifier);
        }
        let has_room = self
            .modifiers
            .get(unit)
            .is_some_and(|on_it| on_it.len() < dotaoss_core::rules::MAX_MODIFIERS_PER_UNIT);
        let laid = fresh.modifier;
        let ctx = ApplyCtx::fixed(unit);
        if !self.renew_modifier_input(ctx, &fresh) {
            self.apply_modifier(ctx, fresh);
            self.ensure_stats(unit);
        }
        newcomer
            && has_room
            && self
                .modifiers
                .get(unit)
                .is_some_and(|on_it| on_it.is_replaced_by(&laid))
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
        if !is_ally && self.is_spell_blocked(unit, zone.pierces_bkb) {
            return false;
        }
        let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
        self.pos(unit)
            .is_some_and(|p| p.within(zone.center, reach + hull))
    }

    fn damage_in_ground_zone(&mut self, zone: &GroundZone, unit: Entity, with: Inflictor) {
        if zone.damage <= 0 {
            return;
        }
        let mut hit = Hit::spell_damage(
            Some(zone.owner),
            dotaoss_core::Credit::from_inflictor(with),
            unit,
            zone.damage,
            zone.damage_kind,
        );
        if zone.pierces_bkb {
            hit = hit.with_pierces_immunity(true);
        }
        self.hits.push_back(hit);
    }

    fn apply_ground_zone(&mut self, zone: &GroundZone, unit: Entity, with: Inflictor) {
        if !zone.is_heal {
            self.damage_in_ground_zone(zone, unit, with);
        } else if zone.damage > 0 {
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
        }

        if let Some(mut mod_kind) = zone.modifier {
            if let ModifierKind::Mending {
                effect,
                per_tick: fresh_rate,
                ..
            } = mod_kind.kind
                && self.modifiers.get(unit).is_some_and(|on_it| {
                    on_it.active().any(|held| {
                        matches!(
                            held.kind,
                            ModifierKind::Mending {
                                effect: held_effect,
                                per_tick: held_rate,
                                ..
                            } if held_effect == effect && held_rate > fresh_rate
                        )
                    })
                })
            {
                return;
            }
            if let ModifierKind::Periodic { ref mut since, .. } = mod_kind.kind {
                *since = self.tick;
            }
            let dur = (zone.modifier_ticks > 0).then_some(zone.modifier_ticks);
            self.apply_ability_stat_mod(unit, mod_kind, Some(zone.owner), zone.ability, dur);
        }
    }

    pub fn ground_zone_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.owned_effects
            .records
            .ground_zones
            .iter()
            .filter(|zone| {
                zone.vision_radius > 0 && zone.true_sight_radius == 0 && zone.remaining_ticks > 0
            })
            .map(|zone| (zone.team, zone.center, zone.vision_radius, false))
    }
}

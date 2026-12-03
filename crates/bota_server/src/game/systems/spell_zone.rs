//! Execution systems for generic [`GroundZone`] spell primitives.

use bota_core::{ModifierKind, kind_def};
use bota_proto::{AbilityId, Fixed, Inflictor, Team, UnitKind, Vec2};

use crate::game::{Entity, GroundZone, Hit, World};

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
        if self.try_land_chaotic_offering(zone) {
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
        if !is_ally && self.is_spell_blocked(unit, zone.pierces_bkb) {
            return false;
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
            .filter(|zone| {
                zone.vision_radius > 0 && zone.true_sight_radius == 0 && zone.remaining_ticks > 0
            })
            .map(|zone| (zone.team, zone.center, zone.vision_radius, false))
    }
}

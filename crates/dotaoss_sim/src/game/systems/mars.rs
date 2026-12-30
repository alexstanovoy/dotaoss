//! Mars (`npc_dota_hero_mars`) abilities: Spear of Mars, God's Rebuke, Bulwark,
//! Dauntless (innate), and Arena of Blood.

use dotaoss_core::half_degrees_to_brads;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

use crate::engine::Entity;
use crate::game::World;
use dotaoss_core::heroes::mars::data::MARS_BULWARK_V as BULWARK_V;

/// Half of Bulwark's front shield arc in brads (derived from `mars_bulwark.forward_angle`).
#[inline]
pub const fn bulwark_front_half_brads() -> u16 {
    half_degrees_to_brads(BULWARK_V.forward_angle.first().int())
}

/// Half of Bulwark's side shield arc in brads (derived from `mars_bulwark.side_angle`).
#[inline]
pub const fn bulwark_side_half_brads() -> u16 {
    half_degrees_to_brads(BULWARK_V.side_angle.first().int())
}

/// Margin inside Arena of Blood wall radius used for clamping trapped enemies.
pub const ARENA_WALL_MARGIN: i32 = 24;

impl World {
    /// Spear of Mars's Shard burning trail does not damage a hero currently carried by the Spear.
    pub fn mars_periodic_suppressed(&self, entity: Entity, effect: Ef) -> bool {
        effect == Ef::MARS_SPEAR_BURN && self.has_effect(entity, Ef::MARS_SPEAR_IMPALE)
    }
    /// Whether `unit` currently has Mars's Bulwark active toggle enabled.
    pub fn is_bulwark_active(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::MARS_BULWARK_ACTIVE)
        })
    }
    pub fn project_arena_zones(
        &self,
        viewer: Option<dotaoss_proto::Team>,
        views: &mut Vec<dotaoss_proto::GroundZoneView>,
    ) {
        for arena in &self.mars.arenas {
            let zone = dotaoss_proto::GroundZoneView {
                id: arena.zone_id,
                inflictor: dotaoss_proto::Inflictor::Ability(Ab::ARENA_OF_BLOOD),
                team: arena.team,
                at: arena.center,
                shape: dotaoss_proto::ZoneShape::Circle {
                    radius: arena.radius.to_int(),
                },
                host: None,
                remaining: dotaoss_proto::Ticks::new(arena.remaining_ticks),
                formation: dotaoss_proto::Ticks::new(u32::from(arena.formation_left)),
            };
            match viewer {
                None => views.push(zone),
                Some(team) => dotaoss_core::visibility::project_ground_zones_into(
                    zone,
                    team,
                    |center, radius| self.can_see_circle(team, center, radius),
                    |host| {
                        self.of_wire(host)
                            .is_some_and(|e| self.carried(Some(team), e))
                    },
                    views,
                ),
            }
        }
    }
}

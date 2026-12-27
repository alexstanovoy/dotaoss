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
            let mut zone = dotaoss_proto::GroundZoneView {
                id: views.len() as u32,
                ability: Ab::ARENA_OF_BLOOD,
                team: arena.team,
                center: arena.center,
                radius: arena.radius.to_int(),
                remaining_ticks: dotaoss_proto::Ticks::new(arena.remaining_ticks),
                formation_ticks: dotaoss_proto::Ticks::new(u32::from(arena.formation_left)),
            };
            if viewer.is_none_or(|team| {
                dotaoss_core::visibility::project_ground_zone(&mut zone, team, |center, radius| {
                    self.can_see_circle(team, center, radius)
                })
            }) {
                views.push(zone);
            }
        }
    }
}

//! Earthshaker's abilities: Fissure, Enchant Totem, Aftershock, Echo Slam, and innate Slugger.

use dotaoss_proto::{AbilityId, GroundZoneView, Inflictor, Target, Team, Ticks, ZoneShape};

use crate::engine::Entity;
use crate::game::{Fissure, World};

pub const FISSURE_START_OFFSET: i32 = 64;
pub const MAX_ECHO_PROJECTILES: usize = 256;

fn fissure_zone_id(f: &Fissure) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for word in [
        f.caster.index().0,
        f.start.x.raw as u32,
        f.start.y.raw as u32,
        f.end.x.raw as u32,
        f.end.y.raw as u32,
        f.expires_at,
    ] {
        h ^= word;
        h = h.wrapping_mul(16_777_619);
    }
    0x0080_0000 | (h & 0x007F_FFFF)
}

impl World {
    /// Whether this cast is an Aghanim's Scepter Enchant Totem ground leap (0ms cast point).
    pub(crate) fn is_enchant_totem_scepter_leap(
        &self,
        entity: Entity,
        id: AbilityId,
        target: Target,
    ) -> bool {
        id == AbilityId::ENCHANT_TOTEM
            && self.has_scepter(entity)
            && matches!(
                target,
                Target::Pos(spot) if self.pos(entity).is_none_or(|origin| spot != origin)
            )
    }

    /// Projects active Earthshaker Fissure walls as `ZoneShape::Wall` ground zones.
    pub(crate) fn project_fissure_zones(
        &self,
        viewer: Option<Team>,
        views: &mut Vec<GroundZoneView>,
    ) {
        for fissure in &self.fissures.0 {
            if self.tick >= fissure.expires_at || fissure.source != AbilityId::FISSURE {
                continue;
            }
            let zone = GroundZoneView {
                id: fissure_zone_id(fissure),
                inflictor: Inflictor::Ability(AbilityId::FISSURE),
                team: fissure.team,
                at: fissure.start,
                shape: ZoneShape::Wall {
                    end: fissure.end,
                    half_width: fissure.wall_radius,
                },
                host: None,
                remaining: Ticks::new(fissure.expires_at.saturating_sub(self.tick)),
                formation: Ticks::ZERO,
            };
            self.emit_projected_zone(viewer, zone, views);
        }
    }
}

//! Dark Seer (`npc_dota_hero_dark_seer`) abilities: Vacuum, Ion Shell, Surge,
//! Normal Punch (Scepter), Aggrandize (innate), and Wall of Replica.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Inflictor};

use crate::engine::Entity;
use crate::game::{Modifier, RemovalReason, World};

/// Half-thickness of Wall of Replica collision band in world units.
pub const WALL_HALF_THICKNESS: i32 = 50;

impl World {
    /// A ready Normal Punch grants True Strike even at zero distance travelled.
    pub fn normal_punch_ready(&self, by: Entity, on: Entity) -> bool {
        if self.carried_level(by, Ab::NORMAL_PUNCH) == 0
            || !self.passive_active(by, Ab::NORMAL_PUNCH)
            || self.wears_illusion(by)
            || !self.alive(by)
            || !self.alive(on)
            || !self.is_non_illusion_hero(on)
            || !self.foes(by, on)
        {
            return false;
        }
        self.abilities.get(by).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::NORMAL_PUNCH && s.level > 0 && s.cooldown == 0)
        })
    }

    pub fn on_dark_seer_modifier_removed(
        &mut self,
        unit: Entity,
        removed: &Modifier,
        reason: RemovalReason,
    ) {
        if removed.kind.effect_id() == Ef::DARK_SEER_NORMAL_PUNCH_STUN
            && reason == RemovalReason::Dispelled
            && self
                .push
                .get(unit)
                .is_some_and(|push| push.inflictor == Inflictor::Ability(Ab::NORMAL_PUNCH))
        {
            self.handoff_forced_motion_to_owner(unit);
            if let Some(at) = self.pos(unit) {
                self.land_forced_move(unit, at);
            }
        }
    }

    pub fn project_dark_seer_walls(
        &self,
        viewer: Option<dotaoss_proto::Team>,
        views: &mut Vec<dotaoss_proto::GroundZoneView>,
    ) {
        for wall in &self.dark_seer.walls {
            let zone = dotaoss_proto::GroundZoneView {
                id: wall.zone_id,
                inflictor: dotaoss_proto::Inflictor::Ability(Ab::WALL_OF_REPLICA),
                team: wall.team,
                at: wall.start,
                shape: dotaoss_proto::ZoneShape::Wall {
                    end: wall.end,
                    half_width: WALL_HALF_THICKNESS,
                },
                host: None,
                remaining: dotaoss_proto::Ticks::new(wall.remaining_ticks),
                formation: dotaoss_proto::Ticks::ZERO,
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

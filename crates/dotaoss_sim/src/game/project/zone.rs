//! Ground zone projection.

use dotaoss_proto::{GroundZoneView, Team};

use crate::game::World;

impl World {
    /// Authorize the same public prefix in the recording and every live view.
    /// Ordinary zones prioritize allies, then disclosed timing, then public keys.
    pub fn project_ground_zones(
        &self,
        viewer: Option<Team>,
        views: &mut Vec<dotaoss_proto::GroundZoneView>,
    ) {
        views.clear();
        self.owned_effects
            .records
            .publish_ground(self, viewer, views);
        self.project_arena_zones(viewer, views);
        self.project_dark_seer_walls(viewer, views);
        self.project_fissure_zones(viewer, views);
        self.project_earth_splitter_zones(viewer, views);
        self.project_underlord_zones(viewer, views);
        self.project_calling_zones(viewer, views);
        dotaoss_core::visibility::finalize_ground_zones(viewer, views);
    }

    pub(crate) fn emit_projected_zone(
        &self,
        viewer: Option<Team>,
        zone: GroundZoneView,
        views: &mut Vec<GroundZoneView>,
    ) {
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

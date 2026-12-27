//! Ground zone projection.

use dotaoss_proto::Team;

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
        dotaoss_core::visibility::finalize_ground_zones(viewer, views);
    }
}

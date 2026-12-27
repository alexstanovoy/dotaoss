//! Ground zone projection.

use dotaoss_proto::Team;

use crate::game::World;

impl World {
    /// Authorize the same public prefix in the recording and every live view.
    /// Ordinary zones prioritize allies, then disclosed timing, then public keys.
    pub(super) fn project_ground_zones(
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

/// A view tells of the ground the side sees as the view is projected, worked out live:
/// the witnesses of the tick's sight pass (`World::sight_reaches_point`) are older and
/// fewer. These pin where the two part, for a zone of the other side.
#[cfg(test)]
mod ground_sight_tests {
    use super::*;
    use crate::game::GroundZone;
    use crate::game::tests::support::{match_hero, run, thinking_creep_of};

    use crate::game::Entity;
    use dotaoss_proto::{AbilityId, Vec2};

    /// A world just past its tick's sight pass, with a Dire zone in Radiant's fog by a Dire
    /// creep, the Radiant hero, and where the zone lies.
    fn a_zone_in_the_fog() -> (World, Entity, Vec2) {
        let (mut world, hero) = match_hero();
        let at = world.map.fountains[1];
        let creep = thinking_creep_of(&mut world, Team::Dire, at);
        world.spawn_ground_zone(GroundZone {
            period: Some(dotaoss_proto::Period::SECOND),
            next_tick_in: 30,
            heroes_only: true,
            ..GroundZone::new(creep, Team::Dire, AbilityId::MACROPYRE, at, 300, 600)
        });
        run(&mut world, 1);
        let home = world.pos(hero).expect("a hero stands");
        assert!(
            world.sight_reaches_point(Team::Radiant, home),
            "the pass saw what stood in sight"
        );
        assert!(
            !radiant_shown_the_zone(&world),
            "the zone starts in Radiant's fog"
        );
        (world, hero, at)
    }

    fn radiant_shown_the_zone(world: &World) -> bool {
        world
            .view(Team::Radiant)
            .ground_zones
            .iter()
            .any(|zone| zone.team == Team::Dire)
    }

    #[test]
    fn a_zone_lit_by_sight_given_after_the_sight_pass_is_shown() {
        let (mut world, _, at) = a_zone_in_the_fog();
        world.add_fow_viewer(Team::Radiant, at, 500, 30);
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "the pass never saw it"
        );
        assert!(radiant_shown_the_zone(&world));
    }

    #[test]
    fn a_zone_beside_a_hero_moved_after_the_sight_pass_is_shown() {
        let (mut world, hero, at) = a_zone_in_the_fog();
        world.transform.get_mut(hero).expect("a hero stands").pos = at;
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "the pass never saw it"
        );
        assert!(radiant_shown_the_zone(&world));
    }

    #[test]
    fn a_zone_in_the_fog_is_shown_once_a_win_lifts_it() {
        let (mut world, _, at) = a_zone_in_the_fog();
        world.winner = Some(Team::Radiant);
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "the pass never saw it"
        );
        assert!(radiant_shown_the_zone(&world));
    }

    #[test]
    fn a_zone_the_other_side_sees_is_shown_under_all_vision() {
        let (mut world, _, at) = a_zone_in_the_fog();
        world.all_vision = true;
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "Radiant's eyes miss it"
        );
        assert!(radiant_shown_the_zone(&world));
    }
}

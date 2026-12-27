mod tests {
    use dotaoss_proto::{Fixed, MapId};
    use dotaoss_proto::{Team, TreeKind, Vec2};

    use crate::game::forest::*;

    /// The nearest tree as a walk over every tree finds it: planted ones
    /// first, then the map's own in index order, each taken only when nearer.
    fn nearest_by_walking_every_tree(forest: &Forest, at: Vec2, reach: Fixed) -> Option<Tree> {
        let mut best: Option<(i64, Tree)> = None;
        let planted = forest
            .planted()
            .iter()
            .map(|tree| (tree.at, Tree::Planted(tree.id)));
        let rooted = (0..forest.spots().len())
            .filter(|&index| forest.rooted_stands(index))
            .map(|index| (forest.spots()[index], Tree::Rooted(index)));
        for (spot, tree) in planted.chain(rooted) {
            let far = at.distance_squared(spot);
            if spot.within(at, reach) && best.is_none_or(|(b, _)| far < b) {
                best = Some((far, tree));
            }
        }
        best.map(|(_, tree)| tree)
    }

    fn map_forest() -> Forest {
        let map = dotaoss_core::map_of(MapId(0));
        Forest::of(map, crate::game::terrain_of(map))
    }

    #[test]
    fn viewer_tree_labels_do_not_change_the_simulation_fingerprint() {
        let mut world = crate::game::World::new(&crate::KITS);
        world
            .trees
            .plant_kind(Vec2::from_ints(5000, 5000), 90, TreeKind::Acorn);
        for side in [Team::Radiant, Team::Dire] {
            world.trees.learn(side, |_| true);
        }
        let mut relabelled = world.clone();
        relabelled.trees.test_bump_known_planted_ids(7);
        assert_ne!(world.view(Team::Dire), relabelled.view(Team::Dire));
        assert_eq!(
            world.hash(),
            relabelled.hash(),
            "viewer-local labels are not gameplay state"
        );
        for _ in 0..100 {
            assert_eq!(
                world
                    .step()
                    .iter()
                    .map(|event| event.kind())
                    .collect::<Vec<_>>(),
                relabelled
                    .step()
                    .iter()
                    .map(|event| event.kind())
                    .collect::<Vec<_>>(),
            );
            assert_eq!(world.hash(), relabelled.hash());
        }
    }

    #[test]
    fn nearest_matches_a_walk_over_every_tree() {
        let mut forest = map_forest();
        let spots = forest.spots().to_vec();
        for index in (0..spots.len()).step_by(7) {
            forest.fell(Tree::Rooted(index), 1);
        }
        for index in (0..spots.len()).step_by(11) {
            // A planted tree on a map tree's spot ties with it, and one a
            // unit off is nearer to some spots and farther from others.
            forest.plant(spots[index], 100);
            forest.plant(spots[index] + Vec2::from_ints(1, 0), 100);
        }
        for (step, &spot) in spots.iter().enumerate().step_by(3) {
            for (dx, dy) in [(0, 0), (37, -12), (-150, 90), (400, 400)] {
                let at = spot + Vec2::from_ints(dx, dy);
                let reach = Fixed::from_int(50 + (step as i32 % 5) * 120);
                assert_eq!(
                    forest.nearest(at, reach),
                    nearest_by_walking_every_tree(&forest, at, reach),
                    "{at:?} within {reach:?}"
                );
            }
        }
    }

    #[test]
    fn nearest_takes_the_first_map_tree_of_two_as_near() {
        let forest = map_forest();
        let spots = forest.spots();
        let (first, second) = (0..spots.len())
            .find_map(|i| {
                let j = (i + 1..spots.len()).find(|&j| {
                    spots[j].y == spots[i].y && (spots[j].x.raw - spots[i].x.raw).abs() <= 256 << 16
                })?;
                Some((i, j))
            })
            .expect("the map has two trees on one row");
        let between = Vec2 {
            x: Fixed {
                raw: spots[first].x.raw / 2 + spots[second].x.raw / 2,
            },
            y: spots[first].y,
        };
        if at_same_distance(between, spots[first], spots[second]) {
            assert_eq!(
                forest.nearest(between, Fixed::from_int(400)),
                Some(Tree::Rooted(first.min(second)))
            );
        }
    }

    fn at_same_distance(at: Vec2, a: Vec2, b: Vec2) -> bool {
        at.distance_squared(a) == at.distance_squared(b)
    }

    #[test]
    fn a_stamp_answers_only_the_trees_that_came_or_went() {
        let mut forest = map_forest();
        let mut stamp = ForestStamp::default();
        assert!(
            stamp.retake(&forest).is_none(),
            "a stamp never taken answers nothing"
        );
        let at = Vec2::from_ints(5000, 5000);
        forest.fell(Tree::Rooted(3), 1);
        forest.plant(at, 100);
        forest.plant(at, 100);
        let changed = stamp.retake(&forest).map(|(r, p)| (r.to_vec(), p.to_vec()));
        assert_eq!(changed, Some((vec![forest.spots()[3]], vec![at, at])));
        let id = forest.planted()[0].id;
        forest.fell(Tree::Planted(id), 2);
        let changed = stamp.retake(&forest).map(|(r, p)| (r.to_vec(), p.to_vec()));
        assert_eq!(
            changed,
            Some((vec![], vec![at])),
            "one of two trees on a spot went"
        );
        let changed = stamp.retake(&forest).map(|(r, p)| (r.len(), p.len()));
        assert_eq!(changed, Some((0, 0)));
    }
}

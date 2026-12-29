//! Internal forest-grid equivalence checks for Timbersaw (`npc_dota_hero_shredder`).
//! Behavioral hero tests live in `crates/dotaoss_scenarios/tests/heroes_o_s/shredder.rs`.

use dotaoss_core::rules;
use dotaoss_proto::{HeroId, Target, Vec2};

use super::support::HeroTestFixture;
use crate::game::Tree;

/// Laying the forest from nothing must give what laying it only about the
/// trees that came or went left: the same sight block, the same circles and
/// room on the ground, and the same lane routes.
pub fn assert_forest_laid_as_from_scratch(world: &mut crate::game::World) {
    let planted: Vec<Vec2> = world.trees.planted().iter().map(|tree| tree.at).collect();
    let sight = dotaoss_core::SightBlock::lay(
        &|at| world.ground.tier(at),
        &crate::game::build_fow_walls(world.terrain),
        world.trees.rooted_standing(),
        planted.iter().copied(),
    );
    assert!(
        *world.sight_block == sight,
        "the sight block differs from one laid afresh"
    );

    let mut circles = Vec::new();
    for entity in world.entities.iter() {
        let structure = world
            .kind
            .get(entity)
            .is_some_and(|kind| dotaoss_core::kind_def(*kind).structure);
        if !structure || !world.alive(entity) || world.walked_through(entity) {
            continue;
        }
        if let (Some(at), Some(hull)) = (world.transform.get(entity), world.hull.get(entity)) {
            circles.push((at.pos, hull.collision));
        }
    }
    let mut ground = world.clearance.terrain_only();
    ground.set_trees(
        world.trees.rooted_standing().chain(
            world
                .trees
                .planted()
                .iter()
                .filter(|tree| !tree.is_ironwood())
                .map(|tree| tree.at),
        ),
        world
            .trees
            .planted()
            .iter()
            .filter(|tree| tree.is_ironwood())
            .map(|tree| tree.at),
    );
    ground.set_circles(circles);
    assert_eq!(world.clearance.circles(), ground.circles());
    for ny in 0..rules::WALK_CELLS {
        for nx in 0..rules::WALK_CELLS {
            assert_eq!(
                world.clearance.room_at((nx, ny)),
                ground.room_at((nx, ny)),
                "room at node {nx},{ny}"
            );
        }
    }

    let lanes = crate::game::lane_routes_on(
        world.map,
        &world.rules,
        &ground,
        &mut crate::game::Planner::new(),
    )
    .map(|side| side.map(|route| route.unwrap_or_else(|blocked| blocked.prefix)));
    assert!(
        world.walked_lanes() == &lanes,
        "the lane routes differ from ones laid afresh"
    );
}

fn map_world() -> (crate::game::World, crate::game::Entity) {
    let world =
        crate::game::World::on_map(&crate::KITS, dotaoss_core::map_of(dotaoss_proto::MapId(0)));
    let feller = world.entities.iter().next().expect("a map has buildings");
    (world, feller)
}

#[test]
fn felling_one_map_tree_lays_sight_and_ground_as_from_scratch() {
    let (mut world, feller) = map_world();
    let index = world.trees.spots().len() / 2;
    let before = world.sight_block.clone();
    world.fell_tree(Tree::Rooted(index), feller);
    assert!(!world.trees.rooted_stands(index));
    assert!(
        world.sight_block != before,
        "felling a tree must open sight"
    );
    assert_forest_laid_as_from_scratch(&mut world);
}

#[test]
fn felling_one_of_two_overlapping_map_trees_keeps_their_shared_cells_closed() {
    let (mut world, feller) = map_world();
    let spots = world.trees.spots().to_vec();
    let (felled, kept, shared) = (0..spots.len())
        .find_map(|i| {
            world.trees.rooted_near(spots[i], 4096 << 16).find_map(|j| {
                let shared = dotaoss_core::tree_cells(spots[i])
                    .find(|cell| dotaoss_core::tree_cells(spots[j]).any(|other| other == *cell));
                (j != i).then_some(()).and(shared).map(|cell| (i, j, cell))
            })
        })
        .expect("the map has trees close enough to share a cell");
    world.fell_tree(Tree::Rooted(felled), feller);
    let tier = world.ground.tier(spots[kept]);
    assert!(
        world.sight_block.stops(shared, tier),
        "the tree still standing must keep its cells closed"
    );
    assert_forest_laid_as_from_scratch(&mut world);

    world.tick += rules::TREE_REGROW_TICKS + rules::TICKS_PER_SECOND;
    world.tick_forest();
    assert!(
        world.trees.rooted_stands(felled),
        "the felled tree grows back"
    );
    assert_forest_laid_as_from_scratch(&mut world);
}

#[test]
fn laying_ground_that_did_not_change_keeps_every_route() {
    let (mut world, _) = map_world();
    world.walked_lanes();
    world.lay_passability();
    assert!(
        world.lane_routes.is_some(),
        "unchanged ground must keep the lane routes"
    );
    world.lay_sight_block();
    assert_forest_laid_as_from_scratch(&mut world);
}

#[test]
fn timber_chain_felling_its_tree_lays_sight_and_ground_as_from_scratch() {
    let mut f = HeroTestFixture::new(HeroId::SHREDDER, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 0, 1, 1, 1]);
    let tree_pos = f.mid + Vec2::from_ints(600, 0);
    for offset in [0, 48, 96] {
        f.world
            .trees
            .plant(tree_pos + Vec2::from_ints(offset, offset), 600);
    }
    f.world.lay_forest();
    assert!(
        f.world
            .begin_ability(f.hero, crate::game::BookSlot::new(1), Target::Pos(tree_pos))
    );
    f.step(25);
    assert_eq!(
        f.world.trees.planted().len(),
        2,
        "the latched tree is felled"
    );
    assert_forest_laid_as_from_scratch(&mut f.world);

    f.world.fell_trees_along(tree_pos, tree_pos, 300, f.hero);
    assert!(f.world.trees.planted().is_empty());
    assert_forest_laid_as_from_scratch(&mut f.world);
}

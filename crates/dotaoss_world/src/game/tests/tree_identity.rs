//! Planted tree state survives perspective changes and snapshot restoration.
use crate::game::World;
use dotaoss_proto::{PlantedTreeView, Team, TreeKind, Vec2, WorldView};

#[test]
fn planted_tree_kind_and_identity_survive_snapshot_restore_after_later_removal() {
    let mut world = World::new(&crate::KITS);
    let ordinary = Vec2::from_ints(5000, 5000);
    let acorn = Vec2::from_ints(5300, 5000);
    world.trees.plant(ordinary, 90);
    world.trees.plant_kind(acorn, 90, TreeKind::Acorn);
    let saved = world.view_full();
    assert_eq!(
        saved.planted_tree_states,
        vec![
            PlantedTreeView {
                id: 0,
                pos: ordinary,
                kind: TreeKind::Ordinary
            },
            PlantedTreeView {
                id: 1,
                pos: acorn,
                kind: TreeKind::Acorn
            },
        ]
    );
    let bytes = dotaoss_proto::encode_frame_to_vec(&saved).expect("snapshot frame");
    world.trees.tick(90, |_| false);
    assert!(world.view_full().planted_tree_states.is_empty());
    let restored: WorldView =
        dotaoss_proto::decode_payload(&bytes[dotaoss_proto::LEN_PREFIX..]).expect("seek snapshot");
    assert_eq!(restored.planted_tree_states, saved.planted_tree_states);
    assert_eq!(restored.planted_trees, saved.planted_trees);
}

#[test]
fn planted_tree_memory_retains_seen_kind_but_does_not_disclose_unseen_creation_ids() {
    let mut world = World::new(&crate::KITS);
    let unseen = Vec2::from_ints(5000, 5000);
    let seen = Vec2::from_ints(6000, 6000);
    world.trees.plant(unseen, 90);
    world.trees.plant_kind(seen, 90, TreeKind::Acorn);
    let seen_cell = dotaoss_core::CellGrid::cell_of(seen).expect("map cell");
    world.trees.learn(Team::Radiant, |cell| cell == seen_cell);
    let snapshot = world.view(Team::Radiant);
    assert_eq!(
        snapshot.planted_tree_states,
        vec![PlantedTreeView {
            id: 0,
            pos: seen,
            kind: TreeKind::Acorn
        }]
    );
    world.trees.tick(90, |_| false);
    world.trees.learn(Team::Radiant, |_| false);
    assert_eq!(
        world.view(Team::Radiant).planted_tree_states,
        snapshot.planted_tree_states,
        "fog retains the last observed source kind"
    );
    world.trees.learn(Team::Radiant, |cell| cell == seen_cell);
    assert!(
        world.view(Team::Radiant).planted_tree_states.is_empty(),
        "visible removal clears the remembered instance"
    );
}

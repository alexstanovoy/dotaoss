//! The world fingerprint and the match randomness it covers.

use crate::game::{MatchRng, PseudoRandom, Purpose, World};

#[test]
fn global_random_streams_advance_between_draws() {
    let mut rng = MatchRng::new(&[7; 32], 11);
    let first = rng.global(Purpose::Wave).next_u32();
    let second = rng.global(Purpose::Wave).next_u32();

    assert_ne!(
        first, second,
        "a global stream must not restart for every draw"
    );
}

#[test]
fn world_hash_changes_when_hidden_random_state_advances() {
    let mut world = World::new();
    let before = world.hash();
    world.rng.global(Purpose::Wave).next_u32();
    assert_ne!(world.hash(), before);
}

#[test]
fn world_hash_changes_when_an_evasion_sequence_advances() {
    let mut world = World::new();
    let entity = world.spawn();
    let stream = world
        .rng
        .for_unit(Purpose::Evasion, crate::game::wire_id(entity), 1);
    world.prd.insert(
        entity,
        crate::game::PrdBank {
            evasion: Some(PseudoRandom::new(stream)),
            ..Default::default()
        },
    );
    let before = world.hash();
    world
        .prd
        .get_mut(entity)
        .and_then(|bank| bank.evasion.as_mut())
        .expect("sequence")
        .roll(bota_core::rules::UPHILL_MISS);
    assert_ne!(world.hash(), before);
}

#[test]
fn modifier_kind_hash_tags_do_not_collide() {
    use std::collections::HashSet;

    use bota_core::ModifierKind;

    let mut tags = HashSet::new();
    for &(name, tag) in ModifierKind::HASH_TAG_TABLE {
        assert_ne!(tag, 0, "ModifierKind::{name} must have a non-zero hash tag");
        assert!(
            tags.insert(tag),
            "duplicate ModifierKind hash tag {tag} for {name}"
        );
    }
    assert_eq!(tags.len(), ModifierKind::HASH_TAG_TABLE.len());
    assert_ne!(ModifierKind::Phased.hash_tag(), 0);
}

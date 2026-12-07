//! Internal fixed-point overflow saturation test for Pudge Flesh Heap.
//! Behavioral hero tests live in `crates/bota_e2e/tests/heroes_o_s/pudge.rs`.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, Fixed};

use super::support::pudge_and_a_mark;

#[test]
fn flesh_heap_802_stacks_saturates_without_fixed_overflow() {
    let (mut world, pudge, _) = pudge_and_a_mark(400);
    world
        .modifiers
        .get_or_insert_with(pudge, Default::default)
        .set_count(
            ModifierKind::flesh_heap,
            802,
            (pudge, AbilityId::FLESH_HEAP),
        );
    world.refresh_stats();
    let max_hp = world.stats.get(pudge).expect("Pudge stats").max_hp;
    assert!(max_hp > Fixed::from_int(32_000));
}

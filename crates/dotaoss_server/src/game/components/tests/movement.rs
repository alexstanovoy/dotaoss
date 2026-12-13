use dotaoss_core::rules;
use dotaoss_proto::Target;

use crate::game::BAG_SLOTS;

use super::fixtures::*;

#[test]
fn invalid_courier_bag_destination_cannot_destroy_stash_stack() {
    let (mut world, _) = fixture();
    world.stand_up_courier(0);
    let courier = world.seats[0].courier.unwrap();
    world.seats[0].stash.slots[0] = Some(mango(3));
    let before = world.hash();
    // 9-slot courier accepts slots 0..9; out-of-range slot past stash cannot destroy stash stack.
    let invalid = BAG_SLOTS + rules::STASH_SLOTS;
    assert!(!world.move_item(OWNER, courier, BAG_SLOTS, invalid));
    assert_eq!(world.seats[0].stash.slots[0], Some(mango(3)));
    assert_eq!(world.hash(), before);
}

#[test]
fn charges_change_hash_and_repeated_use_is_deterministic() {
    let (mut first, hero) = fixture();
    let (mut second, other) = fixture();
    put(&mut first, hero, 0, mango(3));
    put(&mut second, other, 0, mango(2));
    assert_ne!(first.hash(), second.hash());
    second.inventory.get_mut(other).unwrap().slots[0] = Some(mango(3));
    assert_eq!(first.hash(), second.hash());
    for _ in 0..3 {
        assert!(first.use_item(hero, 0, Target::None, &mut Vec::new()));
        assert!(second.use_item(other, 0, Target::None, &mut Vec::new()));
        assert_eq!(first.hash(), second.hash());
    }
}

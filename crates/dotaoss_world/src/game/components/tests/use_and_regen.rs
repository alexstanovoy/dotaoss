//! Internal item-use edge-case invariants (Fixed::MAX saturation, despawned user, zero-charge stack).
//! Behavioral item use & regen tests live in `crates/dotaoss_scenarios/tests/items_shop/`.

use dotaoss_proto::{Fixed, Target};

use super::fixtures::*;

#[test]
fn near_fixed_maximum_restoration_does_not_overflow() {
    let (mut world, hero) = fixture();
    world.stats.get_mut(hero).unwrap().max_mana = Fixed::MAX;
    world.mana.get_mut(hero).unwrap().mana = Fixed::MAX - Fixed::EPSILON;
    put(&mut world, hero, 0, mango(1));
    assert!(world.use_item(hero, 0, Target::None, &mut Vec::new()));
    assert_eq!(world.mana.get(hero).unwrap().mana, Fixed::MAX);
    assert!(world.inventory.get(hero).unwrap().slots[0].is_none());
}

#[test]
fn dead_and_despawned_users_reject_without_spending() {
    let (mut world, hero) = fixture();
    put(&mut world, hero, 0, mango(3));
    world.health.get_mut(hero).unwrap().hp = Fixed::ZERO;
    reject_use(&mut world, hero, 0, Target::None);
    world.health.get_mut(hero).unwrap().hp = Fixed::ONE;
    assert!(world.despawn(hero));
    reject_use(&mut world, hero, 0, Target::None);
}

#[test]
fn mute_cooldown_and_zero_charges_reject() {
    let (mut world, hero) = fixture();
    for (mute, cooldown, charges) in [(1, 0, 3), (0, 1, 3), (0, 0, 0)] {
        let mut stack = mango(3);
        stack.mute = mute;
        stack.cooldown = cooldown;
        stack.charges = charges;
        world.inventory.get_mut(hero).unwrap().slots[0] = Some(stack);
        reject_use(&mut world, hero, 0, Target::None);
    }
}

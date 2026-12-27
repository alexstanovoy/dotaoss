use crate::kits::FiendKit as _;
use dotaoss_proto::{DamageKind, Fixed, SlotId, Team};

use super::fixtures::*;

#[test]
fn raze_already_queued_before_caster_death_keeps_its_damage_and_old_generation_effect() {
    let (mut world, caster, target) = fixture();
    land(&mut world, caster, target, 0);
    world.health.get_mut(caster).unwrap().hp = Fixed::ONE;
    world.push_hit(None, caster, 1, DamageKind::Pure, None);
    reveal(&mut world, target);
    assert!(world.cast_raze(caster, 0, 1));
    assert_eq!(burns_on(&world.step(), target), vec![105]);
    assert!(!world.alive(caster));
    assert_eq!(effects(&world, target), vec![effect(2, 180)]);
    let returned = hero(&mut world, Team::Radiant, ORIGIN, SlotId::of::<0>());
    assert_eq!(caster.index(), returned.index());
    assert_eq!(land(&mut world, returned, target, 0), 85);
}

#[test]
fn raze_source_records_have_a_fixed_16_source_bound_with_oldest_expiry_eviction() {
    let (mut world, first, target) = fixture();
    land(&mut world, first, target, 0);
    let mut second = None;
    for _ in 0..16 {
        let caster = hero(&mut world, Team::Radiant, ORIGIN, SlotId::UNOWNED);
        second = second.or(Some(caster));
        assert_eq!(land(&mut world, caster, target, 0), 85);
    }
    assert_eq!(effects(&world, target).len(), 16);
    assert_eq!(land(&mut world, second.unwrap(), target, 0), 105);
    assert_eq!(land(&mut world, first, target, 0), 85);
    assert_eq!(effects(&world, target).len(), 16);
}

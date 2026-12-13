//! Unholy Strength's ramp, as the server lends health by it and a critic reads it back.

use dotaoss_proto::{Fixed, ItemId};

use crate::{ModifierKind, UNHOLY_RAMP_TICKS, unholy_borrowed_hp, unholy_strength_bonus_str};

#[test]
fn unholy_strength_ramps_in_even_steps_and_lends_health_by_whole_points() {
    for (item, strength, half, full) in [
        (ItemId::ARMLET, 25, 240, 500),
        (ItemId::BERSERKERS_SABATONS, 30, 300, 600),
    ] {
        assert_eq!(unholy_strength_bonus_str(item, 0), Fixed::ZERO);
        assert_eq!(
            unholy_strength_bonus_str(item, UNHOLY_RAMP_TICKS),
            Fixed::from_int(strength)
        );
        assert_eq!(
            unholy_strength_bonus_str(item, u8::MAX),
            Fixed::from_int(strength),
            "the ramp holds at its end"
        );
        assert_eq!(unholy_borrowed_hp(item, 0), Fixed::ZERO);
        assert_eq!(unholy_borrowed_hp(item, 9), Fixed::from_int(half));
        assert_eq!(
            unholy_borrowed_hp(item, UNHOLY_RAMP_TICKS),
            Fixed::from_int(full)
        );
    }
    assert_eq!(
        unholy_borrowed_hp(ItemId::RAPIER, UNHOLY_RAMP_TICKS),
        Fixed::ZERO
    );
}

#[test]
fn unholy_strength_shows_its_ramp_as_its_stacks() {
    for ramp_ticks in 0..=UNHOLY_RAMP_TICKS {
        let kind = ModifierKind::UnholyStrength {
            item: ItemId::ARMLET,
            ramp_ticks,
            since: 7,
        };
        assert_eq!(kind.stacks(), Some(u32::from(ramp_ticks)));
    }
}

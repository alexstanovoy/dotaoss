//! Attributes by level and what they pay, against the numbers the hero scripts write.

use dotaoss_proto::{Attribute, Fixed};

use crate::{
    Dec, HERO_DATA, HEROES, HeroData, HeroDef, attributes_at_level, base_damage_least, rules,
    whole_points,
};

const ATTRIBUTES: [Attribute; 3] = [
    Attribute::Strength,
    Attribute::Agility,
    Attribute::Intelligence,
];

/// The script's base and gain of one attribute.
fn script(data: &HeroData, attribute: Attribute) -> (Dec, Dec) {
    match attribute {
        Attribute::Strength => (data.strength, data.strength_gain),
        Attribute::Agility => (data.agility, data.agility_gain),
        Attribute::Intelligence => (data.intelligence, data.intelligence_gain),
    }
}

/// The thousandths a held attribute stands for: the inverse of cutting them to a [`Fixed`].
fn thousandths(held: Fixed) -> i64 {
    (i64::from(held.raw) * 1000 + (1 << (Fixed::FRAC_BITS - 1))) >> Fixed::FRAC_BITS
}

fn every_hero_level() -> impl Iterator<Item = (&'static HeroDef, &'static HeroData, u8)> {
    HEROES
        .iter()
        .zip(HERO_DATA)
        .flat_map(|(def, data)| (1..=rules::HERO_MAX_LEVEL).map(move |level| (def, data, level)))
}

#[test]
fn every_level_adds_exactly_the_gain_the_script_writes() {
    for (def, data, level) in every_hero_level().filter(|&(_, _, level)| level > 1) {
        let now = attributes_at_level(def.unit, level);
        let before = attributes_at_level(def.unit, level - 1);
        for attribute in ATTRIBUTES {
            assert_eq!(
                thousandths(now.of(attribute)) - thousandths(before.of(attribute)),
                i64::from(script(data, attribute).1.0),
                "{} {attribute:?} at level {level}",
                def.key
            );
        }
    }
}

#[test]
fn an_attribute_is_its_exact_decimal_cut_once() {
    for (def, data, level) in every_hero_level() {
        let has = attributes_at_level(def.unit, level);
        for attribute in ATTRIBUTES {
            let (base, gain) = script(data, attribute);
            assert_eq!(
                has.of(attribute),
                Fixed::from_ratio(base.0 + gain.0 * (i32::from(level) - 1), 1000),
                "{} {attribute:?} at level {level}",
                def.key
            );
        }
    }
}

#[test]
fn attack_damage_counts_whole_points_of_the_exact_attributes() {
    for (def, data, level) in every_hero_level() {
        let exact = |attribute| {
            let (base, gain) = script(data, attribute);
            base.0 + gain.0 * (i32::from(level) - 1)
        };
        let paid = match data.primary {
            Some(primary) => exact(primary) / 1000,
            None => ATTRIBUTES.map(exact).iter().sum::<i32>() / 1000 * 9 / 20,
        };
        assert_eq!(
            base_damage_least(def.unit, level),
            data.damage_min + paid,
            "{} at level {level}",
            def.key
        );
    }
}

#[test]
fn a_whole_sum_of_cut_shares_counts_as_whole() {
    let tenths = Fixed::from_ratio(3, 10) + Fixed::from_ratio(3, 10) + Fixed::from_ratio(4, 10);
    assert!(tenths < Fixed::ONE);
    assert_eq!(whole_points(tenths), 1);
    assert_eq!(whole_points(Fixed::from_ratio(1999, 1000)), 1);
    assert_eq!(whole_points(Fixed::from_ratio(-1, 1000)), -1);
}

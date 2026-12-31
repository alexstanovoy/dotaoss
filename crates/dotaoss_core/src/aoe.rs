//! Dota's Area of Effect bonus: world units a carrier's Chasm Stone adds to every radius its
//! script marks `affected_by_aoe_increase`; one not marked (a cast range, a hook's width) is
//! left as it is.

use dotaoss_proto::{AbilityId, Fixed, ItemId};

use crate::heroes::REGISTERED_HEROES;
use crate::{ABILITIES, ABILITY_COUNT, ability_data, rules};

/// When a value an AoE bonus widens takes the bonus of its carrier. Dota honours the mark on
/// every value that has it; what differs is the moment it reads the bonus (Dota 7.42a, build
/// 7029).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AoeRead {
    /// Each time the ability or the item is used.
    AtCast,
    /// On every tick: the value follows what its carrier holds.
    Live,
    /// Once, as the passive that has the value comes on to its carrier. Nothing its carrier gains
    /// or loses later changes it, nor does a death or a level.
    OnAttach,
    /// Once, as the ability is learned and again at every level of it.
    OnUpgrade,
}

/// The items whose auras follow the carrier's AoE bonus tick by tick rather than caching the
/// radius at attach time. Ring of Basilius and Vladmir's Offering also update live here rather
/// than replicating Source 2's attach-time cache quirk (recorded in `tools/valve_quirks.tsv`).
const LIVE_ITEMS: &[ItemId] = &[
    HEADDRESS,
    RING_OF_BASILIUS,
    VLADMIR,
    RADIANCE,
    CRIMSON_GUARD,
    BLOODSTONE,
];
const HEADDRESS: ItemId = ItemId(130);
const RING_OF_BASILIUS: ItemId = ItemId(132);
const VLADMIR: ItemId = ItemId(148);
const RADIANCE: ItemId = ItemId(149);
const CRIMSON_GUARD: ItemId = ItemId(246);
const BLOODSTONE: ItemId = ItemId(240);

/// The abilities whose values are not read as [`AoeRead`] has it for their kind.
const ABILITY_READS: &[(AbilityId, AoeRead)] = &[
    (AbilityId::DIVINE_FAVOR, AoeRead::Live),
    (AbilityId::HEARTSTOPPER_AURA, AoeRead::Live),
    (AbilityId::PRESENCE, AoeRead::Live),
    (AbilityId::PRECISION_AURA, AoeRead::OnAttach),
    (AbilityId::RETALIATE, AoeRead::OnAttach),
    (AbilityId::WAVE_OF_TERROR, AoeRead::OnUpgrade),
    (AbilityId::NYX_IMPALE, AoeRead::OnUpgrade),
];

/// When the radii of what an item does by being carried (its auras, how near a cast charges it)
/// take their carrier's AoE bonus.
pub fn item_passive_read(item: ItemId) -> AoeRead {
    if LIVE_ITEMS.contains(&item) {
        AoeRead::Live
    } else {
        AoeRead::OnAttach
    }
}

/// When an ability's values take their carrier's AoE bonus: as it comes on for one that is an
/// aura, at the cast for any other, but for those of [`ABILITY_READS`].
#[inline]
pub fn ability_read(ability: AbilityId) -> AoeRead {
    READS
        .get(usize::from(ability.0))
        .copied()
        .unwrap_or(AoeRead::AtCast)
}

/// [`ability_read`] of every ability, by its id: asked for every aura on every tick.
static READS: [AoeRead; ABILITY_COUNT] = {
    let mut every = [AoeRead::AtCast; ABILITY_COUNT];
    let mut id = 0;
    while id < ABILITY_COUNT {
        if ABILITIES[id].aura.is_some() && !ABILITIES[id].retired {
            every[id] = AoeRead::OnAttach;
        }
        id += 1;
    }
    let mut at = 0;
    while at < ABILITY_READS.len() {
        let (ability, read) = ABILITY_READS[at];
        every[ability.0 as usize] = read;
        at += 1;
    }
    every
};

/// What widens a carrier's radii: world units added first, then a percentage of the sum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AoeBonus {
    pub units: i32,
    /// The part of a unit an ability's bonus adds beyond `units`.
    pub fraction: Fixed,
    pub pct: i32,
}

impl AoeBonus {
    /// A radius of `radius` world units, widened.
    pub fn widen(self, radius: i32) -> Fixed {
        if self.fraction == Fixed::ZERO {
            return rules::units(self.widen_units(radius));
        }
        (rules::units(widened(radius, self.units)) + self.fraction).scale_pct(100 + self.pct.max(0))
    }

    /// [`AoeBonus::widen`] in whole world units, rounded down once, after both parts.
    pub fn widen_units(self, radius: i32) -> i32 {
        let flat = widened(radius, self.units);
        if self.pct <= 0 {
            return flat;
        }
        let unit = i64::from(Fixed::ONE.raw);
        let raw = i64::from(flat) * unit + i64::from(self.fraction.raw);
        let scaled = i128::from(raw) * (100 + i128::from(self.pct));
        (scaled / i128::from(100 * unit)).clamp(0, i128::from(i32::MAX)) as i32
    }
}

/// The world units a set of items carried together adds to the radii of their carrier: Dota counts
/// the Chasm Stone and all that is built of it once, at the best of them.
pub fn item_aoe_units(items: impl Iterator<Item = ItemId>) -> i32 {
    let carried = items.map(|id| crate::CarriedItem {
        id,
        level: 1,
        charges: 0,
        passive: true,
        mode: None,
    });
    crate::carried_bonus(carried, false).aoe_bonus
}

/// A radius of `radius` world units widened by an AoE bonus of `bonus`: Dota adds the bonus
/// ("Effective radius increased from 350 to 400 due to item's built-in Area of Effect bonus",
/// 7.41b Gleipnir).
pub const fn widened(radius: i32, bonus: i32) -> i32 {
    radius + bonus
}

/// Whether `value_name` on `ability_key` is marked `affected_by_aoe_increase` in Dota's scripts
/// (auto-derived from each hero's imported [`AbilityData`](crate::AbilityData)).
pub fn is_aoe_value(ability_key: &str, value_name: &str) -> bool {
    ability_data(ability_key)
        .and_then(|data| data.find(value_name))
        .is_some_and(|value| value.aoe)
}

/// Every `(ability_key, value_name)` pair across all registered heroes whose imported
/// [`AbilityValue::aoe`](crate::AbilityValue::aoe) flag is set.
pub fn aoe_ability_values() -> impl Iterator<Item = (&'static str, &'static str)> {
    REGISTERED_HEROES
        .iter()
        .flat_map(|hero| hero.ability_data.iter().copied())
        .flat_map(|ability| {
            ability
                .values
                .iter()
                .filter(|value| value.aoe)
                .map(move |value| (ability.key, value.name))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_derived_aoe_lookup_matches_imported_flags() {
        assert!(is_aoe_value("sven_warcry", "radius"));
        assert!(is_aoe_value("axe_berserkers_call", "radius"));
        assert!(is_aoe_value("witch_doctor_maledict", "radius"));
        assert!(!is_aoe_value("sven_storm_bolt", "bolt_speed"));
        assert!(!is_aoe_value("unknown_ability", "radius"));
        assert!(aoe_ability_values().count() >= 30);
    }

    #[test]
    fn every_value_with_a_read_of_its_own_is_marked_in_the_scripts() {
        for &(ability, _) in ABILITY_READS {
            let key = crate::ability_def(ability).expect("a listed ability").key;
            assert!(
                aoe_ability_values().any(|(of, _)| of == key),
                "{key} has no value an AoE bonus widens"
            );
        }
        for (item, key) in [
            (HEADDRESS, "item_headdress"),
            (RADIANCE, "item_radiance"),
            (CRIMSON_GUARD, "item_crimson_guard"),
            (BLOODSTONE, "item_bloodstone"),
        ] {
            let def = crate::item_def(item).expect("a listed item");
            assert_eq!(def.key, key);
            assert!(!def.auras.is_empty(), "{key} has no aura");
        }
    }

    #[test]
    fn passives_keep_the_bonus_they_came_on_with_and_casts_take_the_one_at_the_cast() {
        assert_eq!(item_passive_read(ItemId::MAGIC_STICK), AoeRead::OnAttach);
        assert_eq!(item_passive_read(HEADDRESS), AoeRead::Live);
        assert_eq!(ability_read(AbilityId::PRECISION_AURA), AoeRead::OnAttach);
        assert_eq!(ability_read(AbilityId::PRESENCE), AoeRead::Live);
        assert_eq!(ability_read(AbilityId::NYX_IMPALE), AoeRead::OnUpgrade);
        assert_eq!(ability_read(AbilityId::BERSERKERS_CALL), AoeRead::AtCast);
    }

    #[test]
    fn a_bonus_adds_its_units_before_its_percentage() {
        let bonus = AoeBonus {
            units: 40,
            fraction: Fixed::ZERO,
            pct: 10,
        };
        assert_eq!(bonus.widen_units(1200), 1364);
        assert_eq!(bonus.widen(1200), Fixed::from_int(1364));
        assert_eq!(AoeBonus::default().widen(1200), Fixed::from_int(1200));
        let part = AoeBonus {
            fraction: Fixed::from_ratio(1, 2),
            ..AoeBonus::default()
        };
        assert_eq!(part.widen(100), Fixed::from_ratio(201, 2));
        assert_eq!(part.widen_units(100), 100);
    }
}

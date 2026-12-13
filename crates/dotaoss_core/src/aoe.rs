//! Dota's Area of Effect bonus: world units a carrier's Chasm Stone adds to every radius its
//! script marks `affected_by_aoe_increase`; one not marked (a cast range, a hook's width) is
//! left as it is.

use crate::ability_data;
use crate::heroes::REGISTERED_HEROES;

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
}

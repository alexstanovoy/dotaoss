//! What the client is told about Ristul's Devotion. `observe()` does not see it, so every value
//! below was read off live Dota 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: Ristul's Devotion Aura has no effect_stat row for its tooltip (live: 18% damage, 2 armor and 1 mana regeneration; dotaoss: None)"]
fn ristuls_devotion_aura_tells_its_damage_armor_and_mana_regeneration() {
    let laying = Laying::unbonused(0).with_item(item("item_ristuls_devotion"), 1, 0);
    let told = effect_stat(Ef::RISTULS_DEVOTION_AURA, &laying).map(|stat| {
        (
            stat.delta.damage_bp,
            Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10) + stat.armor,
            stat.delta.mana_regen_hundredths,
        )
    });
    assert_eq!(told, Some((1800, Fixed::from_int(2), 100)));
}

//! What the client is told about Vladmir's Offering. `observe()` does not see it, so every value
//! below was read off live Dota 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: Vladmir's Aura has no stat row for its tooltip: live 18% damage, 1 armor and 1 \
            mana regeneration, Rust None"]
fn vladmirs_aura_tells_its_damage_armor_and_mana_regeneration() {
    let laying = Laying::unbonused(0).with_item(item("item_vladmir"), 1, 0);
    let told = effect_stat(Ef::VLADMIR_AURA, &laying).map(|stat| {
        (
            stat.delta.damage_bp,
            Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10) + stat.armor,
            stat.delta.mana_regen_hundredths,
        )
    });
    assert_eq!(told, Some((1800, Fixed::from_int(1), 100)));
}

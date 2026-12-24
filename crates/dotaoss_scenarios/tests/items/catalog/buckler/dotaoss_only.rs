//! What the client is told about Buckler. `observe()` does not see it, so every value below was
//! read off live Dota 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: the armor of Buckler's aura has no stat row for its tooltip: live 1 armor, \
            Rust None"]
fn buckler_aura_tells_its_1_armor() {
    let laying = Laying::unbonused(0).with_item(item("item_buckler"), 1, 0);
    let armor = effect_stat(Ef::BUCKLER_EFFECT, &laying)
        .map(|stat| Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10) + stat.armor);
    assert_eq!(armor, Some(Fixed::from_int(1)));
}

//! What the client is told of a Blight Stone's debuff, read off live Dota 7.42a (build 7029) with
//! `GetPhysicalArmorValue`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId as Ef, Fixed};

#[test]
#[ignore = "pv3 RED: Blight Stone's debuff has no stat row, so its tooltip cannot tell the armor it takes: live takes 2, dotaoss has none"]
fn blight_stone_debuff_has_a_stat_row_for_the_armor_it_takes() {
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_blight_stone"), 1, 0);
    let row = effect_stat(Ef::CORRUPTION, &laying);
    assert_eq!(row.map(|s| s.armor), Some(Fixed::from_int(-2)));
}

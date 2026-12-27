//! What the client is told of Mask of Madness's Berserk, read off live Dota 7.42a (build 7029) with
//! `GetPhysicalArmorValue` and `GetDisplayAttackSpeed`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId as Ef, Fixed};

#[test]
#[ignore = "pv3 RED: Berserk has no stat row, so its tooltip cannot tell the armor it costs: live takes 7, dotaoss has none"]
fn berserk_has_a_stat_row_for_the_armor_it_costs() {
    let laying =
        Laying::unbonused(0).with_item(dotaoss_testkit::item("item_mask_of_madness"), 1, 0);
    let row = effect_stat(Ef::MASK_OF_MADNESS_BERSERK, &laying);
    assert_eq!(row.map(|s| s.armor), Some(Fixed::from_int(-7)));
}

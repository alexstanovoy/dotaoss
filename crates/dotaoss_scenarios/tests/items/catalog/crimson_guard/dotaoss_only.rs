//! What the client is told about Crimson Guard's aura (`modifier_item_buckler_effect`, `+2` armor
//! in Dota 7.42a build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

/// Live build 7029: Crimson Guard applies `modifier_item_buckler_effect` granting `+2` armor to
/// allied heroes; `effect_stat` has no row for it.
#[test]
#[ignore = "pv3 RED: Crimson Guard aura effect lacks an effect_stat row for its +2 armor tooltip (live Dota 7029: +2; dotaoss effect_stat: None)"]
fn crimson_guard_aura_tells_its_2_armor() {
    let laying = Laying::unbonused(0).with_item(item("item_crimson_guard"), 1, 0);
    let armor = effect_stat(Ef::BUCKLER_EFFECT, &laying)
        .map(|stat| Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10) + stat.armor);
    assert_eq!(armor, Some(Fixed::from_int(2)));
}

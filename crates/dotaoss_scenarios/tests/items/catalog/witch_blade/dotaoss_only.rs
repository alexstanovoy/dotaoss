//! What the client is told of Witch Blade's slow debuff beside live Dota 7.42a build 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: effect_stat has no row for Witch Blade slow movement speed penalty (live Dota 7029 tooltip prints -25%; dotaoss None)"]
fn witch_blade_slow_has_a_stat_row_for_its_movement_slow() {
    // Live Dota 7029 `DOTA_Tooltip_modifier_item_witch_blade_slow_Description` prints
    // `%dMODIFIER_PROPERTY_MOVESPEED_BONUS_PERCENTAGE%%%` (-25% MS slow).
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_witch_blade"), 1, 0);
    let row = effect_stat(Ef::WITCH_BLADE_SLOW, &laying);
    assert_eq!(row.map(|s| s.delta.move_speed_pct()), Some(-25));
}

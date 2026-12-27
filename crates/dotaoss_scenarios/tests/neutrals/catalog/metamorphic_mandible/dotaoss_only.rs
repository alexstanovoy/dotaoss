//! What the client is told of Metamorphic Mandible's active buff beside live Dota 7.42a build 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: effect_stat has no row for Metamorphic Mandible active buff stats (live Dota 7029 +40% MR, +15% MS, -30% armor; dotaoss None)"]
fn metamorphic_mandible_active_has_stat_row_for_its_buff_values() {
    // Live Dota 7029 `item_metamorphic_mandible`: active buff grants +40% MR, +15% MS, -30% armor.
    let laying =
        Laying::unbonused(0).with_item(dotaoss_testkit::item("item_metamorphic_mandible"), 1, 0);
    let row = effect_stat(Ef::METAMORPHIC_MANDIBLE, &laying);
    assert_eq!(row.map(|s| s.delta.magic_resist_pct), Some(40));
    assert_eq!(row.map(|s| s.delta.move_speed_pct()), Some(15));
    assert_eq!(row.map(|s| s.delta.total_armor_pct), Some(-30));
}

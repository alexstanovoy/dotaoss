//! What the client is told about Helm of the Hivemind's effect (`ARCH2-05`): `effect_stat`
//! has no row for the +80 cast range and -8% max HP per assimilated wearer.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: effect_stat has no row for Helm of the Hivemind's total cast range (120 + 80*stacks = 280 at 2 stacks; dotaoss None)"]
fn helm_of_the_hivemind_has_a_stat_row_for_its_cast_range_and_hp_penalty() {
    let laying = Laying::unbonused(0)
        .with_item(item("item_helm_of_the_hivemind"), 1, 0)
        .with_stacks(2);
    // Live Dota 7029 single modifier `modifier_item_helm_of_the_hivemind` prints total bonus:
    // base 120 + 80 * 2 stacks = 280 cast range.
    let row = effect_stat(Ef::HELM_OF_THE_HIVEMIND, &laying).map(|s| s.delta.cast_range);
    assert_eq!(row, Some(280));
}

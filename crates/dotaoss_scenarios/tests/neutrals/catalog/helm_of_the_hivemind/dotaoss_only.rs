//! What the client is told about Helm of the Hivemind's effect (`ARCH2-05`): `effect_stat`
//! has no row for the +80 cast range and -8% max HP per assimilated wearer.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: effect_stat has no row for Helm of the Hivemind's cast range and max HP penalty: live +80 cast range / -8% max HP per stack, dotaoss None"]
fn helm_of_the_hivemind_has_a_stat_row_for_its_cast_range_and_hp_penalty() {
    let laying = Laying::unbonused(0)
        .with_item(item("item_helm_of_the_hivemind"), 1, 0)
        .with_stacks(2);
    let row = effect_stat(Ef::HELM_OF_THE_HIVEMIND, &laying).map(|s| s.delta.cast_range);
    assert_eq!(row, Some(160));
}

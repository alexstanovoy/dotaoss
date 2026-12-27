//! What the client is told about Crippling Crossbow, read off live Dota 7.42a (build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: Crippling Crossbow has no stat row for its tooltip slow: live slows by \
            -65% on impact, dotaoss effect_stat returns None"]
fn crippling_crossbow_has_a_stat_row_for_its_slow() {
    let laying =
        Laying::unbonused(0).with_item(dotaoss_testkit::item("item_crippling_crossbow"), 1, 0);
    let slow = effect_stat(Ef::CRIPPLING_CROSSBOW, &laying)
        .map(|stat| stat.delta.move_speed_bp);
    assert_eq!(slow, Some(-6500));
}

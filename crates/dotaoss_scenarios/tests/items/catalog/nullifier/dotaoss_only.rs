//! What the client is told of Nullifier beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::item;

/// The change of move and attack speed `effect` has a row for, as Nullifier lays it.
fn row(effect: Ef) -> Option<(i32, i32)> {
    let item = item("item_nullifier");
    let laying = Laying::unbonused(0).with_item(item, 1, 0);
    effect_stat(effect, &laying)
        .map(|stat| (stat.delta.move_speed_bp, stat.delta.attack_speed.into()))
}

/// Live: "The target is being constantly dispelled. Slowed by 10%."
#[test]
#[ignore = "pv3 RED: the table of what an effect does has no row for the slow of Nullifier, so its tooltip has no number to show: live Dota 7029 tells a slow of 10%, dotaoss None"]
fn the_slow_of_nullifier_has_a_row_for_its_tooltip() {
    assert_eq!(row(Ef::NULLIFIER_MUTE), Some((-1000, 0)));
}

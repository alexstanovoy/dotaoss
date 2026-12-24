//! What the client is told of Overwhelming Blink beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::item;

/// The change of move and attack speed `effect` has a row for, as Overwhelming Blink lays it.
fn row(effect: Ef) -> Option<(i32, i32)> {
    let item = item("item_overwhelming_blink");
    let laying = Laying::unbonused(0).with_item(item, 1, 0);
    effect_stat(effect, &laying)
        .map(|stat| (stat.delta.move_speed_bp, stat.delta.attack_speed.into()))
}

/// Live: "Movement speed reduced by 35% and attack speed reduced by 70".
#[test]
#[ignore = "pv3 RED: the table of what an effect does has no row for the slows of Overwhelming Blink, so its tooltip has no number to show: live Dota 7029 tells 35% of the move speed and 70 of the attack speed, dotaoss None"]
fn the_slows_of_overwhelming_blink_have_a_row_for_their_tooltip() {
    assert_eq!(row(Ef::OVERWHELMING_BLINK), Some((-3500, -70)));
}

//! What the client is told of Smoke of Deceit beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::{effect, item};

/// The change of move and attack speed `effect` has a row for, as Smoke of Deceit lays it.
fn row(effect: Ef) -> Option<(i32, i32)> {
    let item = item("item_smoke_of_deceit");
    let laying = Laying::unbonused(0).with_item(item, 1, 0);
    effect_stat(effect, &laying)
        .map(|stat| (stat.delta.move_speed_bp, stat.delta.attack_speed.into()))
}

/// Live: "Invisible, moving 25% faster, and hidden from the minimap."
#[test]
#[ignore = "pv3 RED: the table of what an effect does has no row for the speed of Smoke of Deceit, so its tooltip has no number to show: live Dota 7029 tells a speed of 25%, dotaoss None"]
fn the_speed_of_smoke_has_a_row_for_its_tooltip() {
    assert_eq!(row(effect("modifier_smoke_of_deceit")), Some((2500, 0)));
}

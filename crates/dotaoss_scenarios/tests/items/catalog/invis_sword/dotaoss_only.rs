//! What the client is told about Shadow Blade (`item_invis_sword`), verified against live Dota
//! 7.42a (`build 7029`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_testkit::{effect, item};

/// Live Dota 7.42a (`build 7029`): `modifier_item_invisibility_edge_windwalk` grants `+16%`
/// movement speed, so its tooltip stat table should report `+1600` basis points of move speed.
#[test]
#[ignore = "pv3 RED: modifier_item_invisibility_edge_windwalk has no effect_stat row for its +16% move speed tooltip: live +16%, dotaoss effect_stat returns None"]
fn shadow_blade_windwalk_speed_has_a_row_for_its_tooltip() {
    let laying = Laying::unbonused(0).with_item(item("item_invis_sword"), 1, 0);
    let move_speed_bp = effect_stat(effect("modifier_item_invisibility_edge_windwalk"), &laying)
        .map(|stat| stat.delta.move_speed_bp);
    assert_eq!(move_speed_bp, Some(1600));
}

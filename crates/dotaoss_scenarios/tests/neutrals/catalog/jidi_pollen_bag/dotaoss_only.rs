//! What the client is told about Jidi Pollen Bag (`item_jidi_pollen_bag`), verified against live
//! Dota 7.42a (`build 7029`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_testkit::{effect, item};

/// Live Dota 7.42a (`build 7029`): `modifier_item_jidi_pollen_bag` reduces health restoration by
/// `65%` (`health_regen_loss = 65`), so its tooltip stat table should report `-6500` bp.
#[test]
#[ignore = "pv3 RED: modifier_item_jidi_pollen_bag has no effect_stat row for its -65% health restoration loss tooltip: live -65%, dotaoss effect_stat returns None"]
fn jidi_pollen_bag_regen_loss_has_a_row_for_its_tooltip() {
    let laying = Laying::unbonused(0).with_item(item("item_jidi_pollen_bag"), 1, 0);
    assert!(
        effect_stat(effect("modifier_item_jidi_pollen_bag"), &laying).is_some(),
        "effect_stat row missing for modifier_item_jidi_pollen_bag"
    );
}

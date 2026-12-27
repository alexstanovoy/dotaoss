//! What the client is told of a Ring of Basilius's aura, read off live Dota 7.42a (build 7029) with
//! `GetManaRegen`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: Basilius's aura has no stat row, so its tooltip cannot tell the mana it gives: live gives 1 a second, dotaoss has none"]
fn basilius_aura_has_a_stat_row_for_the_mana_it_gives() {
    let laying =
        Laying::unbonused(0).with_item(dotaoss_testkit::item("item_ring_of_basilius"), 1, 0);
    let row = effect_stat(Ef::RING_OF_BASILIUS_AURA, &laying);
    assert_eq!(row.map(|s| s.delta.mana_regen_hundredths), Some(100));
}

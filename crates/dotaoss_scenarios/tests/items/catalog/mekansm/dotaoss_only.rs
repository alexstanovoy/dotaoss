//! What the client is told of a Mekansm's aura, read off live Dota 7.42a (build 7029) with
//! `GetHealthRegen`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: Mekansm's aura has no stat row, so its tooltip cannot tell the health it gives: live gives 2.5 a second, dotaoss has none"]
fn mekansm_aura_has_a_stat_row_for_the_health_it_gives() {
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_mekansm"), 1, 0);
    let row = effect_stat(Ef::MEKANSM_AURA, &laying);
    assert_eq!(row.map(|s| s.delta.hp_regen_hundredths), Some(250));
}

//! What the client is told about Ghost Form beside live Dota 7.42a (`build 7029`):
//! `-30%` magic resistance (`extra_spell_damage_percent = -30`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: Ghost Form has no stat row for its -30% magic resistance cut (live -30%; dotaoss None)"]
fn ghost_form_has_a_stat_row_for_its_magic_vulnerability() {
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_ghost"), 1, 0);
    let row = effect_stat(Ef::GHOST_FORM, &laying);
    assert_eq!(row.map(|s| s.delta.magic_resist_pct), Some(-30));
}

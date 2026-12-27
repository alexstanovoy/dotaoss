//! What the client is told of Guardian Greaves's aura (Dota 7.42a, build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: modifier_item_guardian_greaves_aura grants +2.5 HP/s and +1.5 mana/s on live 7029 (Some((250, 150))); dotaoss effect_stat returns None"]
fn guardian_greaves_aura_has_a_stat_row_for_its_regen() {
    // Live Dota 7029: Guardian Aura gives +2.5 HP/s and +1.5 mana/s
    // (`modifier_item_guardian_greaves_aura`).
    let laying =
        Laying::unbonused(0).with_item(dotaoss_testkit::item("item_guardian_greaves"), 1, 0);
    let row = effect_stat(Ef::GUARDIAN_GREAVES_AURA, &laying);
    assert_eq!(
        row.map(|s| (s.delta.hp_regen_hundredths, s.delta.mana_regen_hundredths)),
        Some((250, 150))
    );
}

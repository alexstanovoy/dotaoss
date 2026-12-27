//! What the client is told of Balmhook's Shepherd's Protection (`modifier_item_balmhook_protection`),
//! whose stock tooltip reads `MODIFIER_PROPERTY_HEALTH_REGEN_CONSTANT` (+12 HP/s).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: BALMHOOK_PROTECTION has no effect_stat row for its +12 HP/s regen (live 7029 tooltip +12 = Some(1200), dotaoss None)"]
fn balmhook_protection_has_a_stat_row_for_its_health_regen() {
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_balmhook"), 1, 0);
    let row = effect_stat(Ef::BALMHOOK_PROTECTION, &laying);
    assert_eq!(row.map(|s| s.delta.hp_regen_hundredths), Some(1200));
}

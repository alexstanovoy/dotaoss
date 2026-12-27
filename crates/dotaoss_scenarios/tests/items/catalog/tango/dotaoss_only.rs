//! What a client is told of Tango's heal (`modifier_tango_heal`, Dota 7.42a build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::item;

/// Stock tooltip of `modifier_tango_heal` prints `MODIFIER_PROPERTY_HEALTH_REGEN_CONSTANT`
/// (`7.0` HP/s = `700` hundredths), which a client reads from the effect's stat row.
#[test]
#[ignore = "pv3 RED: modifier_tango_heal has no effect_stat row for its 7.0 HP/s health regen tooltip (live 7029: 700 hundredths; dotaoss: None)"]
fn tango_heal_has_a_stat_row_for_its_health_regen() {
    let laying = Laying::unbonused(0).with_item(item("item_tango"), 1, 0);
    let regen = effect_stat(Ef::TANGO_HEAL, &laying).map(|s| s.delta.hp_regen_hundredths);
    assert_eq!(regen, Some(700));
}

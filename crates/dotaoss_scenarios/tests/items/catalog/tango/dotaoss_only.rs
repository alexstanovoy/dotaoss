//! What a client is told of Tango's heal (`modifier_tango_heal`, Dota 7.42a build 7029).

use dotaoss_core::effect_def;
use dotaoss_testkit::effect;

/// Stock tooltip of `modifier_tango_heal` prints `MODIFIER_PROPERTY_HEALTH_REGEN_CONSTANT`
/// (`7.0` HP/s or `3.5` HP/s shared), which a client reads from the effect's stat row.
#[test]
#[ignore = "pv3 RED: modifier_tango_heal has no effect_stat row for its health regen tooltip (live 7029: MODIFIER_PROPERTY_HEALTH_REGEN_CONSTANT; dotaoss: stat=None)"]
fn tango_heal_has_a_stat_row_for_its_health_regen() {
    let key = "modifier_tango_heal";
    let has_stat = effect_def(effect(key)).is_some_and(|def| def.stat.is_some());
    assert!(has_stat, "{key} has no effect_stat row");
}

//! What a client is told of the effects of Swift Blink (Dota 7.42a, build 7029).

use dotaoss_core::effect_def;
use dotaoss_testkit::effect;

/// The numbers the stock tooltips of these effects print come from the effect's stat table: a
/// client has no other place to read them from.
#[test]
#[ignore = "pv3 RED: effects whose tooltip prints a stat have no row that tells it (stock: 35 and 40; dotaoss: no row)"]
fn swift_blink_effects_have_the_numbers_their_tooltips_print() {
    // Stock `AbilityValues`: bonus_agi_active 35 and bonus_movement 40.
    let told = ["modifier_item_swift_blink_buff"].map(|key| {
        (
            key,
            effect_def(effect(key)).is_some_and(|def| def.stat.is_some()),
        )
    });
    assert_eq!(told, told.map(|(key, _)| (key, true)));
}

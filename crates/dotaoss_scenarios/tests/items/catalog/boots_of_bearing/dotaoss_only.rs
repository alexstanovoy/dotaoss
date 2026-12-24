//! What a client is told of the effects of Boots of Bearing (Dota 7.42a, build 7029).

use dotaoss_core::effect_def;
use dotaoss_testkit::effect;

/// The numbers the stock tooltips of these effects print come from the effect's stat table: a
/// client has no other place to read them from.
#[test]
#[ignore = "pv3 RED: effects whose tooltip prints a stat have no row that tells it (stock: 15 and 2.5, 15 % and 50; dotaoss: no row)"]
fn boots_of_bearing_effects_have_the_numbers_their_tooltips_print() {
    // Stock `AbilityValues`: aura_movement_speed 15 and aura_health_regen 2.5;
    // bonus_movement_speed_pct 15 and bonus_attack_speed_pct 50.
    let told = [
        "modifier_item_boots_of_bearing_aura",
        "modifier_item_boots_of_bearing_active",
    ]
    .map(|key| {
        (
            key,
            effect_def(effect(key)).is_some_and(|def| def.stat.is_some()),
        )
    });
    assert_eq!(told, told.map(|(key, _)| (key, true)));
}

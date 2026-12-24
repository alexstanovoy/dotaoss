//! What a client is told of the effects of Shiva's Guard (Dota 7.42a, build 7029).

use dotaoss_core::effect_def;
use dotaoss_testkit::effect;

/// The numbers the stock tooltips of these effects print come from the effect's stat table: a
/// client has no other place to read them from.
#[test]
#[ignore = "pv3 RED: effects whose tooltip prints a stat have no row that tells it (stock: -40 and -30 %; dotaoss: no row)"]
fn shivas_guard_effects_have_the_numbers_their_tooltips_print() {
    // Stock `AbilityValues`: aura_attack_speed -40; blast_movement_speed -30.
    let told = [
        "modifier_item_shivas_guard_aura",
        "modifier_item_shivas_guard_blast",
    ]
    .map(|key| {
        (
            key,
            effect_def(effect(key)).is_some_and(|def| def.stat.is_some()),
        )
    });
    assert_eq!(told, told.map(|(key, _)| (key, true)));
}

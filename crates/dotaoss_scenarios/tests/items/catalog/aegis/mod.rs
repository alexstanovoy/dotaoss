//! Comprehensive parity tests for Aegis of the Immortal (`item_aegis`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `5.0s` reincarnation delay at death location
//! restoring full `max_hp` and `max_mana` and consuming Aegis, subsequent real death after Aegis
//! is consumed, Break/Mute do NOT disable Aegis, and cannot be backpacked or dropped.

mod legacy_non_vscript;

use dotaoss_proto::DamageKind;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Killing a hero carrying Aegis of the Immortal triggers a `5.0s` reincarnation timeline (dead at
/// `1.0s` and `4.0s`, alive past `5.2s` at exact death position with full `max_hp` and `max_mana`,
/// consuming `item_aegis`); Break and Mute do NOT block Aegis; a second lethal hit causes real
/// death.
#[test]
fn aegis_reincarnation_five_second_timeline_full_restore_and_consumption() {
    let (mut s, [carrier, killer]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_aegis")
            .held()
            .no_auto_attack(),
        // Place killer outside 600u auto-acquire range so respawned Pudge stays at death spot.
        Seat::dire(Hero::LINA).east(900).passive(),
    ]);
    s.observe(carrier).item("item_aegis").has.assert_true();

    // Break + Mute carrier and drop HP/mana low before lethal hit -> Aegis still triggers!
    s.hero(carrier)
        .set_vitals(Some(50), Some(10))
        .break_passives(3.s())
        .mute(3.s());
    s.hero(killer).hit(carrier, 500, DamageKind::Pure);
    s.wait_for_death(carrier, 1.s());

    // Mid-beat timeline during 5.0s reincarnation: still dead at +1.0s and +4.0s.
    s.advance(1.s());
    s.observe(carrier).alive.assert_false();
    s.advance(3.s());
    s.observe(carrier).alive.assert_false();

    // Past 5.0s (+5.5s total): reincarnated at death spot with full HP (700), full mana (267),
    // and item_aegis consumed!
    s.advance(1.5.s());
    s.observe(carrier).alive.assert_true();
    s.observe(carrier).hp.assert_eq(700);
    s.observe(carrier).mana.assert_eq(267);
    s.observe(carrier).pos.assert_within(
        ARENA_WEST,
        Interval::data("reincarnates at death spot", fixed!(0)..=fixed!(30)),
    );
    s.observe(carrier).item("item_aegis").has.assert_false();

    // Second lethal hit without Aegis -> real death (stays dead past 5.5s).
    s.hero(killer).hit(carrier, 2000, DamageKind::Pure);
    s.wait_for_death(carrier, 1.s());
    s.advance(5.5.s());
    s.observe(carrier).alive.assert_false();
}

/// Aegis reincarnation also triggers while Hexed and clears dispellable debuffs (Blight Stone).
#[test]
fn aegis_reincarnation_under_hex_clears_debuffs() {
    let (mut s, [carrier, killer]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_aegis")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(200)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
    ]);

    s.hero(killer).attack(carrier).until_hit_on(carrier);
    s.hero(killer).stop();
    s.observe(carrier).has_effect(Ef::CORRUPTION).assert_true();

    s.hero(carrier).hex(4.s());
    s.hero(killer).hit(carrier, 2000, DamageKind::Pure);
    s.wait_for_death(carrier, 1.s());
    s.advance(5.5.s());
    s.observe(carrier).alive.assert_true();
    s.observe(carrier).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(carrier).item("item_aegis").has.assert_false();
}

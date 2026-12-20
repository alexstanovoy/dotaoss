//! Comprehensive parity tests for Fluffy Hat (`item_fluffy_hat`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 250g (Home Shop — not Secret Shop), passive `+125` Health.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Passive `+125` HP stacks across multiple copies, preserves HP percentage when injured on
/// equip and drop, and reverts cleanly on drop.
#[test]
fn fluffy_hat_health_stacking_percent_preservation_and_drop() {
    // Lina L1: STR 21 -> 620 max HP.
    let (mut s, [lina, _foe]) = duel(Seat::rad(Hero::LINA), Seat::dire(Hero::AXE).east(600));
    s.observe(lina).max_hp.assert_eq(620);

    // Injure to 50% (310/620), equip Fluffy Hat -> 745 max HP, ~50% HP (~372..374).
    s.hero(lina).set_vitals(Some(310), None);
    s.hero(lina).item("item_fluffy_hat");
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(745);
    s.observe(lina).hp.assert_in(Interval::data(
        "50% HP preserved on +125 max HP (+0.1s regen 0.235 HP)",
        372..=374,
    ));

    // Second Fluffy Hat stacks linearly (+250 HP -> 870).
    s.hero(lina).item("item_fluffy_hat");
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(870);

    // Drop one Fluffy Hat -> 745 max HP, ~50% HP preserved.
    s.hero(lina).drop_item("item_fluffy_hat", arena_east(40));
    s.advance(300.ms());
    s.observe(lina).max_hp.assert_eq(745);
    s.observe(lina).hp.assert_in(Interval::data(
        "50% HP preserved on dropping one Fluffy Hat (+0.4s regen)",
        372..=376,
    ));
}

/// Backpack removes `+125` HP immediately with 6s mute on return; Manta illusions inherit raw
/// `+125` max HP; Break/Mute do not disable it; non-activatable.
#[test]
fn fluffy_hat_backpack_illusion_break_mute_and_non_activatable() {
    let (mut s, [am, foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).items(["item_fluffy_hat", "item_manta"]),
        Seat::dire(Hero::LINA).east(600),
    );
    // AM L1 (620) + Manta (+10 STR = +200) + Fluffy Hat (+125) = 945 max HP.
    s.observe(am).max_hp.assert_eq(945);

    // Break and Mute do not remove passive Fluffy Hat health.
    s.hero(foe).control(am, ControlKind::Break, 1.5.s());
    s.hero(foe).control(am, ControlKind::Mute, 1.5.s());
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(945);
    s.advance(1.6.s());

    // Manta illusions inherit raw +125 max HP.
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(am, 0);
    s.observe(ill).max_hp.assert_eq(945);

    // Backpack removes +125 HP immediately -> 820; after >5s, unbackpack enforces 6s mute.
    s.hero(am).backpack("item_fluffy_hat", 0);
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(820);
    s.advance(5.2.s());
    s.hero(am).unbackpack("item_fluffy_hat", 0);
    s.advance(3.s());
    s.observe(am).max_hp.assert_eq(820);
    s.advance(3.2.s());
    s.observe(am).max_hp.assert_eq(945);

    s.hero(am)
        .try_use_item("item_fluffy_hat")
        .expect_any_rejected();
}

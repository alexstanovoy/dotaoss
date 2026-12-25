//! Comprehensive parity tests for Imp Claw (`item_imp_claw`, Tier 2 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 2 Neutral Artifact (unpurchasable, unsellable, 10 Madstone at 15:00+).
//! - Passive guaranteed `130%` critical strike on attack (`7.0s` cooldown; Dormant Curio scales
//!   `crit_multiplier` by `+30%` to `169%`, tested in `legacy_non_vscript.rs`).
//! - A missed attack against 100% Windrun evasion DOES consume Imp Claw's `7.0s` cooldown on both
//!   live Dota 7029 and `dotaoss`; Break & Mute do not disable it. The cooldown starts when the
//!   critical attack STARTS (one attack point before the hit) and is spent with one broken off.
//! - Manta illusions do NOT proc Imp Claw's `130%` crit.

mod legacy_non_vscript;

use std::time::Duration;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, offset};

/// Guaranteed `130%` crit on hit 1 starting `7.0s` CD, normal `100%` hit during CD, missed attack
/// against Windrun consumes the `7.0s` CD without dealing damage, and Break & Mute do not disable
/// Imp Claw.
#[test]
fn imp_claw_crit_cooldown_miss_and_break_mute() {
    // Pudge L1 (dmg 70..76) hitting Lina L1 (armor 3.5 -> 0.82645, 0 damage block):
    // - Normal hit: 70..76 * 0.82645 = 57.9..62.8 (56..=65).
    // - Imp Claw 130% crit: 70..76 * 1.30 * 0.82645 = 75.2..81.7 (74..=83).
    let (mut s, [pudge, foe, wr]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(120).held().no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .offset(120, -180)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Hit 1: guaranteed 130% crit (74..=83) and starts 7.0s CD!
    let m1 = s.checkpoint();
    s.hero(pudge).attack(foe).until_hit_on(foe);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Imp Claw 130% crit (70..76 * 1.30 * 0.82645 = 75..82)",
            74..=83,
        ));
    s.observe(pudge)
        .item("item_imp_claw")
        .cooldown
        .assert_in(Interval::data(
            "Imp Claw 7.0s CD 0.1s after the crit, started one attack point (0.4425s) before it",
            6.39.s()..=6.51.s(),
        ));

    // 2. Hit 2 during CD: normal 100% hit (56..=65).
    let m2 = s.checkpoint();
    s.hero(pudge).attack(foe).until_hit_on(foe);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Normal 100% hit while Imp Claw on CD (70..76 * 0.82645 = 58..63)",
            56..=65,
        ));

    // 3. Wait past 7.0s CD -> missed attack vs 100% Windrun evasion deals 0 damage YET consumes
    //    Imp Claw's 7.0s cooldown (verified live 7029).
    s.advance(7.2.s());
    s.observe(pudge)
        .item("item_imp_claw")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.hero(pudge).at(offset(ARENA_WEST, 0, -180));
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m_miss = s.checkpoint();
    s.hero(pudge).attack(wr);
    s.advance(1.0.s()); // Pudge attack_point 0.5s -> swings once and misses against 6s Windrun
    s.hero(pudge).stop();
    s.observe_damage_since(m_miss, wr).total().assert_eq(0);
    s.observe(pudge)
        .item("item_imp_claw")
        .cooldown
        .assert_in(Interval::data(
            "Missed attack vs Windrun consumes Imp Claw 7.0s CD from its start: live 6.2, 6.0 \
             without the first-swing wait (dota-742a-7029-first-swing-waits-for-a-think)",
            5.95.s()..=6.3.s(),
        ));

    // 4. Wait past 7.0s CD -> Break & Mute do not disable Imp Claw crit!
    s.advance(7.2.s());
    s.hero(pudge).at(ARENA_WEST);
    s.hero(foe).set_vitals(Some(620), None);
    s.hero(foe).control(pudge, ControlKind::Break, 3.s());
    s.hero(foe).control(pudge, ControlKind::Mute, 3.s());
    s.advance(100.ms());
    let m_bm = s.checkpoint();
    s.hero(pudge).attack(foe).until_hit_on(foe);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_bm, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Imp Claw 130% crit still triggers under Break+Mute",
            74..=83,
        ));
}

/// On live Dota 7029, Manta illusions do NOT proc Imp Claw's `130%` crit (`35..38` non-crit
/// damage, not `46..49`).
#[test]
fn imp_claw_manta_illusion_does_not_proc_crit() {
    // Pudge L1 (70..76 base dmg) + Manta (+10 STR) + 2x Reaver (+50 STR) -> 130..136 base dmg.
    // Melee Manta illusion (33%) = 42.9..44.9 vs Lina L1 (armor 3.5 -> 0.82645):
    // - Without Imp Claw's crit: 42.9..44.9 * 0.82645 = 35.5..37.1 (34..=39).
    // - With it: 42.9..44.9 * 1.30 * 0.82645 = 46.1..48.2 (46..49).
    let (mut s, [pudge, foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items(["item_manta", "item_reaver", "item_reaver"])
            .neutral(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(120).held().no_auto_attack(),
    ]);

    s.hero(pudge).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(pudge, 0);
    let ill1 = s.illusion(pudge, 1);
    s.hero(pudge).at(offset(ARENA_WEST, -200, 0));
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.advance(100.ms());
    s.unit(ill).at(ARENA_WEST).stop();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion does NOT proc Imp Claw crit (33% of 130..136 * 0.826 = 35..38)",
            34..=39,
        ));
    s.observe(pudge)
        .item("item_imp_claw")
        .cooldown
        .assert_eq(Duration::ZERO);
}

/// Live Dota 7029 rolls Imp Claw's critical strike when the attack STARTS and starts its `7.0s`
/// cooldown there, one attack point (`0.5 / 1.13 = 0.4425s` for Pudge L1) before the hit lands:
/// read `0.1s` after the crit lands the cooldown shows `6.4` (`7.0 - 0.4425 - 0.1..0.133 =
/// 6.42..6.46`, reported in `0.1s` steps).
#[test]
fn imp_claw_cooldown_starts_when_the_critical_attack_starts() {
    let (mut s, [pudge, foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(120).held().no_auto_attack(),
    ]);
    let m = s.checkpoint();
    s.hero(pudge).attack(foe).until_hit_on(foe);
    s.hero(pudge).stop();
    s.advance(100.ms());
    // Control: the first hit is the guaranteed 130% crit.
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Imp Claw 130% crit (70..76 * 1.30 * 0.82645 = 75.2..81.7)",
            75..=82,
        ));
    s.observe(pudge)
        .item("item_imp_claw")
        .cooldown
        .assert_in(Interval::data(
            "7.0s CD started one attack point before the hit, read 0.1s after it \
             (7.0 - 0.4425 - 0.1..0.133 = 6.42..6.46, live 0.1s steps in float32, +-0.01)",
            6.39.s()..=6.51.s(),
        ));
}

#[test]
fn imp_claw_octarine_reduces_cd_and_attack_cancel_spends_cd() {
    let (mut s, [lina, pudge, foe1, foe2]) = arena_facing([
        Seat::rad(Hero::LINA)
            .neutral(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .offset(0, -250)
            .item("item_octarine_core")
            .neutral(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::AXE)
            .east(120)
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::AXE)
            .offset(120, -250)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ]);

    // 1. Cancelling Lina's long attack windup (0.65s) mid-swing STILL spends Imp Claw's 7.0s CD!
    let m_cancel = s.checkpoint();
    s.hero(lina).attack(foe1);
    s.advance(250.ms());
    s.hero(lina).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_cancel, foe1).total().assert_eq(0);
    s.observe(lina)
        .item("item_imp_claw")
        .cooldown
        .assert_in(Interval::data(
            "Cancelled windup still consumes Imp Claw 7.0s CD (live ~6.9s, dotaoss ~6.6s)",
            6.4.s()..=7.0.s(),
        ));

    // 2. Octarine Core 20% CDR reduces Imp Claw's 7.0s CD to 5.6s (read 0.1s after crit hit).
    s.hero(pudge).attack(foe2).until_hit_on(foe2);
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe(pudge)
        .item("item_imp_claw")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR: 7.0 * 0.8 = 5.6s minus attack point (0.44s) and 0.1s = ~5.05s",
            4.9.s()..=5.3.s(),
        ));
}

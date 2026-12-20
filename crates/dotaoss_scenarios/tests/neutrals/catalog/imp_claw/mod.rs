//! Comprehensive parity tests for Imp Claw (`item_imp_claw`, Tier 2 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 2 Neutral Artifact (unpurchasable, unsellable, 10 Madstone at 15:00+).
//! - Passive guaranteed `130%` critical strike on attack (`7.0s` cooldown; Dormant Curio scales
//!   `crit_multiplier` by `+30%` to `169%`, tested in `legacy_non_vscript.rs`).
//! - A missed attack against 100% Windrun evasion DOES consume Imp Claw's `7.0s` cooldown on both
//!   live Dota 7029 and `dotaoss`; Break & Mute do not disable it. Live starts the cooldown when the
//!   critical attack STARTS (one attack point before the hit), `dotaoss` on the hit (pinned as
//!   `pv3 RED` below).
//! - On live Dota 7029, Manta illusions do NOT proc Imp Claw's `130%` crit (pinned as `pv3 RED`
//!   below).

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
            "Imp Claw 7.0s CD 0.1s after the crit: live 6.4 (starts at attack start), dotaoss 6.867 \
             (starts on the hit), pinned by imp_claw_cooldown_starts_when_the_critical_attack_starts",
            6.39.s()..=6.9.s(),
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
            "Missed attack vs Windrun consumes Imp Claw 7.0s CD: live 6.2 (attack start), dotaoss \
             6.433 (attack point), pinned by imp_claw_cooldown_starts_when_the_critical_attack_starts",
            6.19.s()..=6.5.s(),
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
/// damage), whereas `dotaoss` exposes `IMP_CLAW_CRIT` via `Strike::Crit::by_illusions() == true`
/// in `strike.rs:897` so Manta illusions crit for `130%` (`46..49`).
#[test]
#[ignore = "pv3 RED: live Dota 7029 Manta illusions do not proc Imp Claw's 130% crit (act 37, solo and batch), while dotaoss lets illusions crit via Strike::Crit::by_illusions() in strike.rs:897 (SOFT 48)"]
fn imp_claw_manta_illusion_does_not_proc_crit() {
    // Pudge L1 (70..76 base dmg) + Manta (+10 STR) + 2x Reaver (+50 STR) -> 130..136 base dmg.
    // Melee Manta illusion (33%) = 42.9..44.9 vs Lina L1 (armor 3.5 -> 0.82645):
    // - Live Dota 7029 (no Imp Claw crit): 42.9..44.9 * 0.82645 = 35.5..37.1 (34..=39).
    // - Buggy dotaoss (130% Imp Claw crit): 42.9..44.9 * 1.30 * 0.82645 = 46.1..48.2 (46..49).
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
/// 6.42..6.46`, reported in `0.1s` steps). `dotaoss` starts the cooldown on the hit (`6.867`).
#[test]
#[ignore = "pv3 RED: dotaoss starts Imp Claw's 7s cooldown on the critical hit (SOFT item_cd=6.866666667s 0.1s after it) while live 7029 starts it when the attack starts, one attack point earlier (act 6.4000005722046)"]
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
    // Control (equal in both engines): the first hit is the guaranteed 130% crit.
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

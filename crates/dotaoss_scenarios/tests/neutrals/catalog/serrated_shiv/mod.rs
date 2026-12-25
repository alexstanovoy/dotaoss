//! Comprehensive parity tests for Serrated Shiv (`item_serrated_shiv`, Tier 3 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 3 Neutral Artifact (unpurchasable, unsellable, 10 Madstone at 30:00+).
//! - Passive `30%` proc (`apply_effectiveness = 1`), `1.5s` cooldown: grants True Strike (pierces
//!   100% Windrun evasion) and deals `10%` of target's current HP as physical damage (`13%` with
//!   Dormant Curio, tested in `legacy_non_vscript.rs`; `200`/`260` fixed vs Roshan), as part of the
//!   attack itself.
//! - Ignores Break & Mute; purely passive.
//! - On live Dota 7029, Manta illusions DO proc Serrated Shiv at effectiveness-scaled `10.5%`
//!   chance (`30% * 35%`), piercing 100% Windrun evasion and dealing `10%` current HP.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, offset};

/// Serrated Shiv (`30%` chance, `1.5s` CD) pierces 100% Windrun evasion via True Strike, deals
/// `10%` current HP physical damage, starts `1.5s` cooldown, and works under Break & Mute.
#[test]
fn serrated_shiv_true_strike_current_hp_damage_cooldown_and_break_mute() {
    // Windranger L7 with 3x Heart (+105 STR = +2100 HP -> max_hp ~3260, armor ~5.43 -> phys factor
    // ~0.754); Lina L1 (49..57 dmg) + Hyperstone (+70 AS):
    // Bare Shiv True Strike proc against 100% evasion Windrun (`wait_for_damage_on` guarantees a
    // proc hit): attack (37..43 after armor) + 10% current HP (~326 * 0.754 = 246) = 283..289 live.
    let (mut s, [lina, wr]) = arena_facing([
        Seat::rad(Hero::LINA)
            .item("item_hyperstone")
            .neutral(3, "item_serrated_shiv", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(300)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items(["item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ]);

    s.hero(wr).control(lina, ControlKind::Break, 6.s());
    s.hero(wr).control(lina, ControlKind::Mute, 6.s());
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m1 = s.checkpoint();
    s.hero(lina).attack(wr);
    s.wait_for_damage_on(lina, wr, 8.s());
    s.hero(lina).stop();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_serrated_shiv")
        .cooldown
        .assert_in(Interval::data(
            "Serrated Shiv 1.5s CD from the launch, read after the 300u/1000 flight + 0.1s \
             (1.5 - 0.433 = 1.067; live 0.1s steps in float32, +-0.01)",
            0.99.s()..=1.11.s(),
        ));
    s.observe_damage_since(m1, wr)
        .total()
        .assert_in(Interval::data(
            "Shiv proc hit: attack (49..57 * 0.754 = 37..43) + 10% current HP phys (0.1 * 3260 * 0.754 \
             = 246, read before the attack lands) = 283..289, +-1 fractional HP",
            282..=290,
        ));
}

/// On live Dota 7029, Manta illusions DO proc Serrated Shiv (`proc_chance` has
/// `apply_effectiveness = 1` -> `30% * 35% = 10.5%`), piercing 100% Windrun evasion and dealing
/// `10%` current HP physical damage (`~77` vs L7 Windranger).
#[test]
fn serrated_shiv_manta_illusion_procs_true_strike_and_bleed() {
    // Juggernaut L1 (BAT 1.4, no L1 crit) + Manta + 5x Hyperstone (~3.5 attacks/s per illusion;
    // 2 illusions = ~35 swings in 5.0s of 6.0s Windrun -> >=1 proc guaranteed by PRD, <=6 procs
    // bounded by 1.5s CD per illusion). Each proc vs L7 Windranger (860 HP, armor 5.43 -> 0.754):
    //   melee illusion attack (~25 * 0.754 = 19) + 10% current HP (86 * 0.754 = 65) = ~84 dmg.
    //   1..=6 procs -> 70..=460 total damage (0 without one).
    let (mut s, [jugg, wr]) = arena_facing([
        Seat::rad(Hero::JUGGERNAUT)
            .items([
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .neutral(3, "item_serrated_shiv", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(150)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .held()
            .no_auto_attack(),
    ]);

    s.hero(jugg).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(jugg, 0);
    let ill1 = s.illusion(jugg, 1);
    s.hero(jugg).at(offset(ARENA_WEST, -300, 0));
    s.unit(ill1).at(offset(ARENA_WEST, 0, 140)).stop();
    s.advance(100.ms());
    s.unit(ill0).at(offset(ARENA_WEST, 0, -100)).stop();
    s.advance(100.ms());

    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m = s.checkpoint();
    s.unit(ill0).attack(wr);
    s.unit(ill1).attack(wr);
    s.advance(5.s());
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.advance(100.ms());
    s.observe_damage_since(m, wr)
        .total()
        .assert_in(Interval::data(
            "Manta illusions proc Serrated Shiv through 100% Windrun (1..=6 procs: 84..~430)",
            70..=460,
        ));
}

/// Live Dota 7029 reports Serrated Shiv's `10%` current-HP proc as part of the attack itself
/// (`OnEntityHurt` has no inflictor, so `by_item("item_serrated_shiv") = 0` and `by_attack()`
/// equals the whole hit).
#[test]
fn serrated_shiv_proc_damage_is_reported_as_attack_damage() {
    let (mut s, [lina, wr]) = arena_facing([
        Seat::rad(Hero::LINA)
            .item("item_hyperstone")
            .neutral(3, "item_serrated_shiv", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(300)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items(["item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ]);
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m = s.checkpoint();
    s.hero(lina).attack(wr);
    s.wait_for_damage_on(lina, wr, 8.s());
    s.hero(lina).stop();
    s.advance(100.ms());
    // Control (equal in both engines): the True Strike proc hit lands attack + 10% current HP.
    s.observe_damage_since(m, wr)
        .total()
        .assert_in(Interval::data(
            "Shiv proc hit: attack (49..57 * 0.754 = 37..43) + 10% current HP phys (0.1 * 3260 * 0.754 \
             = 246, read before the attack lands) = 283..289, +-1 fractional HP",
            282..=290,
        ));
    s.observe_damage_since(m, wr)
        .by_item("item_serrated_shiv")
        .assert_eq(0);
}

#[test]
fn serrated_shiv_octarine_core_reduces_proc_cooldown() {
    // Octarine Core (-25% CDR): reduces Serrated Shiv's 1.5s proc cooldown to 1.125s!
    let (mut s, [sven, front]) = arena_facing([
        Seat::rad(Hero::SVEN)
            .item("item_octarine_core")
            .item("item_hyperstone")
            .neutral(3, "item_serrated_shiv", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(120)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items([Item::HEART; 3])
            .held()
            .no_auto_attack(),
    ]);
    s.advance(100.ms());
    s.hero(front)
        .cast(Ab::WINDRUN)
        .until_effect(front, Ef::WINDRUN);

    let m = s.checkpoint();
    s.hero(sven).attack(front);
    s.wait_for_damage_on(sven, front, 8.s());
    s.hero(sven).stop();
    s.advance(100.ms());
    s.observe(sven)
        .item("item_serrated_shiv")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 25% CDR on 1.5s Shiv CD -> ~1.0s at +0.1s read",
            0.85.s()..=1.15.s(),
        ));
    s.observe_damage_since(m, front)
        .total()
        .assert_in(Interval::data(
            "Control: Shiv proc hit on Windrun target",
            250..=360,
        ));
}

#[test]
#[ignore = "pv3 RED: Battle Fury cleave omits Serrated Shiv's 10% current-HP physical attack \
            bonus: live Dota 7029 cleaves 220 onto back Lina, dotaoss cleaves only 57"]
fn serrated_shiv_current_hp_bonus_cleaves_with_battle_fury() {
    // Live Dota 7029: Serrated Shiv's 10% current-HP physical bonus is part of the attack damage
    // that Battle Fury cleaves (60% hero cleave deals ~220 onto back Lina, not ~57 from base attack alone).
    let (mut s, [sven, front, back]) = arena_facing([
        Seat::rad(Hero::SVEN)
            .item("item_bfury")
            .item("item_hyperstone")
            .neutral(3, "item_serrated_shiv", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(120)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items([Item::HEART; 3])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(260)
            .items([Item::HEART; 2])
            .held()
            .no_auto_attack(),
    ]);
    s.advance(100.ms());
    s.hero(front)
        .cast(Ab::WINDRUN)
        .until_effect(front, Ef::WINDRUN);

    let m = s.checkpoint();
    s.hero(sven).attack(front);
    s.wait_for_damage_on(sven, front, 8.s());
    s.hero(sven).stop();
    s.advance(100.ms());
    // Control (equal in both engines): front Windrunner takes full Shiv proc (~332..334).
    s.observe_damage_since(m, front)
        .total()
        .assert_in(Interval::data(
            "Control: Shiv proc hit on Windrun target",
            310..=355,
        ));
    // Live Dota 7029: BFury 60% hero cleave copies base attack + Shiv 10% current-HP bonus = ~220!
    s.observe_damage_since(m, back)
        .by_item("item_bfury")
        .assert_in(Interval::data(
            "BFury 60% cleave includes Shiv 10% current-HP bonus (~220)",
            205..=235,
        ));
}

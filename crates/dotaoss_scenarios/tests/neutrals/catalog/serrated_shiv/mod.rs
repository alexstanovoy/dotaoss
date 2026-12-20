//! Comprehensive parity tests for Serrated Shiv (`item_serrated_shiv`, Tier 3 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 3 Neutral Artifact (unpurchasable, unsellable, 10 Madstone at 30:00+).
//! - Passive `30%` proc (`apply_effectiveness = 1`), `1.5s` cooldown: grants True Strike (pierces
//!   100% Windrun evasion) and deals `10%` of target's current HP as physical damage (`13%` with
//!   Dormant Curio and `by_item("item_serrated_shiv")` inflictor, tested in
//!   `legacy_non_vscript.rs`; `200`/`260` fixed vs Roshan).
//! - Ignores Break & Mute; purely passive.
//! - On live Dota 7029, Manta illusions DO proc Serrated Shiv at effectiveness-scaled `10.5%`
//!   chance (`30% * 35%`), piercing 100% Windrun evasion and dealing `10%` current HP (pinned as
//!   `pv3 RED` below).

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
            "Shiv proc hit: attack (49..57 * 0.754 = 37..43) + 10% current HP phys (live 0.1 * 3260 * 0.754 \
             = 246, read before the attack lands; dotaoss 243, read after it) = 280..289, +-1 fractional HP",
            279..=290,
        ));
}

/// On live Dota 7029, Manta illusions DO proc Serrated Shiv (`proc_chance` has
/// `apply_effectiveness = 1` -> `30% * 35% = 10.5%`), piercing 100% Windrun evasion and dealing
/// `10%` current HP physical damage (`~77` vs L7 Windranger). In `dotaoss`, `ITEM_SERRATED_SHIV`
/// (`item_mechanics.rs:1951`) leaves `works_on_illusions = false`, so `equipped_neutral_artifact`
/// returns `None` for illusions and deals `0` damage.
#[test]
#[ignore = "pv3 RED: live Dota 7029 Manta illusions proc Serrated Shiv (apply_effectiveness=1 -> 10.5% chance) through 100% Windrun (act 74 solo, 230 batch), while dotaoss leaves works_on_illusions=false on ITEM_SERRATED_SHIV in item_mechanics.rs:1951 (SOFT 0)"]
fn serrated_shiv_manta_illusion_procs_true_strike_and_bleed() {
    // Juggernaut L1 (BAT 1.4, no L1 crit) + Manta + 5x Hyperstone (~3.5 attacks/s per illusion;
    // 2 illusions = ~35 swings in 5.0s of 6.0s Windrun -> >=1 proc guaranteed by PRD, <=6 procs
    // bounded by 1.5s CD per illusion). Each proc vs L7 Windranger (860 HP, armor 5.43 -> 0.754):
    //   melee illusion attack (~25 * 0.754 = 19) + 10% current HP (86 * 0.754 = 65) = ~84 dmg.
    //   1..=6 procs -> 70..=460 total damage (vs 0 in dotaoss).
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
            "Manta illusions proc Serrated Shiv through 100% Windrun (1..=6 procs: 84..~430; dotaoss=0)",
            70..=460,
        ));
}

/// Live Dota 7029 reports Serrated Shiv's `10%` current-HP proc as part of the attack itself
/// (`OnEntityHurt` has no inflictor, so `by_item("item_serrated_shiv") = 0` and `by_attack()`
/// equals the whole hit); `dotaoss` credits the proc to the item (`243`).
#[test]
#[ignore = "pv3 RED: dotaoss credits Serrated Shiv's 10% current-HP proc to item_serrated_shiv (SOFT by_item=243) while live 7029 reports it as attack damage with no inflictor (act by_item=0; total 284 solo, 288 batch vs dotaoss 280: live reads the 10% current HP before the attack lands, dotaoss after it)"]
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
            "Shiv proc hit: attack (49..57 * 0.754 = 37..43) + 10% current HP phys (live 0.1 * 3260 * 0.754 \
             = 246, read before the attack lands; dotaoss 243, read after it) = 280..289, +-1 fractional HP",
            279..=290,
        ));
    s.observe_damage_since(m, wr)
        .by_item("item_serrated_shiv")
        .assert_eq(0);
}

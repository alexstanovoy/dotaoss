//! Comprehensive parity tests for Mind Breaker (`item_mind_breaker`, Tier 4 neutral).
//!
//! Verified against live Dota 7.42a (`build 7029`): passive `14.0s` CD (`11.2s` Octarine) on-hit
//! `2.0s` Silence (`apply_effectiveness = 1`, `apply_curio_bonus = 1`), `0` bonus magic damage and
//! `0` bonus attack speed in 7.42a, basic dispel clears Silence, missed attacks do not proc or spend
//! CD, BKB blocks Silence, Break/Mute persistence, Manta illusion behavior, ranged CD launch vs
//! impact timing, and Tier 4 Madstone / Curio / Evolved scaling.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Landing an attack with Mind Breaker applies `2.0s` Silence (`silenced == true` at `+0.5s` and
/// `+1.7s`, `false` at `+2.3s`), enters `14.0s` CD (`11.2s` with Octarine Core), deals `0` bonus
/// magic damage (`by_item("item_mind_breaker") == 0`), does not re-proc during CD, and basic
/// dispel (Disperser) clears the Silence immediately.
#[test]
fn mind_breaker_silence_duration_cooldown_octarine_zero_bonus_dmg_and_dispel() {
    let (mut s, [attacker, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(4, "item_mind_breaker", None),
        Seat::dire(Hero::LINA)
            .east(120)
            .items(["item_disperser", "item_heart"]),
    ]);

    // 1. First hit applies 2.0s Silence, enters 14.0s CD, deals 0 item bonus damage.
    let m1 = s.checkpoint();
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.observe(attacker)
        .item("item_mind_breaker")
        .cooldown
        .assert_in(Interval::data("Mind Breaker 14.0s CD", 13.7.s()..=14.0.s()));
    s.observe_damage_since(m1, foe)
        .by_item("item_mind_breaker")
        .assert_eq(0);

    // Mid-beat timeline: silenced at +0.5s and +1.7s, expired by +2.3s.
    s.advance(0.5.s());
    s.observe(foe).silenced.assert_true();
    s.advance(1.2.s());
    s.observe(foe).silenced.assert_true();
    s.advance(0.6.s());
    s.observe(foe).silenced.assert_false();

    // 2. Attacking during 14.0s CD does NOT re-silence target.
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.advance(0.1.s());
    s.observe(foe).silenced.assert_false();

    // 3. Octarine Core (20% CDR) cuts Mind Breaker CD 14.0s -> 11.2s, and basic dispel
    //    (Disperser self) clears Silence immediately.
    s.hero(attacker)
        .refresh_hero(true, true)
        .item("item_octarine_core");
    s.advance(0.1.s());
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.observe(attacker)
        .item("item_mind_breaker")
        .cooldown
        .assert_in(Interval::data(
            "14.0s * 0.8 Octarine CDR = 11.2s",
            10.9.s()..=11.25.s(),
        ));
    s.observe(foe).silenced.assert_true();
    s.hero(foe).use_item_on("item_disperser", foe).until_cast();
    s.observe(foe).silenced.assert_false();
}

/// Missed attack (Windrun `100%` evasion) does NOT silence or spend Mind Breaker CD, BKB blocks
/// Silence, and Break + Mute on attacker do NOT disable Mind Breaker.
#[test]
fn mind_breaker_missed_attack_bkb_and_break_mute() {
    let (mut s, [attacker, wr, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(4, "item_mind_breaker", None),
        Seat::dire(Hero::WINDRUNNER).east(110).learn(Ab::WINDRUN, 1),
        Seat::dire(Hero::PUDGE)
            .east(-110)
            .items(["item_black_king_bar", "item_heart"]),
    ]);

    // 1. Missed attack vs Windrun 100% evasion: NO silence and NO CD spent.
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    s.hero(attacker).attack(wr);
    s.advance(1.0.s());
    s.hero(attacker).stop();
    s.observe(wr).silenced.assert_false();
    s.observe(attacker)
        .item("item_mind_breaker")
        .cooldown
        .assert_eq(0.s());

    // 2. BKB blocks Silence on foe (first BKB lasts 9.0s -> wait 9.5s for it to expire).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.advance(0.1.s());
    s.observe(foe).silenced.assert_false();
    s.advance(9.5.s());

    // 3. Break + Mute do NOT disable Mind Breaker passive!
    s.hero(attacker)
        .refresh_hero(true, true)
        .break_passives(3.s())
        .mute(3.s());
    s.advance(0.1.s());
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.observe(foe).silenced.assert_true();
}

/// Manta illusions do NOT proc Mind Breaker's Silence (`silenced == false` in both `dotaoss` and
/// live Dota 7.42a `build 7029`).
#[test]
fn mind_breaker_manta_illusion_does_not_silence() {
    let (mut s, [attacker, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_manta")
            .neutral(4, "item_mind_breaker", None),
        Seat::dire(Hero::PUDGE).east(150).item("item_heart"),
    ]);

    s.hero(attacker).use_item("item_manta").until_cast();
    s.advance(0.25.s());
    let ill = s.illusion(attacker, 0);
    s.unit(ill).stop();
    s.advance(0.1.s());
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(0.2.s());
    s.observe(foe).silenced.assert_false();
}

/// Ranged Mind Breaker (`550u` flight at `1000` speed -> `0.55s`) starts its `14.0s` cooldown on
/// projectile IMPACT (`13.8..=14.0s` right on impact), NOT on attack launch (`~13.45s`).
#[test]
fn mind_breaker_ranged_cooldown_starts_on_impact_not_launch() {
    let (mut s, [lina, foe]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(4, "item_mind_breaker", None),
        Seat::dire(Hero::PUDGE).east(550).item("item_heart"),
    ]);

    s.hero(lina).attack(foe).until_hit_on(foe);
    s.hero(lina).stop();
    s.observe(foe).silenced.assert_true();
    s.observe(lina)
        .item("item_mind_breaker")
        .cooldown
        .assert_in(Interval::data(
            "14.0s CD started on impact",
            13.8.s()..=14.0.s(),
        ));
}

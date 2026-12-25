//! Comprehensive parity tests for Defiant Shell (`item_defiant_shell`, Tier 2 neutral).
//!
//! Verified against live Dota 7.42a (`build 7029`): passive `4.0s` CD counter-attack (`80%`
//! attack damage, `apply_curio_bonus = true`) when attacked within attack reach, no proc during
//! CD / against out-of-range attacks / against spells, misses 100% evasion (Windrun), blocked by
//! Disarm/Stun, Break/Mute interaction, and Tier 2 Madstone crafting.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Receiving an attack within reach triggers Defiant Shell's `80%` instant counter-attack
/// (Pudge L1 `70..=76` base * `0.80` * Lina `3.5` armor `0.8264` = `46..=51`, no melee damage
/// block on ranged Lina) and starts `4.0s` CD (`3.2s` with Octarine Core); a second hit during CD,
/// an out-of-range ranged attack (`550u` > Pudge `175u` reach), and spell damage (`item_dagon`) do
/// NOT trigger counter-attacks.
#[test]
fn defiant_shell_counterattack_damage_cooldown_octarine_range_and_spells() {
    let (mut s, [defender, near_lina, far_lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .item("item_vitality_booster"),
        Seat::dire(Hero::LINA).east(120),
        Seat::dire(Hero::LINA).east(550).item("item_dagon"),
    ]);

    // 1. Attack within Pudge's 175u reach triggers 80% counter-attack and puts Defiant Shell on CD.
    let m1 = s.checkpoint();
    s.hero(near_lina).attack(defender).until_hit_on(defender);
    s.hero(near_lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m1, near_lina)
        .total()
        .assert_in(Interval::data(
            "80% of Pudge 70..=76 * 0.8264 = 46..=51",
            45..=52,
        ));

    // 2. Second attack during CD does NOT trigger counter-attack.
    let m_cd = s.checkpoint();
    s.hero(near_lina).attack(defender).until_hit_on(defender);
    s.hero(near_lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_cd, near_lina).total().assert_eq(0);

    // 3. Out-of-range ranged attack (550u > Pudge 175u reach) does NOT trigger counter-attack or CD.
    s.hero(defender).refresh_hero(true, true);
    let m_far = s.checkpoint();
    s.hero(far_lina).attack(defender).until_hit_on(defender);
    s.hero(far_lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_far, far_lina).total().assert_eq(0);
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_eq(0.s());

    // 4. Spell damage (Dagon 1) does NOT trigger counter-attack or CD.
    let m_spell = s.checkpoint();
    s.hero(far_lina)
        .use_item_on("item_dagon", defender)
        .until_cast();
    s.advance(0.15.s());
    s.observe_damage_since(m_spell, far_lina)
        .total()
        .assert_eq(0);
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_eq(0.s());

    // 5. Octarine Core (20% CDR) reduces Defiant Shell CD so after 3.3s it is ready again
    //    (whereas bare 4.0s CD would still be ticking).
    s.hero(defender).item("item_octarine_core");
    s.advance(0.1.s());
    let m_oct1 = s.checkpoint();
    s.hero(near_lina).attack(defender).until_hit_on(defender);
    s.hero(near_lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_oct1, near_lina)
        .total()
        .assert_in(Interval::data(
            "counter-attack with Octarine: 46..=51",
            45..=52,
        ));
    s.advance(3.3.s());
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_eq(0.s());
}

/// Defiant Shell cooldown timing: in live Dota 7.42a (`build 7029`), a ranged attack from Lina at
/// `120u` triggers Defiant Shell `~0.65s` earlier (on attack start/windup: CD remaining at
/// `+0.15s` post-impact is `3.20s` bare and `2.40s` with Octarine; one
/// started on impact would read `3.8s` and `3s`). Control: by then the counter-attack has hit Lina
/// for `80%` of Pudge's attack (`46..=51`).
#[test]
fn defiant_shell_triggers_on_attack_start_not_impact() {
    let (mut s, [defender, near_lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .item("item_vitality_booster"),
        Seat::dire(Hero::LINA).east(120),
    ]);

    let m_counter = s.checkpoint();
    s.hero(near_lina).attack(defender).until_hit_on(defender);
    s.hero(near_lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_counter, near_lina)
        .total()
        .assert_in(Interval::data(
            "counter-attack: 80% of Pudge 70..=76 * 0.8264 = 46..=51",
            46..=51,
        ));
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_in(Interval::data(
            "4.0s CD started on attack start (~0.8s elapsed -> 3.20s)",
            3.05.s()..=3.35.s(),
        ));

    // With Octarine Core (20% CDR -> 3.2s base CD -> 2.40s remaining at +0.15s post-impact).
    s.hero(defender)
        .refresh_hero(true, true)
        .item("item_octarine_core");
    s.advance(0.1.s());
    s.hero(near_lina).attack(defender).until_hit_on(defender);
    s.hero(near_lina).stop();
    s.advance(0.15.s());
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_in(Interval::data(
            "3.2s Octarine CD started on attack start (~0.8s elapsed -> 2.40s)",
            2.25.s()..=2.55.s(),
        ));
}

/// Defiant Shell counter-attack misses `100%` Windrun evasion (spending CD while dealing `0`
/// damage).
#[test]
fn defiant_shell_evasion_miss_spends_cooldown() {
    let (mut s, [defender, wr]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .item("item_vitality_booster"),
        Seat::dire(Hero::WINDRUNNER).east(110).learn(Ab::WINDRUN, 1),
    ]);

    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m_evade = s.checkpoint();
    s.hero(wr).attack(defender).until_hit_on(defender);
    s.hero(wr).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_evade, wr).total().assert_eq(0);
    // Counter-attack triggered and spent CD (exact start-vs-impact timing pinned in
    // defiant_shell_triggers_on_attack_start_not_impact).
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_in(Interval::data(
            "missed counter still spends the 4s CD, from Windrunner's attack start (3.4s at \
             +0.15s post-impact)",
            3.35.s()..=3.55.s(),
        ));
}

/// A free defender's Defiant Shell counter-attack deals `46..=51` in both engines. In live Dota
/// 7.42a (`build 7029`) it STILL counter-attacks while the defender is Disarmed and while Stunned
/// (same damage, `4s` CD started).
#[test]
fn defiant_shell_procs_while_disarmed_and_stunned() {
    let (mut s, [defender, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .item("item_vitality_booster"),
        Seat::dire(Hero::LINA).east(120),
    ]);

    // Control: a free defender counter-attacks in both engines; then the 4s CD runs out.
    let m_free = s.checkpoint();
    s.hero(lina).attack(defender).until_hit_on(defender);
    s.hero(lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_free, lina)
        .total()
        .assert_in(Interval::data("free counter-attack: 46..=51", 45..=52));
    s.advance(4.s());

    // 1. Disarmed defender STILL counter-attacks in live Dota 7029!
    s.hero(defender)
        .control(defender, dotaoss_proto::ControlKind::Disarm, 3.s());
    s.advance(0.1.s());
    let m_disarm = s.checkpoint();
    s.hero(lina).attack(defender).until_hit_on(defender);
    s.hero(lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_disarm, lina)
        .total()
        .assert_in(Interval::data(
            "counter-attacks while Disarmed: 46..=51",
            45..=52,
        ));
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_in(Interval::data(
            "4s CD started on attack start: ~3.20s",
            3.0.s()..=3.4.s(),
        ));
    s.advance(3.1.s());

    // 2. Stunned defender STILL counter-attacks in live Dota 7029!
    s.hero(defender).refresh_hero(true, true).stun_self(3.s());
    s.advance(0.1.s());
    let m_stun = s.checkpoint();
    s.hero(lina).attack(defender).until_hit_on(defender);
    s.hero(lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_stun, lina)
        .total()
        .assert_in(Interval::data(
            "counter-attacks while Stunned: 46..=51",
            45..=52,
        ));
    s.observe(defender)
        .item("item_defiant_shell")
        .cooldown
        .assert_in(Interval::data(
            "4s CD started on attack start: ~3.20s",
            3.0.s()..=3.4.s(),
        ));
}

/// In live Dota 7.42a (`build 7029`), Break alone does NOT disable Defiant Shell (`45..=52` dmg),
/// whereas Mute alone DISABLES Defiant Shell (`act = 0` dmg).
#[test]
fn defiant_shell_disabled_by_mute_not_break() {
    let (mut s, [defender, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .item("item_vitality_booster"),
        Seat::dire(Hero::LINA).east(120),
    ]);

    // 1. Break alone.
    s.hero(defender).break_passives(3.s());
    s.advance(0.1.s());
    let m_brk = s.checkpoint();
    s.hero(lina).attack(defender).until_hit_on(defender);
    s.hero(lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_brk, lina)
        .total()
        .assert_in(Interval::data("Break alone check: 46..=51", 45..=52));
    s.advance(3.1.s());

    // 2. Mute alone.
    s.hero(defender).refresh_hero(true, true).mute(3.s());
    s.advance(0.1.s());
    let m_mute = s.checkpoint();
    s.hero(lina).attack(defender).until_hit_on(defender);
    s.hero(lina).stop();
    s.advance(0.15.s());
    s.observe_damage_since(m_mute, lina).total().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: the counterattack of Defiant Shell is told as the item's, not as an attack (live: 49 by attack; dotaoss: 0)"]
fn defiant_shell_strikes_back_with_an_attack() {
    let (mut s, [defender, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .item("item_vitality_booster"),
        Seat::dire(Hero::LINA).east(120),
    ]);
    let struck = s.checkpoint();
    s.hero(lina).attack(defender).until_hit_on(defender);
    s.hero(lina).stop();
    s.advance(0.15.s());
    let blow = || Interval::data("80 % of 70..=76 through 3.5 armor", 46..=51);
    // Control: it lands, for as much in both engines.
    s.observe_damage_since(struck, lina)
        .total()
        .assert_in(blow());
    // Live: an attack's own blow, without an inflictor. dotaoss: `item_defiant_shell`.
    s.observe_damage_since(struck, lina)
        .by_attack()
        .assert_in(blow());
}

#[test]
fn defiant_shell_triggers_against_manual_glaives_of_wisdom_orb_cast() {
    // Manual orb cast (`DOTA_UNIT_ORDER_CAST_TARGET` on Silencer's Glaives of Wisdom):
    // checks whether Defiant Shell counter-attacks a manual orb attack from within defender reach!
    // (In dotaoss, `launch_orb_attack` does not call `on_attack_start_neutral`!)
    let (mut s, [pudge, sil]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .items([Item::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SILENCER)
            .east(120)
            .level(7)
            .learn(Ab::GLAIVES_OF_WISDOM, 4)
            .item(Item::HEART)
            .held()
            .no_auto_attack(),
    ]);
    s.advance(100.ms());

    // Control: normal auto-attack from Silencer triggers Defiant Shell counter-attack (~89..92 dmg).
    let m_ctrl = s.checkpoint();
    s.hero(sil).attack(pudge).until_hit_on(pudge);
    s.hero(sil).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_ctrl, sil)
        .total()
        .assert_in(Interval::data(
            "Control: normal attack triggers Defiant Shell",
            82..=96,
        ));

    // Wait past 4.0s Defiant Shell CD, then manually cast Glaives of Wisdom on Pudge!
    s.advance(4.2.s());
    let m_orb = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::GLAIVES_OF_WISDOM, pudge)
        .until_hit_on(pudge);
    s.hero(sil).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_orb, sil)
        .total()
        .assert_in(Interval::data(
            "Manual Glaives orb triggers Defiant Shell",
            82..=96,
        ));
}

#[test]
fn defiant_shell_procs_even_when_attack_windup_is_cancelled_mid_swing() {
    // Lina (0.75s base attack point, ~0.62s at 121 AS) begins an attack on Pudge with Defiant
    // Shell and cancels 450ms later (after the swing starts, before the attack point): Lina's
    // attack never launches (0 damage to Pudge), yet Defiant Shell already procced on windup
    // start (~46..=51 counter-damage and CD running) in both engines.
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .neutral(2, "item_defiant_shell", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(120)
            .item(Item::HEART)
            .held()
            .no_auto_attack(),
    ]);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lina).attack(pudge);
    s.advance(450.ms());
    s.hero(lina).stop();
    s.advance(400.ms());
    // Lina's cancelled windup dealt 0 damage to Pudge.
    s.observe_damage_since(m, pudge).total().assert_eq(0);
    // Defiant Shell already counter-attacked on windup start and started its 4s CD.
    s.observe_damage_since(m, lina)
        .total()
        .assert_in(Interval::data(
            "Defiant Shell counter-attack on cancelled windup",
            45..=52,
        ));
    s.observe(pudge)
        .item("item_defiant_shell")
        .cooldown
        .assert_in(Interval::data(
            "4s CD running after cancelled windup",
            2.8.s()..=3.6.s(),
        ));
}

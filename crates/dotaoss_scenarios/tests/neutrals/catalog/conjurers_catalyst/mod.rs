//! Comprehensive parity tests for Conjurer's Catalyst (`item_conjurers_catalyst`, Tier 4 neutral).
//!
//! Verified against live Dota 7.42a (`build 7029`): passive `6s` per-target spell-damage
//! accumulator (`150` damage threshold, no pooling across enemies), `300u` blast AoE
//! (`affected_by_aoe_increase = 1`), `80` hero / `20` creep magical damage (`apply_curio_bonus = 1`)
//! dealing damage ONLY to nearby enemies (excluding the overheated target itself), `0.1s` internal
//! CD, Spell Amp scaling, BKB behavior, Break/Mute persistence, creep-tier blasts from an
//! overloaded lane creep, and Tier 4 Madstone crafting.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Conjurer's Catalyst does NOT pool spell damage across distinct enemies (`2 × 91 = 182 >= 150`
/// split across two foes -> `0` blasts), resets accumulated damage after `6s`, and on a `400`-base
/// Dagon hit (`292` post-MR on Pudge `27%` MR) blasts nearby enemies within `300u` (`foe2` at
/// `250u`) while excluding both the overheated target (`foe1`) and enemies outside `300u` (`foe3`
/// at `350u`).
#[test]
fn conjurers_catalyst_threshold_no_pooling_window_decay_and_aoe_exclusion() {
    let (mut s, [zeus, foe1, foe2, foe3]) = arena_passive([
        Seat::rad(Hero::ZEUS)
            .learn(Ab::LIGHTNING_BOLT, 1)
            .item("item_dagon")
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(Hero::PUDGE).east(250).item("item_heart"),
        Seat::dire(Hero::PUDGE).east(500).item("item_heart"), // 250u from foe1 (< 300u)
        Seat::dire(Hero::PUDGE).east(600).item("item_heart"), // 350u from foe1 (> 300u)
    ]);

    // 1. No cross-target pooling: Lightning Bolt L1 (125 magic -> ~91 post-MR) on foe1 then foe2
    //    (each < 150 individually, sum > 150) -> 0 Catalyst damage on all enemies.
    let m_pool = s.checkpoint();
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, foe1).until_cast();
    s.advance(0.2.s());
    s.hero(zeus).refresh_hero(true, true);
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, foe2).until_cast();
    s.advance(0.3.s());
    s.observe_damage_since(m_pool, foe1)
        .by_item("item_conjurers_catalyst")
        .assert_eq(0);
    s.observe_damage_since(m_pool, foe2)
        .by_item("item_conjurers_catalyst")
        .assert_eq(0);
    s.observe_damage_since(m_pool, foe3)
        .by_item("item_conjurers_catalyst")
        .assert_eq(0);

    // 2. 6s accumulator window expires: wait 6.5s and cast Lightning Bolt L1 on foe1 again
    //    (91 alone < 150) -> still 0 Catalyst damage.
    s.advance(6.5.s());
    s.hero(zeus).refresh_hero(true, true);
    let m_decay = s.checkpoint();
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, foe1).until_cast();
    s.advance(0.3.s());
    s.observe_damage_since(m_decay, foe2)
        .by_item("item_conjurers_catalyst")
        .assert_eq(0);

    // 3. Second Bolt on foe1 within 6s crosses 150 (91 + 91 = 182 -> 1 blast = 80 * 0.73 = 58.4):
    //    hits foe2 (250u) for 58..=59, excludes foe1 (0) and foe3 (350u, 0).
    s.hero(zeus).refresh_hero(true, true);
    let m_proc = s.checkpoint();
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, foe1).until_cast();
    s.advance(0.3.s());
    s.observe_damage_since(m_proc, foe1)
        .by_item("item_conjurers_catalyst")
        .assert_eq(0);
    s.observe_damage_since(m_proc, foe2)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "1 Catalyst blast: 80 * 0.73 = 58.4",
            58..=59,
        ));
    s.observe_damage_since(m_proc, foe3)
        .by_item("item_conjurers_catalyst")
        .assert_eq(0);
}

/// Chasm Stone (`+40` AoE -> `340u`) widens Conjurer's Catalyst blast AoE (`300 -> 340u`) to hit
/// a nearby enemy at `325u`, Kaya (`+6%` spell amp) scales blast damage (`80 * 1.06 * 0.73 = 62`),
/// BKB nearby enemy takes BKB-reduced magic damage (`80 * 1.06 * 0.73 * 0.40 = 25`), and Break +
/// Mute do NOT disable the passive.
#[test]
fn conjurers_catalyst_aoe_widening_spell_amp_bkb_and_break_mute() {
    let (mut s, [lina, foe1, foe_far, foe_bkb]) = arena_passive([
        Seat::rad(Hero::LINA)
            .items(["item_dagon", "item_chasm_stone", "item_kaya"])
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(Hero::PUDGE)
            .east(250)
            .items(["item_heart", "item_heart"]),
        Seat::dire(Hero::PUDGE).east(575).item("item_heart"), // 325u from foe1 (> 300u, < 340u)
        Seat::dire(Hero::PUDGE)
            .east(450) // 200u from foe1
            .items(["item_black_king_bar", "item_heart"]),
    ]);

    // foe_bkb pops BKB; lina is Broken + Muted (Wait: Mute blocks Dagon, so use Lina's LSA/Laguna!).
    // Give Lina Laguna Blade L1 (500 magic -> 365 * 1.06 = 387 post-MR -> 2 procs! Wait: Dagon 1
    // is 400 * 1.06 * 0.73 = 309.52 -> 2 procs! Let's test Dagon first, then Break with Laguna!).
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(0.15.s());

    // Dagon 1 on foe1: 400 * 1.06 * 0.73 = 309.52 -> 2 blasts (309 / 150 = 2) ->
    // foe_far (325u, widened by Chasm Stone): 2 * 80 * 1.06 * 0.73 = 123.8 -> 122..=125!
    // foe_bkb (200u, BKB): 2 * 80 * 1.06 * 0.73 * 0.40 = 49.5 -> 48..=51!
    let m1 = s.checkpoint();
    s.hero(lina).use_item_on("item_dagon", foe1).until_cast();
    s.advance(0.3.s());
    s.observe_damage_since(m1, foe1)
        .by_item("item_conjurers_catalyst")
        .assert_eq(0);
    s.observe_damage_since(m1, foe_far)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "2 widened Kaya blasts: 2 * 80 * 1.06 * 0.73 = 123.8",
            122..=126,
        ));
    s.observe_damage_since(m1, foe_bkb)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "2 BKB-piercing Kaya blasts: 2 * 24.76 = 49.5",
            48..=52,
        ));

    // Break + Mute on caster do NOT disable Conjurer's Catalyst (cast Laguna Blade L1 while Broken+Muted).
    s.hero(lina)
        .level(6)
        .learn(Ab::LAGUNA_BLADE, 1)
        .refresh_hero(true, true)
        .break_passives(3.s())
        .mute(3.s());
    s.advance(0.1.s());
    let m_bm = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe1).until_cast();
    s.advance(0.5.s());
    // Laguna Blade L1 = 360 magic -> 360 * 1.06 * 0.73 = 278.57 (+ ~9.5 leftover = 288 -> 1 blast = 62).
    s.observe_damage_since(m_bm, foe_far)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "Break+Mute persists: 1 blast = 61.9",
            61..=63,
        ));
}

/// Overloading an enemy lane creep makes creep-tier blasts: Dagon 1 (`400` on a `0%` MR creep =
/// `2 x 150` thresholds) sets off two `20`-damage blasts on the enemy hero `70u` beyond it
/// (`2 * 20 * 0.73 = 29.2 -> 29..=30`). Promoted from `legacy_non_vscript.rs` (read off the event
/// log).
#[test]
fn conjurers_catalyst_creep_overload_uses_creep_tier_blast_damage() {
    let (mut s, [lina, foe]) = arena_passive([
        Seat::rad(Hero::LINA)
            .item("item_dagon")
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(Hero::PUDGE).east(250).item("item_heart"),
    ]);
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(180));
    s.advance(0.1.s());
    let m = s.checkpoint();
    s.hero(lina).use_item_on("item_dagon", creep).until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m, foe)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "2 creep-tier blasts: 2 * 20 * 0.73 = 29.2",
            29..=30,
        ));
}

/// Overloading an enemy Manta illusion with Bane Brain Sap R2 (`160` Pure, single-target) deals
/// creep-tier (`20`) blasts to nearby enemies on live Dota 7029, whereas overloading real Pudge
/// deals hero-tier (`80`) blasts (`58..=59` dmg).
#[test]
#[ignore = "pv3 RED: Conjurer's Catalyst treats overloaded Manta illusions as full heroes \
            (80 dmg) and counts illusion damage amplification (3 blasts) instead of 1 creep-tier \
            blast (20 dmg): blast damage on nearby Sven live 15, Rust 177"]
fn conjurers_catalyst_illusion_overload_blast_damage() {
    let (mut s, [bane, pudge, sven]) = arena_passive([
        Seat::rad(Hero::BANE)
            .level(7)
            .learn(Ab::BRAIN_SAP, 2)
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(Hero::PUDGE)
            .east(480)
            .items(["item_manta", "item_heart", "item_heart"]),
        Seat::dire(Hero::SVEN).east(650).item("item_heart"),
    ]);

    // Control: overloading real Pudge (160 Pure -> 1 hero-tier blast: 80 * 0.73 = 58.4)
    // hits nearby Sven (170u away) for 58..=59 in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, pudge).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m_ctrl, sven)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "Control: real hero overload deals 1 hero-tier blast (58..=59)",
            58..=59,
        ));

    // Overloading a Manta illusion of Pudge deals 1 creep-tier blast (20 * 0.73 = 14.6 -> 15).
    s.hero(bane).refresh_hero(true, true);
    s.hero(pudge).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(pudge, 0);
    let ill1 = s.illusion(pudge, 1);
    s.hero(pudge).at(arena_east(1200)).hold();
    s.unit(ill1).at(arena_east(1300)).stop();
    s.unit(ill).at(arena_east(480)).stop();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, ill).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m, sven)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "Overloading Manta illusion deals 1 creep-tier blast (20 * 0.73 = 14.6 -> 15)",
            14..=15,
        ));
}

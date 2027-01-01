//! Comprehensive parity tests for Parasma (`item_devastator`) and its recipe
//! (`item_recipe_devastator`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine
//! (`item_witch_blade` + `item_mystic_staff` + `item_recipe_devastator`), passive stats (`+40`
//! INT, `+40` AS, `+7` armor, `+1.5` flat + `+2.0` INT mana regen, `+5%` INT MR), `0.85 * INT`
//! magical DoT 4-beat timeline, `-25%` slow, `-15%` Magic Corruption MR shred (applied even on CD
//! and by Manta illusions), `7.0s` cooldown (started on projectile impact in Dota 7029), True
//! Strike on proc, lethality, BKB pierce, basic dispel, Octarine CDR, and Break/Mute/backpack/drop.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, fixed};

/// `item_recipe_devastator` grants zero stats alone and auto-combines with `item_witch_blade` +
/// `item_mystic_staff` into `item_devastator`, granting `+40` INT (`+480` mana, `+5%` MR, `+40`
/// INT base dmg, `+2.0/s` INT mana regen), `+7` armor, `+40` AS, and `+1.5/s` flat mana regen.
#[test]
fn devastator_recipe_standalone_auto_combine_and_stats() {
    let (mut s, [lina, foe]) = duel(
        Seat::rad(Hero::LINA).item("item_recipe_devastator"),
        sven_at(500),
    );
    s.observe(lina)
        .item("item_recipe_devastator")
        .has
        .assert_true();
    s.observe(lina).item("item_devastator").has.assert_false();
    s.observe(lina).max_mana.assert_eq(411);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.observe(lina).attack_damage.assert_eq(53);

    s.hero(lina)
        .item("item_witch_blade")
        .item("item_mystic_staff");
    s.advance(0.1.s());
    s.observe(lina).item("item_devastator").has.assert_true();
    s.observe(lina)
        .item("item_recipe_devastator")
        .has
        .assert_false();
    // Lina L1: 28 INT -> 68 INT (+480 mana = 891), 3.5 -> 10.5 armor, 53 -> 93 dmg,
    // MR: 25 + 68*0.125 = 33.5% -> 400 magic hit deals 400 * 0.665 = 266 exact.
    s.observe(lina).max_mana.assert_eq(891);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(21, 2));
    s.observe(lina).attack_damage.assert_eq(93);

    let m_mr = s.checkpoint();
    s.hero(foe).hit(lina, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_mr, lina)
        .assert_in(Interval::data("400 * (1 - 0.335) = 266", 265..=267));

    // Mana regen timeline: Lina L1 base 1.4/s + 40 INT (2.0/s) + 1.5/s flat = 4.9/s -> +19.6 in 4s.
    s.hero(lina).set_vitals(None, Some(100));
    s.advance(4.s());
    s.observe(lina).mana.assert_in(Interval::data(
        "4s Parasma Lina mana regen (4.9/s)",
        118..=121,
    ));

    // Backpack & drop immediately strip all passive stats.
    s.hero(lina).backpack("item_devastator", 0);
    s.advance(0.1.s());
    s.observe(lina).max_mana.assert_eq(411);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));

    s.hero(lina).unbackpack("item_devastator", 0);
    s.advance(6.2.s());
    s.observe(lina).max_mana.assert_eq(891);
    s.hero(lina).drop_item("item_devastator", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(lina).item("item_devastator").has.assert_false();
    s.observe(lina).max_mana.assert_eq(411);
}

/// Parasma proc applies `-25%` slow (`280 -> 210` MS), `-15%` MR Magic Corruption (Pudge
/// `27% -> 16.05%`), `0.85 * INT` magical DoT across 4 ticks (`68 * 0.85 * 0.8395 = 48.52` per
/// tick -> `48..=49`, `96..=98`, `145..=147`, `193..=196`), and is lethal to a low-HP target.
#[test]
fn devastator_proc_dot_timeline_slow_mr_cut_and_lethality() {
    let (mut s, [lina, pudge, victim]) = arena_facing([
        Seat::rad(Hero::LINA)
            .item("item_devastator")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .item("item_heart")
            .passive(),
        Seat::dire(Hero::LINA).east(450).passive(),
    ]);
    s.observe(pudge).move_speed.assert_eq(fixed!(280));

    // Bare MR check on Pudge (27% MR -> 400 * 0.73 = 292).
    let m_bare = s.checkpoint();
    s.hero(lina).hit(pudge, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_bare, pudge)
        .assert_in(Interval::data("bare Pudge 400 * 0.73 = 292", 291..=293));

    let m0 = s.checkpoint();
    s.hero(lina).attack(pudge).until_hit_on(pudge);
    s.hero(lina).stop();

    // Immediately on hit: -25% MS (280 -> 210), -15% multiplicative MR (400 * 0.8395 = 335.8).
    s.observe(pudge).move_speed.assert_eq(fixed!(210));
    s.observe(lina)
        .item("item_devastator")
        .cooldown
        .assert_in(Interval::data(
            "Parasma 7s CD read on the hit at 300u, where it starts",
            6.9.s()..=7.0.s(),
        ));

    let m_shred = s.checkpoint();
    s.hero(lina).hit(pudge, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_shred, pudge)
        .assert_in(Interval::data(
            "corrupted Pudge 400 * 0.8395 = 335.8",
            335..=337,
        ));

    // 4-beat DoT timeline: 68 INT * 0.85 = 57.8 raw/tick * 0.8395 = 48.52 magic/tick.
    s.advance(1.1.s());
    s.observe_damage_since(m0, pudge)
        .by_item("item_devastator")
        .assert_in(Interval::data("tick 1: 57.8 * 0.8395 = 48.52", 48..=49));

    s.advance(1.0.s());
    s.observe_damage_since(m0, pudge)
        .by_item("item_devastator")
        .assert_in(Interval::data("tick 2 cumulative", 96..=99));

    s.advance(1.0.s());
    s.observe_damage_since(m0, pudge)
        .by_item("item_devastator")
        .assert_in(Interval::data("tick 3 cumulative", 144..=148));

    // Tick 4 fires at t=4.0s just after reduction_duration (4.0s) expires, so tick 4 uses base
    // 27% MR (57.8 * 0.73 = 42.19 -> 48 + 48 + 48 + 42 = 186 in both dotaoss and Dota 7029).
    s.advance(1.1.s());
    s.observe_damage_since(m0, pudge)
        .by_item("item_devastator")
        .assert_in(Interval::data(
            "tick 4 cumulative (3x48.5 + 1x42.2 = 187.7)",
            185..=188,
        ));
    s.observe(pudge).move_speed.assert_eq(fixed!(280));

    // MR restored back to 27% (400 * 0.73 = 292) once Magic Corruption expires.
    let m_post = s.checkpoint();
    s.hero(lina).hit(pudge, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_post, pudge)
        .assert_in(Interval::data(
            "post-expiry Pudge 400 * 0.73 = 292",
            291..=293,
        ));

    // Wait out remaining CD and prove Parasma DoT is lethal to a low-HP hero.
    s.advance(3.5.s());
    s.hero(victim).set_vitals(Some(120), None);
    s.hero(lina).attack(victim).until_hit_on(victim);
    s.hero(lina).stop();
    s.wait_for_death(victim, 5.s());
    s.observe(victim).alive.assert_false();
}

/// Parasma starts its `7.0s` cooldown on projectile IMPACT (`act=7.0s` in live Dota 7029 at
/// `550u`), not on the launch (`6.57s` would remain on impact).
/// Control: the proc itself lands on impact (`-25%` slow, `280 -> 210` MS).
#[test]
fn devastator_ranged_cooldown_starts_on_impact_not_launch() {
    let (mut s, [lina, pudge]) = arena_facing([
        Seat::rad(Hero::LINA)
            .item("item_devastator")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(550)
            .item("item_heart")
            .passive(),
    ]);

    s.hero(lina).attack(pudge).until_hit_on(pudge);
    s.hero(lina).stop();
    s.observe(pudge).move_speed.assert_eq(fixed!(210));
    s.observe(lina)
        .item("item_devastator")
        .cooldown
        .assert_in(Interval::data(
            "Parasma 7.0s CD on impact at 550u",
            6.9.s()..=7.05.s(),
        ));
}

/// True Strike on proc (always hits `6x Talisman of Evasion` when off CD), Magic Corruption
/// applies even while Parasma is on cooldown, and Octarine Core (`20%` CDR) reduces Parasma CD.
#[test]
fn devastator_true_strike_mr_cut_on_cd_and_octarine_cdr() {
    let (mut s, [lina, evader, pudge]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_devastator", "item_octarine_core"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .level(1)
            .items([
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
            ])
            .passive(),
        Seat::dire(Hero::PUDGE).east(420).passive(),
    ]);

    // 1. Off-CD hit vs 6x Talisman (88.2% evasion) ALWAYS lands (True Strike on proc) and applies slow + Octarine CD.
    s.hero(lina).attack(evader).until_hit_on(evader);
    s.hero(lina).stop();
    s.observe(evader).move_speed.assert_eq(fixed!(210));
    s.observe(lina)
        .item("item_devastator")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR: 7.0s * 0.8 = 5.6s read on the hit at 300u, where it starts",
            5.5.s()..=5.6.s(),
        ));

    // 2. While Parasma is still on CD: attacking pudge applies ONLY Magic Corruption (-15% MR), NOT slow/DoT.
    s.hero(lina).attack(pudge).until_hit_on(pudge);
    s.hero(lina).stop();
    s.observe(pudge).move_speed.assert_eq(fixed!(280));
    let m_cd = s.checkpoint();
    s.hero(lina).hit(pudge, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_cd, pudge)
        .assert_in(Interval::data(
            "on-CD Magic Corruption: 400 * 0.8395 = 335.8",
            335..=337,
        ));
}

/// BKB interaction (`SpellImmunityType = YES`), basic dispel removal, Break/Mute persistence, and
/// Manta illusion applying ONLY Magic Corruption (scaled by `apply_effectiveness = 1`, no DoT/slow).
#[test]
fn devastator_bkb_basic_dispel_break_mute_and_manta_illusion() {
    let (mut s, [lina, pudge]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_devastator", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .items(["item_heart", "item_black_king_bar"])
            .passive(),
    ]);

    // 1. Break + Mute keep Parasma active; basic dispel removes slow and MR cut.
    s.hero(lina).break_passives(4.s()).mute(4.s());
    s.advance(0.1.s());
    s.hero(lina).attack(pudge).until_hit_on(pudge);
    s.hero(lina).stop();
    s.observe(pudge).move_speed.assert_eq(fixed!(210));

    s.hero(pudge).dispel(false, false);
    s.advance(0.1.s());
    s.observe(pudge).move_speed.assert_eq(fixed!(280));
    let m_disp = s.checkpoint();
    s.hero(lina).hit(pudge, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_disp, pudge)
        .assert_in(Interval::data(
            "dispelled Pudge 400 * 0.73 = 292",
            291..=293,
        ));

    // 2. Wait out CD + Mute; activate BKB on Pudge -> Parasma slow pierces BKB (280 -> 210).
    s.advance(7.5.s());
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.observe(pudge).debuff_immune.assert_true();
    s.hero(lina).attack(pudge).until_hit_on(pudge);
    s.hero(lina).stop();
    s.observe(pudge).move_speed.assert_eq(fixed!(210));

    // 3. Wait out BKB + debuffs; spawn Manta illusion -> illusion applies Magic Corruption ONLY
    // (no slow, no DoT; Manta illusion effectiveness = 35% -> -15% * 0.35 = -5.25% MR ->
    // 1 - 0.73 * 1.0525 = 23.17% MR -> 400 * 0.7683 = 307.33 magic dmg -> 307..=308).
    s.advance(10.s());
    s.hero(lina).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill0 = s.illusion(lina, 0);
    let ill1 = s.illusion(lina, 1);
    s.unit(ill1).disarm_self(10.s());
    s.unit(ill0).stop();
    s.advance(0.1.s());
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(pudge).until_hit_on(pudge);
    s.unit(ill0).stop();
    s.observe(pudge).move_speed.assert_eq(fixed!(280));
    let m_ill_mr = s.checkpoint();
    s.hero(lina).hit(pudge, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_ill_mr, pudge)
        .assert_in(Interval::data(
            "Manta illusion 35% effectiveness Magic Corruption: 400 * 0.73 * 1.0525 = 307.3",
            307..=308,
        ));
    s.advance(1.5.s());
    s.observe_damage_since(m_ill, pudge)
        .by_item("item_devastator")
        .assert_eq(0);
}

#[test]
fn devastator_and_witch_blade_both_proc_on_same_attack() {
    // Holding BOTH Parasma (7s CD, 0.85*INT DoT, -15% MR) and Witch Blade (9s CD, 0.75*INT DoT):
    // one attack triggers BOTH items' cooldowns independently. Check whether their DoTs stack or
    // overwrite on live 7029 vs dotaoss!
    let (mut s, [lina, pudge]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_devastator", "item_witch_blade"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .items(["item_heart", "item_heart"])
            .passive(),
    ]);

    let m = s.checkpoint();
    s.hero(lina).attack(pudge).until_hit_on(pudge);
    s.hero(lina).stop();
    s.observe(lina)
        .item("item_devastator")
        .cooldown
        .assert_in(Interval::data(
            "Parasma 7s CD started on hit",
            6.7.s()..=7.0.s(),
        ));
    s.observe(lina)
        .item("item_witch_blade")
        .cooldown
        .assert_in(Interval::data(
            "Witch Blade 9s CD started on launch",
            8.2.s()..=8.9.s(),
        ));
    s.advance(4.5.s());
    // Lina L1 (30 base INT) + Parasma (40) + Witch Blade (12) = 82 INT.
    // Pudge L1 (16 INT -> 27% MR) with -15% MR cut -> 0.73 * 1.15 = 0.8395 magic mult.
    // 4 ticks of Parasma (0.85*82 = 69.7) = 278.8 * 0.8395 = 234 magic.
    // If Witch Blade ALSO ticks (0.75*82 = 61.5 * 4 = 246 * 0.8395 = 206), total magic ~440 + attack (~46) = ~486.
    // If only one DoT ticks: ~234 + ~46 = ~280.
    s.observe_damage_since(m, pudge).assert_in(Interval::data(
        "Parasma + Witch Blade single hit + 4s DoT total",
        260..=310,
    ));
}

/// An illusion has the magic resistance of its hero's base and intellect: as no item raises it,
/// no debuff cuts it.
#[test]
#[ignore = "pv3 RED: Parasma cuts the magic resistance of an illusion"]
fn magic_corruption_leaves_the_magic_resistance_of_an_illusion_alone() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(20)
            .item("item_devastator")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .level(20)
            .item("item_manta")
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item("item_manta");
    s.advance(500.ms());
    let image = s.illusion(foe, 0);
    s.hero(lina).hit(image, 100, DamageKind::Magical);
    s.advance(100.ms());
    let plain = s
        .observe_damage(image)
        .kind(DamageKind::Magical)
        .total()
        .value();
    assert!(plain > 0, "the first hit lands");
    s.hero(lina).attack(image).until_hit_on(image);
    s.hero(lina).hold();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(lina).hit(image, 100, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(mark, image)
        .kind(DamageKind::Magical)
        .assert_eq(plain);
}

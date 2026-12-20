//! Comprehensive parity tests for Crystalys (`item_lesser_crit`) and its recipe
//! (`item_recipe_lesser_crit`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine (`+32` bonus
//! damage), `30%` PRD `160%` critical strike vs flat-damage control, duplicate Crystalys &
//! Daedalus highest-crit precedence, Manta illusion crit inheritance (on base damage only),
//! Break/Mute/backpack/drop lifecycle, and missed-attack non-crit.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// `item_recipe_lesser_crit` grants zero stats alone and auto-combines with `item_claymore` +
/// `item_blades_of_attack` into `item_lesser_crit` (`+32` bonus damage, removed on backpack/drop).
#[test]
fn lesser_crit_recipe_standalone_auto_combine_and_bonus_damage() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_lesser_crit"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_recipe_lesser_crit")
        .has
        .assert_true();
    s.observe(pudge).item("item_lesser_crit").has.assert_false();
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge)
        .item("item_claymore")
        .item("item_blades_of_attack");
    s.advance(0.1.s());
    s.observe(pudge).item("item_lesser_crit").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_lesser_crit")
        .has
        .assert_false();
    s.observe(pudge).attack_damage.assert_eq(105);

    s.hero(pudge).backpack("item_lesser_crit", 0);
    s.advance(0.1.s());
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge).unbackpack("item_lesser_crit", 0);
    s.advance(6.2.s());
    s.observe(pudge).attack_damage.assert_eq(105);
    s.hero(pudge).drop_item("item_lesser_crit", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_lesser_crit").has.assert_false();
    s.observe(pudge).attack_damage.assert_eq(73);
}

/// Crystalys (`+32` dmg, `30%` PRD `160%` crit -> `+18%` expected DPS) decisively out-damages an
/// equivalent flat `+33` damage control (`Mithril Hammer +24` + `Blades of Attack +9`), and adding
/// Daedalus (`225%`) to the same Pudge increases crit DPS further. Five heroes only: live gives a
/// sixth a low entity index that thinks before the oracle (`think_order_ok = false`).
#[test]
fn lesser_crit_dps_vs_flat_control_and_daedalus_precedence() {
    let (mut s, [ctrl, crit, tgt_ctrl, tgt_crit, tgt_daed]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .level(20)
            .items([
                "item_mithril_hammer",
                "item_blades_of_attack",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .east(200)
            .level(20)
            .items([
                "item_lesser_crit",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(-160)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(340)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(840)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"])
            .passive(),
    ]);

    let m0 = s.checkpoint();
    s.hero(ctrl).attack(tgt_ctrl);
    s.hero(crit).attack(tgt_crit);
    s.advance(10.s());
    s.hero(ctrl).stop();
    s.hero(crit).stop();

    // Pudge L20 + 3x Hyperstone (~18 hits in 10s vs L25 Lina 13.5 armor, factor 100/181):
    // Control (+33 flat): ~1780..=1800; Crystalys (+32 + 30%x160% crit): ~2080..=2300;
    // Crystalys + Daedalus: ~3800..=5000.
    s.observe_damage_since(m0, tgt_ctrl)
        .by_attack()
        .assert_in(Interval::data(
            "L20 Pudge +33 flat control over 10s",
            1680..=1900,
        ));
    s.observe_damage_since(m0, tgt_crit)
        .by_attack()
        .assert_in(Interval::data(
            "L20 Pudge Crystalys (30%x160%) over 10s",
            1950..=2500,
        ));

    s.hero(crit).item("item_greater_crit").at(arena_east(700));
    s.advance(0.1.s());
    let m1 = s.checkpoint();
    s.hero(crit).attack(tgt_daed);
    s.advance(10.s());
    s.hero(crit).stop();
    s.observe_damage_since(m1, tgt_daed)
        .by_attack()
        .assert_in(Interval::data(
            "L20 Pudge Crystalys+Daedalus over 10s",
            3500..=5200,
        ));
}

/// Manta illusions inherit Crystalys's `30% × 160%` critical strike on their base damage (without
/// inheriting the `+32` bonus damage).
#[test]
fn lesser_crit_manta_illusion_inherits_crit() {
    let (mut s, [bare, crit, tgt_bare, tgt_crit]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .level(30)
            .items([
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .east(300)
            .level(30)
            .items([
                "item_lesser_crit",
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(-160)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(440)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive(),
    ]);

    s.hero(bare).use_item("item_manta").until_completed();
    s.hero(crit).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let b0 = s.illusion(bare, 0);
    let b1 = s.illusion(bare, 1);
    let c0 = s.illusion(crit, 0);
    let c1 = s.illusion(crit, 1);
    s.hero(bare).at(arena_east(1150)).hold();
    s.hero(crit).at(arena_east(1350)).hold();
    s.unit(b1).at(arena_east(-40)).stop();
    s.unit(b0).at(arena_east(-280)).stop();
    s.unit(c1).at(arena_east(560)).stop();
    s.unit(c0).at(arena_east(320)).stop();
    s.advance(0.1.s());

    let m0 = s.checkpoint();
    s.unit(b0).attack(tgt_bare);
    s.unit(b1).attack(tgt_bare);
    s.unit(c0).attack(tgt_crit);
    s.unit(c1).attack(tgt_crit);
    s.advance(10.s());
    s.unit(b0).stop();
    s.unit(b1).stop();
    s.unit(c0).stop();
    s.unit(c1).stop();

    // Bare L30 Pudge melee Manta illusions (2x illusions, 33% outgoing dmg, no crit) vs Crystalys (+18% crit).
    s.observe_damage_since(m0, tgt_bare)
        .by_attack()
        .assert_in(Interval::data(
            "2x bare L30 Pudge illusions over 10s",
            1300..=1560,
        ));
    s.observe_damage_since(m0, tgt_crit)
        .by_attack()
        .assert_in(Interval::data(
            "2x Crystalys L30 Pudge illusions (+18% crit)",
            1600..=2150,
        ));
}

/// Break and Mute keep Crystalys stats and crit active, while 100% blind (Tinker Laser) causes
/// zero damage (missed attacks cannot crit).
#[test]
fn lesser_crit_break_mute_and_blind_miss() {
    let (mut s, [att, tinker, tgt]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .level(20)
            .items([
                "item_lesser_crit",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::TINKER)
            .east(350)
            .level(1)
            .learn(Ab::LASER, 1)
            .passive(),
        Seat::dire(Hero::LINA)
            .east(140)
            .level(25)
            .items(["item_heart", "item_heart"])
            .passive(),
    ]);

    // 1. 100% blind: 0 attack damage during 2s of attacks.
    s.hero(tinker).cast_on(Ab::LASER, att).until_cast();
    s.advance(0.1.s());
    let m_blind = s.checkpoint();
    s.hero(att).attack(tgt);
    s.advance(2.s());
    s.hero(att).stop();
    s.observe_damage_since(m_blind, tgt)
        .by_attack()
        .assert_eq(0);

    // 2. Wait out blind, apply Break + Mute -> +32 dmg & crit remain fully active.
    s.advance(1.5.s());
    s.hero(att).break_passives(12.s()).mute(12.s());
    s.advance(0.1.s());
    s.observe(att).broken.assert_true();
    s.observe(att).muted.assert_true();
    let m_bm = s.checkpoint();
    s.hero(att).attack(tgt);
    s.advance(10.s());
    s.hero(att).stop();
    s.observe_damage_since(m_bm, tgt)
        .by_attack()
        .assert_in(Interval::data(
            "Crystalys under Break+Mute over 10s",
            1950..=2500,
        ));
}

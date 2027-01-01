//! Comprehensive parity scenarios for Meteor Hammer (`item_meteor_hammer` +
//! `item_recipe_meteor_hammer`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 2750 (`item_kaya` 2000 + `item_crown` 450 + `item_recipe_meteor_hammer` 300).
//! Carried: `+6` STR, `+6` AGI, `+22` INT, `+6%` spell amp (Kaya family non-stacking),
//! `+20%` mana regen amp (Kaya family non-stacking).
//! Active (`POINT | AOE | CHANNELLED`, `600` range, `75` mana, `24 s` CD, `2.0 s` channel + `0.5 s`
//! land time, `400` radius `affected_by_aoe_increase = 1`): `150` magic impact + `0.75 s` stun +
//! `60` magic DPS for `6 s` + `-15%` MS slow (`75%` damage to buildings).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn meteor_hammer_recipe_combine_stats_kaya_non_stacking_and_backpack() {
    // L1 Lion (max_hp 560; with Meteor Hammer +6 STR -> 680; zero combat innate).
    // Dagon 1 = 400 magic dmg vs Tidehunter (27.5% MR -> 0.725):
    // - With Meteor Hammer (+6% spell amp): 400 * 1.06 * 0.725 = 307.4.
    // - With Meteor Hammer + Kaya (+10% spell amp, Kaya family non-stacking max): 400 * 1.10 * 0.725 = 319.0
    //   (NOT 16% = 336.4!).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_dagon"),
        Seat::dire(HeroId::TIDEHUNTER).east(300).item("item_heart"),
    ])
    .passive()
    .build();

    // L1 Lion (560) + Dagon 1 (+16 all stats -> +320 HP) = 880 max_hp; + Meteor Hammer (+6 STR) = 1000.
    s.observe(lion).max_hp.assert_eq(880);
    s.hero(lion).item("item_recipe_meteor_hammer");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_meteor_hammer")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(880);

    s.hero(lion).item("item_kaya").item("item_crown");
    s.advance(200.ms());
    s.observe(lion).item("item_meteor_hammer").has.assert_true();
    s.observe(lion)
        .item("item_recipe_meteor_hammer")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(1000);

    // Spell amp (+6%): Dagon 1 (400 * 1.06 * 0.725 = 307.4).
    let m1 = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m1, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data("400 * 1.06 * 0.725 = 307.4", 304..=311));

    // Kaya family non-stacking: adding Kaya and Sange (+10% spell amp) takes max 10%
    // (400 * 1.10 * 0.725 = 319.0), NOT 16% (336.4)!
    s.hero(lion)
        .item("item_kaya_and_sange")
        .refresh_hero(true, true);
    s.hero(foe).set_vitals(Some(1400), None);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m2, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Kaya and Sange 10% overrides Meteor 6% (non-stacking -> 319)",
            315..=323,
        ));

    // Drop Kaya and Sange, backpack Meteor Hammer -> loses +120 HP (1000 -> 880); unbackpack restores after 6 s mute.
    s.hero(lion)
        .drop_item("item_kaya_and_sange", arena_east(-40));
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(1000);
    s.hero(lion).backpack("item_meteor_hammer", 0);
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(880);
    s.hero(lion).unbackpack("item_meteor_hammer", 1);
    s.advance(6.5.s());
    s.observe(lion).max_hp.assert_eq(1000);
}

#[test]
fn meteor_hammer_channel_interrupt_impact_stun_burn_slow_aoe_and_mute() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_meteor_hammer", "item_shivas_guard"]),
        Seat::dire(HeroId::TIDEHUNTER).east(430).item("item_heart"),
    ])
    .passive()
    .build();

    // 1) Interrupted channel at 1.0 s (before 2.0 s finishes): 0 damage, 24 s CD spent!
    let m_int = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_meteor_hammer", arena_east(300));
    s.advance(1.0.s());
    s.hero(foe).stun(lion, 0.5.s());
    s.advance(1.5.s());
    s.observe_damage_since(m_int, foe)
        .by_item("item_meteor_hammer")
        .assert_eq(0);
    s.observe(lion)
        .item("item_meteor_hammer")
        .cooldown
        .assert_in(Interval::data(
            "CD spent on interrupted channel (~21.5 s)",
            20.5.s()..=23.0.s(),
        ));

    // 2) Full 2.0 s channel + 0.5 s land time at ARENA_WEST with Shiva's (+60 AoE -> 460 radius):
    //    hits Tidehunter at 430 u (> 400 bare radius, inside 460)!
    //    Impact = 150 * 1.06 * 0.725 = 115, stun 0.75 s, burn = 60 * 1.06 * 0.725 = 46/tick * 6 = 276,
    //    -15% MS slow (300 * 0.85 = 255).
    s.hero(lion)
        .refresh_hero(true, true)
        .control(Target::None, ControlKind::Silence, 4.s())
        .break_passives(4.s());
    let m_hit = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_meteor_hammer", arena_east(0));
    s.advance(2.6.s());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).move_speed.assert_eq(fx(255));
    // Stun (0.75 s) ends by +0.9 s after land; 3 mid-beat damage reads across 6 s burn!
    s.advance(1.0.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_hit, foe)
        .by_item("item_meteor_hammer")
        .assert_in(Interval::data(
            "impact + 1-2 burn ticks (~161..=207)",
            150..=220,
        ));
    s.advance(2.0.s());
    s.observe_damage_since(m_hit, foe)
        .by_item("item_meteor_hammer")
        .assert_in(Interval::data(
            "impact + 3-4 burn ticks (~253..=299)",
            240..=315,
        ));
    s.advance(3.5.s());
    s.observe(foe).move_speed.assert_eq(fx(300));
    s.observe_damage_since(m_hit, foe)
        .by_item("item_meteor_hammer")
        .assert_in(Interval::data(
            "full impact (115) + 6 burn ticks (276) = ~391",
            375..=408,
        ));

    // Mute blocks Meteor Hammer (put rejected check last).
    s.hero(lion).refresh_hero(true, true).mute(3.s());
    s.hero(lion)
        .try_use_item_on("item_meteor_hammer", arena_east(200))
        .expect_any_rejected();
}

#[test]
fn meteor_hammer_channel_interrupted_by_crimson_guard_cast() {
    // Unlike a TP Scroll channel (which holds the order until it lands), an IMMEDIATE Crimson
    // Guard ordered mid-Meteor casts at once and ends the channel: no meteor, no stun.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_meteor_hammer", "item_crimson_guard"]),
        Seat::dire(HeroId::TIDEHUNTER).east(300).item("item_heart"),
    ])
    .passive()
    .build();

    // Control channel: the meteor lands after 2.0 s + 0.5 s and stuns.
    s.hero(lion)
        .use_item_on("item_meteor_hammer", arena_east(300));
    s.advance(2.6.s());
    s.observe(foe).stunned.assert_true();
    s.advance(7.0.s());
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_meteor_hammer", arena_east(300));
    s.advance(1.0.s());
    s.hero(lion).use_item("item_crimson_guard");
    s.advance(200.ms());
    s.observe(lion)
        .item("item_crimson_guard")
        .cooldown
        .assert_in(Interval::data(
            "40 s Guard CD started at the order tick, read 0.2 s later",
            39.75.s()..=39.85.s(),
        ));
    s.advance(1.4.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m, foe)
        .by_item("item_meteor_hammer")
        .assert_eq(0);
    s.observe(lion)
        .item("item_crimson_guard")
        .cooldown
        .assert_in(Interval::data(
            "40 s Guard CD started at the order tick, read 1.6 s later",
            38.35.s()..=38.45.s(),
        ));
    s.observe(lion)
        .has_effect(dotaoss_proto::EffectId::CRIMSON_GUARD_EXTRA)
        .assert_true();
}

#[test]
fn meteor_hammer_deals_reduced_impact_and_burn_through_bkb_without_stunning() {
    // Against a Debuff-Immune (BKB) enemy: Meteor Hammer does NOT stun, while impact and burn
    // magical damage still land reduced by BKB's +60% MR.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_meteor_hammer"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(10)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_meteor_hammer", arena_east(300));
    s.advance(2.6.s());
    s.observe(foe).stunned.assert_false();
    // 150 * 1.06 * (1 - 0.7088) ~= 46..48 impact damage.
    s.observe_damage_since(m, foe)
        .by_item("item_meteor_hammer")
        .assert_in(Interval::data(
            "BKB Meteor Hammer impact through 60% BKB MR",
            42..=52,
        ));
    // 2.0s later (still inside BKB): 2 burn ticks of ~18.5 each -> total ~83..85.
    s.advance(2.0.s());
    s.observe_damage_since(m, foe)
        .by_item("item_meteor_hammer")
        .assert_in(Interval::data(
            "BKB Meteor Hammer impact + 2 burn ticks through BKB",
            78..=92,
        ));
}

/// A Meteor Hammer fells no trees.
#[test]
#[ignore = "pv3 RED: a Meteor Hammer fells the trees it falls on (live leaves them)"]
fn meteor_hammer_leaves_the_trees_standing() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(20)
            .item(ItemId::METEOR_HAMMER),
        Seat::dire(HeroId::AXE).east(600).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.plant_tree(lion, arena_east(500));
    s.advance(100.ms());
    assert_eq!(s.view_of(lion).planted_trees.len(), 1);
    let mark = s.checkpoint();
    s.hero(lion)
        .use_item_on(ItemId::METEOR_HAMMER, arena_east(500));
    s.advance(4.s());
    // Control: the meteor has come down.
    s.observe_damage_since(mark, axe).total().assert_gt(0);
    assert_eq!(s.view_of(lion).planted_trees.len(), 1);
}

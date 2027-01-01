//! Base stats, level 1–30 growth, and Encore innate (+ Shard) tests for Largo (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use super::{fx, largo_passive_vs};

#[test]
fn largo_base_stats_level_1_and_per_level_growth() {
    // Build 7029: STR primary, STR 24 (+3.6), AGI 14 (+1.3), INT 21 (+2.6),
    // base armor 2, base damage 37..=43 (avg 40 + 24 = 64), MS 290.
    // L1: HP = 200 + 24*20 = 680, Mana = 75 + 21*12 = 327, Armor = 2 + 14/6 = 4.3333 (13/3).
    let (mut s, [l, _]) = largo_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(l).max_hp.assert_eq(680);
    s.observe(l).max_mana.assert_eq(327);
    s.observe(l)
        .armor
        .assert_ratio(13, 3, "L1 Largo armor 2 + 14/6");
    s.observe(l).attack_damage.assert_eq(64);
    s.observe(l).move_speed.assert_eq(fx(290));

    // L6 (+5): STR 42 (dmg 82, HP 1040), INT 34 (483 Mana).
    s.hero(l).level(6);
    s.advance(100.ms());
    s.observe(l).max_hp.assert_eq(1040);
    s.observe(l).max_mana.assert_eq(483);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 41.9999962 and loses the
    // point (live 81). The exact decimal is whole: 82.
    s.observe(l).attack_damage.assert_eq(82);

    // L10 (+9): STR 56.4 -> 56 (1320 HP, avg 96), INT 44.4 -> 44 (603 Mana).
    s.hero(l).level(10);
    s.advance(100.ms());
    s.observe(l).max_hp.assert_eq(1320);
    s.observe(l).max_mana.assert_eq(603);
    s.observe(l).attack_damage.assert_eq(96);

    // L20 (+19): STR 92.4 -> 92 (2040 HP, avg 132), INT 70.4 -> 70 (915 Mana).
    s.hero(l).level(20);
    s.advance(100.ms());
    s.observe(l).max_hp.assert_eq(2040);
    s.observe(l).max_mana.assert_eq(915);
    s.observe(l).attack_damage.assert_eq(132);

    // L30 (+29): STR 128.4 -> 128 (2760 HP, avg 168), INT 96.4 -> 96 (1227 Mana).
    s.hero(l).level(30);
    s.advance(100.ms());
    s.observe(l).max_hp.assert_eq(2760);
    s.observe(l).max_mana.assert_eq(1227);
    s.observe(l).attack_damage.assert_eq(168);
}

#[test]
fn largo_encore_innate_reports_level_1_at_spawn() {
    let (mut s, [l, _]) = largo_passive_vs(HeroId::LION, 600, 1, &[]);
    s.advance(100.ms());
    s.observe(l).ability(Ab::CATCHY_LICK).level.assert_eq(0);
    s.observe(l).ability(Ab::ENCORE).level.assert_eq(1);
}

#[test]
fn encore_innate_amplifies_friendly_buff_duration_and_respects_break() {
    // Encore: +15% + 1%/lvl buff duration amplification!
    // Lotus Orb base active duration in 7.42a is 5.0s:
    // - Normal L10 Largo (+25%): 5.0 * 1.25 = 6.25s (active at 5.6s, gone by 6.6s)!
    // - Under Break (0%): bare 5.0s (active at 4.5s, gone by 5.4s)!
    let (mut s, [largo, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(10).item(ItemId::LOTUS_ORB),
        Seat::rad(HeroId::LION).east(150),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // 1. Normal L10 Largo: Lotus Orb on ally lasts 6.25s.
    s.hero(largo)
        .use_item_on(ItemId::LOTUS_ORB, ally)
        .until_effect(ally, Ef::LOTUS_ORB_ACTIVE);
    s.advance(5.6.s());
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();
    s.advance(1.0.s()); // 6.6s
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_false();

    // 2. Under Break: Lotus Orb lasts bare 5.0s (active at 4.5s, gone by 5.4s)!
    s.hero(largo).refresh();
    s.apply_silver_edge_break(largo);
    s.observe(largo).broken.assert_true();
    s.hero(largo)
        .use_item_on(ItemId::LOTUS_ORB, ally)
        .until_effect(ally, Ef::LOTUS_ORB_ACTIVE);
    s.advance(4.5.s());
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();
    s.advance(900.ms()); // 5.4s
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_false();
}

#[test]
fn encore_shard_repeats_croak_lotus_linkens_and_respects_break() {
    // Shard Encore repeats targeted friendly buffs:
    // - cast on ally -> repeats onto Largo (Croak of Genius, Lotus Orb, Linken's Sphere)
    // - self-cast -> repeats onto nearest allied hero (not far ally)!
    // - Under Break -> Shard repeat is disabled!
    let (mut s, [largo, near, far, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(10)
            .learn(Ab::CROAK_OF_GENIUS, 1)
            .shard()
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::LINKENS_SPHERE),
        Seat::rad(HeroId::LION).east(140),
        Seat::rad(HeroId::SVEN).east(340),
        Seat::dire(HeroId::LION)
            .offset(500, -80)
            .level(10)
            .learn(Ab::HEX, 4),
        Seat::dire(HeroId::LION)
            .offset(500, 80)
            .level(10)
            .learn(Ab::HEX, 4),
    ])
    .passive()
    .build();

    // 1. Croak of Genius on near ally -> repeats onto Largo (not far ally).
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, near)
        .until_effect(near, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    s.observe(largo)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_false();

    // 2. Self-cast Lotus Orb -> repeats onto nearest ally (near), not far ally!
    s.hero(largo)
        .use_item_on(ItemId::LOTUS_ORB, largo)
        .until_effect(largo, Ef::LOTUS_ORB_ACTIVE);
    s.observe(near)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_false();

    // 3. Linken's Sphere on near ally -> independently absorbs Hex on BOTH near and Largo!
    s.hero(largo)
        .use_item_on(ItemId::LINKENS_SPHERE, near)
        .until_cast();
    s.advance(100.ms());
    s.hero(foe1).cast_on(Ab::HEX, near).until_cast();
    s.hero(foe2).cast_on(Ab::HEX, largo).until_cast();
    s.advance(100.ms());
    s.observe(near).hexed.assert_false();
    s.observe(largo).hexed.assert_false();

    // 4. Break disables Shard Encore repeat on Croak of Genius (no dispel confound)!
    // R1 Croak lasts 15 * 1.25 (L10 Encore) = 18.75s -> wait 19.5s for it to expire first.
    s.advance(19.5.s());
    s.observe(largo)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_false();
    s.observe(near)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_false();
    s.hero(largo).refresh();
    s.apply_silver_edge_break(largo);
    s.observe(largo).broken.assert_true();
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, largo)
        .until_effect(largo, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    s.advance(100.ms());
    s.observe(near)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_false();
}

/// Shard Encore repeats targeted consumables Healing Salve (`item_flask`) and Clarity
/// (`item_clarity`) cast on an ally onto Largo as well.
/// Control: without Shard, casting Salve and Clarity on an ally leaves Largo without either buff.
#[test]
fn largo_encore_shard_repeats_healing_salve_and_clarity_onto_largo() {
    let (mut s, [largo, near, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(10)
            .item("item_flask")
            .item("item_clarity"),
        Seat::rad(HeroId::LION).east(140),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    // Control without Shard: casting Salve & Clarity on ally applies them to ally only, not Largo.
    s.hero(largo).use_item_on("item_flask", near).until_cast();
    s.hero(largo).use_item_on("item_clarity", near).until_cast();
    s.advance(100.ms());
    s.observe(near).has_effect(Ef::MENDING).assert_true();
    s.observe(near).has_effect(Ef::CLARITY).assert_true();
    s.observe(largo).has_effect(Ef::MENDING).assert_false();
    s.observe(largo).has_effect(Ef::CLARITY).assert_false();

    // With Shard: casting Salve & Clarity on ally repeats both buffs onto Largo!
    s.hero(largo)
        .shard()
        .item("item_flask")
        .item("item_clarity");
    s.advance(100.ms());
    s.hero(largo).use_item_on("item_flask", near).until_cast();
    s.hero(largo).use_item_on("item_clarity", near).until_cast();
    s.advance(100.ms());
    s.observe(largo).has_effect(Ef::MENDING).assert_true();
    s.observe(largo).has_effect(Ef::CLARITY).assert_true();
}

/// "Whenever Largo applies a Unit Target buff to a friendly hero, he also gets the buff." Live a
/// creep-hero is a friendly hero to it.
#[test]
#[ignore = "pv3 RED: Encore does not repeat a buff laid on an allied creep-hero"]
fn encore_shard_repeats_a_buff_laid_on_a_spirit_bear() {
    let (mut s, [largo, druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(10)
            .learn(Ab::CROAK_OF_GENIUS, 1)
            .shard(),
        Seat::rad(HeroId::LONE_DRUID).offset(0, 300).level(4),
        Seat::dire(HeroId::AXE).east(1400),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(200));
    // Control: the bear itself takes the buff.
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, bear)
        .until_effect(bear, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    s.advance(100.ms());
    s.observe(largo)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_true();
}

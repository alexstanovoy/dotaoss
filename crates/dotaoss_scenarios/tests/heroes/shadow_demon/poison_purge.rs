//! Shadow Poison (`shadow_demon_shadow_poison`), Demonic Purge (`shadow_demon_demonic_purge`),
//! and Aghanim's Shard Demonic Cleanse (`shadow_demon_demonic_cleanse`) tests for Shadow Demon.

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn shadow_poison_ranks_exponential_5_and_6_stacks_talents_kaya_dispel_and_disrupted_hit() {
    // Shadow Poison: hit_damage = stack_damage = 24/36/48/60 (+15% L10R TalentSlot::of::<1>() -> 69),
    // bonus_stack_damage beyond 5 = 60 (+15% -> 69), mana 40, CD 2.5s (-1s L15L TalentSlot::of::<2>() -> 1.5s),
    // 10s duration, undispellable (survives Strong dispel), hits Disrupted targets!
    // L1 Lina (0.285 MR -> 0.715 mult):
    //   R4 6 stacks release: (960 + 60) = 1020 raw -> 729 post-MR!
    //   R4 + L10R (+15%) + Kaya (+6%): 1 hit + 1 release = 138 * 1.06 * 0.715 = ~105!
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(15)
            .skills(&[(Ab::DISRUPTION, 1), (Ab::SHADOW_POISON, 4)])
            .items(["item_energy_booster", "item_energy_booster"]),
        Seat::dire(HeroId::LINA).level(1).east(350).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for _ in 0..6 {
        s.hero(sd).refresh_hero(true, true);
        s.hero(sd)
            .cast_on(Ab::SHADOW_POISON, arena_east(350))
            .until_cast();
        s.advance(450.ms());
    }
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_true();
    s.dispel(foe, true, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_true();
    let mk_rel6 = s.checkpoint();
    s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_false();
    s.observe_damage_since(mk_rel6, foe)
        .assert_in(Interval::data(
            "R4 Shadow Poison 6-stack Release (1020*0.715 = ~729)",
            718..=742,
        ));

    s.hero(sd)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .item("item_kaya")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
    s.advance(150.ms());
    let mk_dis_hit = s.checkpoint();
    s.hero(sd)
        .cast_on(Ab::SHADOW_POISON, arena_east(350))
        .until_cast();
    s.observe(sd)
        .ability(Ab::SHADOW_POISON)
        .cooldown
        .assert_in(Interval::data(
            "L15L Shadow Poison CD = 1.5s",
            1100.ms()..=1600.ms(),
        ));
    s.advance(450.ms());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_true();
    s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_dis_hit, foe)
        .assert_in(Interval::data(
            "Shadow Poison hit + release damages Disrupted target with L10R+Kaya (~105)",
            98..=114,
        ));
}

#[test]
fn demonic_purge_ranks_slow_ramp_bkb_scepter_break_charges_l20l_and_cleanse_shard() {
    // Demonic Purge: 300/425/550 Magical end damage after 5s, continuous Basic dispel,
    // BKB-piercing 100% -> 20% slow ramp, CD 70/65/60s (-20s L20L -> 40s),
    // Scepter: 2 charges + Break (pierces BKB!).
    // Shard Demonic Cleanse: ally-only, 40s independent CD (does not spend Purge charge!),
    // 5s continuous Basic dispel, 425 heal at end!
    let (mut s, [sd, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(25)
            .skills(&[(Ab::SHADOW_POISON, 4), (Ab::DEMONIC_PURGE, 3)])
            .shard()
            .items([
                "item_energy_booster",
                "item_energy_booster",
                "item_refresher",
            ]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 180)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(350).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R3 Demonic Purge without Scepter: 60s CD, slow ramps from 100% (100 MS floor) -> 20%,
    //    deals 550 * 0.715 = ~393 Magical at t=5.0s!
    let mk_r3 = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    s.observe(sd)
        .ability(Ab::DEMONIC_PURGE)
        .cooldown
        .assert_in(Interval::data(
            "R3 Demonic Purge CD = 60s",
            59_500.ms()..=60_100.ms(),
        ));
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_PURGE_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Purge start near 100% slow (~100..120 MS)",
        fx(95)..=fx(125),
    ));
    s.advance(2.5.s());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Purge mid-ramp slow (~115..165 MS)",
        fx(105)..=fx(175),
    ));
    s.advance(2.6.s());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_PURGE_SLOW)
        .assert_false();
    s.observe_damage_since(mk_r3, foe).assert_in(Interval::data(
        "R3 Demonic Purge end dmg (550*0.715 = ~393)",
        385..=402,
    ));

    // 2. Scepter (2 charges after Refresher + Break piercing BKB!) + L20L (-20s),
    //    BKB end damage = 550 * 0.715 * 0.4 = ~157!
    s.hero(sd)
        .item("item_ultimate_scepter")
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sd).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(sd)
        .ability(Ab::DEMONIC_PURGE)
        .charges
        .assert_eq(2);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mk_bkb = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    s.observe(sd)
        .ability(Ab::DEMONIC_PURGE)
        .charges
        .assert_eq(1);
    s.advance(1.3.s());
    s.observe(foe).broken.assert_true();
    s.advance(4.1.s());
    s.observe_damage_since(mk_bkb, foe)
        .assert_in(Interval::data(
            "Scepter Purge vs BKB end dmg (~157)",
            148..=168,
        ));

    // 3. Shard Demonic Cleanse: rejects enemy, independent 40s CD (doesn't consume Purge charge!),
    //    heals ally for 425 HP at end of 5s!
    s.hero(sd).refresh_hero(true, true);
    s.hero(sd).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.hero(sd)
        .try_cast_on(Ab::DEMONIC_CLEANSE, foe)
        .allow_rejected();
    s.advance(150.ms());
    s.observe(sd)
        .ability(Ab::DEMONIC_CLEANSE)
        .cooldown
        .assert_in(Interval::data(
            "Cleanse rejected on enemy CD=0",
            Duration::ZERO..=100.ms(),
        ));

    s.set_hp(ally, 300);
    s.advance(100.ms());
    let ally_hp0 = s.observe(ally).hp;
    s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, ally).until_cast();
    s.observe(sd)
        .ability(Ab::DEMONIC_PURGE)
        .charges
        .assert_eq(2);
    s.observe(sd)
        .ability(Ab::DEMONIC_CLEANSE)
        .cooldown
        .assert_in(Interval::data(
            "Cleanse independent 40s CD",
            39_500.ms()..=40_100.ms(),
        ));
    s.advance(5.3.s());
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "Demonic Cleanse heals ally 425 + regen (~438)",
        422..=455,
    ));
}

#[test]
#[ignore = "pv3 RED: L25R Demonic Purge applying Shadow Poison also deals Shadow Poison hit_damage per stack in live Dota 7029 (36 dmg by t=1.3s, 248 total on BKB), whereas dotaoss deals 0 hit_damage (0 by t=1.3s, 157 total)"]
fn demonic_purge_l25r_shadow_poison_deals_hit_damage_each_second() {
    // Live Dota 7029: L25R (`special_bonus_unique_shadow_demon_purge_poison`) applies Shadow Poison
    // each second of Demonic Purge WITH Shadow Poison's `hit_damage` (60 Magical at R4 -> 18 per
    // stack through BKB: 36 dmg by t=1.3s, and 5*18 + 158 Purge end dmg = 248 total!).
    // dotaoss (`shadow_demon.rs:703`) only adds the stack counter without `hit_damage` -> 0 dmg at
    // t=1.3s and 157 total!
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(25)
            .skills(&[(Ab::SHADOW_POISON, 4), (Ab::DEMONIC_PURGE, 3)])
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<7>())
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(350).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mk = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    s.advance(1.3.s());
    // In-test control passing in both engines: L25R applies Shadow Poison effect by t=1.3s.
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_true();
    // Live Dota 7029 already dealt 2x Shadow Poison hit_damage (36 dmg) by t=1.3s; dotaoss dealt 0!
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "L25R Purge deals Shadow Poison hit_damage mid-Purge (36 vs dotaoss 0)",
        36..=36,
    ));
    s.advance(4.1.s());
    // Total through BKB = 5x hit_damage (90) + Purge end dmg (158) = 248 live vs 157 dotaoss!
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "L25R Purge total on BKB = 90 hit_damage + 158 end dmg (248 vs dotaoss 157)",
        248..=248,
    ));
}

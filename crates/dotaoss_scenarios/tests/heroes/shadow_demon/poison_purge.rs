//! Shadow Poison (`shadow_demon_shadow_poison`), Demonic Purge (`shadow_demon_demonic_purge`),
//! and Aghanim's Shard Demonic Cleanse (`shadow_demon_demonic_cleanse`) tests for Shadow Demon.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::against_lion;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{demon, fx};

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
fn demonic_purge_l25r_shadow_poison_deals_hit_damage_each_second() {
    // Live Dota 7029: L25R (`special_bonus_unique_shadow_demon_purge_poison`) applies Shadow Poison
    // each second of Demonic Purge WITH Shadow Poison's `hit_damage` (60 Magical at R4 -> 18 per
    // stack through BKB: 36 dmg by t=1.3s, and 5*18 + 158 Purge end dmg = 248 total!).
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
    // Live Dota 7029 already dealt 2x Shadow Poison hit_damage (36 dmg) by t=1.3s.
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "L25R Purge deals Shadow Poison hit_damage mid-Purge (36)",
        36..=36,
    ));
    s.advance(4.1.s());
    // Total through BKB = 5x hit_damage (90) + Purge end dmg (158) = 248 live.
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "L25R Purge total on BKB = 90 hit_damage + 158 end dmg (248)",
        248..=248,
    ));
}

#[test]
fn demonic_purge_l25r_applies_no_shadow_poison_when_shadow_poison_is_unlearned() {
    // Live Dota 7029: L25R (`special_bonus_unique_shadow_demon_purge_poison`) applies Shadow Poison
    // stacks during Demonic Purge ONLY if Shadow Poison is learned (level >= 1). When Shadow Poison
    // is level 0, Demonic Purge applies 0 Shadow Poison stacks and deals only Purge's 550 end damage.
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(25)
            .skills(&[(Ab::DEMONIC_PURGE, 3)])
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<7>())
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(350).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Shadow Poison is unlearned (level 0) and Purge applies its slow debuff normally.
    s.observe(sd).ability(Ab::SHADOW_POISON).level.assert_eq(0);
    let mk = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_PURGE_SLOW)
        .assert_true();
    // Probe: no Shadow Poison applied when Shadow Poison is level 0.
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_false();
    s.observe_damage_since(mk, foe).assert_eq(0);
}

#[test]
fn shadow_poison_wave_travel_distance_extends_with_aether_lens() {
    // Live Dota 7029: Shadow Poison's base wave travel distance is 1500u (+200 radius +24 hull =
    // 1724u max reach). Aether Lens (+200 cast range) extends travel distance to 1700u (+200 +24 =
    // 1924u), hitting an enemy at 1850u without moving.
    let (mut s, [sd, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(7)
            .learn(Ab::SHADOW_POISON, 4)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(1650),
        Seat::dire(HeroId::LINA).level(1).east(1850),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: aiming at east(500) keeps SD at ARENA_WEST; bare wave hits near_foe (1650u <= 1724u)
    // and misses far_foe (1850u > 1724u).
    s.hero(sd)
        .cast_on(Ab::SHADOW_POISON, arena_east(500))
        .until_cast();
    s.advance(2.2.s());
    s.observe(near_foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_true();
    s.observe(far_foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_false();

    // Probe: with Aether Lens (+200 -> 1700u travel, 1924u reach), wave reaches far_foe at 1850u!
    s.hero(sd).item("item_aether_lens").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sd)
        .cast_on(Ab::SHADOW_POISON, arena_east(500))
        .until_cast();
    s.advance(2.4.s());
    s.observe(far_foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_true();
}

#[test]
fn scepter_demonic_purge_acquired_on_cooldown_grants_one_ready_charge() {
    // Live Dota 7029: casting Demonic Purge (60s CD), waiting 2s, then acquiring Aghanim's
    // Scepter immediately grants 1 ready charge (0s cooldown) while recharging the 2nd charge.
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(400)
            .items(["item_vitality_booster"; 3]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: bare R3 Demonic Purge enters its 60s cooldown on cast.
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    s.observe(sd)
        .ability(Ab::DEMONIC_PURGE)
        .cooldown
        .assert_in(Interval::data(
            "R3 Demonic Purge 60s CD",
            59.5.s()..=60.05.s(),
        ));

    s.advance(2.s());
    s.hero(sd).item("item_ultimate_scepter");
    s.advance(200.ms());
    s.observe(sd)
        .ability(Ab::DEMONIC_PURGE)
        .charges
        .assert_eq(1);
    s.observe(sd)
        .ability(Ab::DEMONIC_PURGE)
        .cooldown
        .assert_eq(Duration::ZERO);
}

/// Shadow Poison runs its ten seconds whatever the status resistance of its victim.
#[test]
#[ignore = "pv3 RED: status resistance leaves Shadow Poison its time (live 10 s; dotaoss 8.4 at 16%)"]
fn shadow_poison_runs_its_ten_seconds_under_status_resistance() {
    let (mut s, [demon, foe]) =
        against_lion(demon(Ab::SHADOW_POISON, 4), &["item_sange_and_yasha"]);
    s.hero(demon)
        .cast_on(Ab::SHADOW_POISON, arena_east(400))
        .until_cast();
    s.advance(9.s());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_SHADOW_POISON)
        .assert_true();
}

/// Three stacks laid at rank one burst for four times the 60 of rank four when Shadow Demon has
/// learned it by the time he releases them.
#[test]
#[ignore = "pv3 RED: Shadow Poison bursts at the rank it is released at (live 155; dotaoss 62)"]
fn shadow_poison_bursts_at_the_rank_it_is_released_at() {
    let (mut s, [demon, foe]) = against_lion(demon(Ab::SHADOW_POISON, 1), &[]);
    for _ in 0..3 {
        s.hero(demon)
            .refresh_hero(true, true)
            .cast_on(Ab::SHADOW_POISON, arena_east(400))
            .until_cast();
        s.advance(600.ms());
    }
    s.hero(demon).learn(Ab::SHADOW_POISON, 3);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(demon).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(mark, foe).assert_eq(155);
}

/// A Demonic Purge cast over one that runs pays out the share of its damage the first has run for:
/// 2.3 of its five seconds here, then the whole of the second at its end.
#[test]
#[ignore = "pv3 RED: a Demonic Purge cast again pays for the time the first has run (live 168 of 354; dotaoss 0)"]
fn demonic_purge_cast_again_pays_out_the_share_the_first_has_run_for() {
    let (mut s, [demon, foe]) = against_lion(demon(Ab::DEMONIC_PURGE, 3).scepter(), &[]);
    let mark = s.checkpoint();
    s.hero(demon).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    s.advance(2.s());
    s.hero(demon)
        .refresh_hero(true, true)
        .cast_on(Ab::DEMONIC_PURGE, foe)
        .until_cast();
    s.advance(300.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::DEMONIC_PURGE)
        .assert_in(Interval::data(
            "354 * (2.2 to 2.5 seconds of five)",
            155..=177,
        ));
}

//! Base stats, level growth (L1/L11/L21/L30), and Greevil's Greed innate + Scepter Synth tests
//! for Alchemist (`npc_dota_hero_alchemist`).

use dotaoss_proto::{AbilityId as Ab, ControlKind, Fixed, HeroId, StatusFlags, TalentSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{alch_vs_sven, fx};

#[test]
fn alchemist_base_stats_l1_and_l30() {
    // Dota 7.42a build 7029: STR 23 (+2.7), AGI 19 (+1.5), INT 25 (+1.8), base armor 0,
    // dmg 27..33 (avg 30 + STR), MS 290, range 150.
    // L1:  STR 23 -> 660 HP,  AGI 19   -> 19/6 armor,  INT 25 -> 375 Mana, avg dmg 53.
    // L30: STR 101-> 2220 HP, AGI 62.5 -> 62.5/6 armor,INT 77 -> 999 Mana, avg dmg 131.
    let (mut s, [alch, _]) = alch_vs_sven(1, &[], 600);
    s.advance(100.ms());

    s.observe(alch).max_hp.assert_eq(660);
    s.observe(alch).max_mana.assert_eq(375);
    s.observe(alch).move_speed.assert_eq(fx(290));
    s.observe(alch)
        .armor
        .assert_ratio(19, 6, "L1 Alchemist armor = 0 + 19/6");
    s.observe(alch).attack_damage.assert_eq(53);

    s.hero(alch).level(30);
    s.advance(100.ms());
    s.observe(alch).max_hp.assert_eq(2220);
    s.observe(alch).max_mana.assert_eq(999);
    s.observe(alch).armor.assert_in(Interval::data(
        "L30 Alchemist armor = 62.5/6 = 10.4167",
        Fixed::from_ratio(1038, 100)..=Fixed::from_ratio(1045, 100),
    ));
    s.observe(alch).attack_damage.assert_eq(131);
}

#[test]
#[ignore = "pv3 RED: Q16.16 2.7 STR gain truncates Alchemist attack_damage at L11 (79 vs 80) and L21 (106 vs 107)"]
fn alchemist_l11_and_l21_exact_str_growth_damage() {
    // Live Dota 7029: STR 23 + 10*2.7 = 50 (avg dmg 80), STR 23 + 20*2.7 = 77 (avg dmg 107).
    // dotaoss Q16.16 representation of 2.7 underflows 50 -> 49 (avg dmg 79) and 77 -> 76 (avg dmg 106).
    // The gap is one whole point, which `assert_eq` lowers to `+-1` on Dota: an exact interval keeps
    // the live check able to fail (logged `act` 80 and 107).
    let (mut s, [alch, _]) = alch_vs_sven(1, &[], 600);
    s.advance(100.ms());
    // In-test control passing in both engines at L1.
    s.observe(alch).max_hp.assert_eq(660);
    s.observe(alch).attack_damage.assert_eq(53);

    s.hero(alch).level(11);
    s.advance(100.ms());
    s.observe(alch).max_hp.assert_eq(1200);
    s.observe(alch).max_mana.assert_eq(591);
    s.observe(alch).attack_damage.assert_in(Interval::data(
        "L11 avg dmg 30 + STR (23 + 10 * 2.7 = 50) = 80, exact",
        80..=80,
    ));

    s.hero(alch).level(21);
    s.advance(100.ms());
    s.observe(alch).max_hp.assert_eq(1740);
    s.observe(alch).max_mana.assert_eq(807);
    s.observe(alch).attack_damage.assert_in(Interval::data(
        "L21 avg dmg 30 + STR (23 + 20 * 2.7 = 77) = 107, exact",
        107..=107,
    ));
}

#[test]
#[ignore = "pv3 RED: Alchemist Greevil's Greed innate reports ability level 0 instead of 1 on wire"]
fn alchemist_goblins_greed_innate_level_is_1_at_spawn() {
    let (s, [alch, _]) = alch_vs_sven(1, &[], 600);
    // In-test controls passing in both engines.
    s.observe(alch).max_hp.assert_eq(660);
    s.observe(alch).ability(Ab::ACID_SPRAY).level.assert_eq(0);
    // Live Dota 7029 reports innate level 1; dotaoss reports 0.
    s.observe(alch)
        .ability(Ab::GOBLINS_GREED)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Greevil's Greed L15L counts kill count (0/1/2 -> +0/+3/+6) instead of bonus-gold stacks (2/4/6 -> +6/+12/+18)"]
fn goblins_greed_l15l_stack_damage_uses_bonus_gold_counter() {
    // Live Dota 7029: Greevil's Greed stack counter equals current bonus gold (starts at 2,
    // +2 per enemy unit kill up to 16). With L15L (+3 dmg per Greed stack) on L15 Alch (base 90):
    //   0 kills = 90 + 2*3 = 96; enemy illusion kill = still 96;
    //   1st creep kill = 90 + 4*3 = 102; 2nd creep kill = 90 + 6*3 = 108;
    //   3rd creep kill under Break = still 108.
    // dotaoss starts at 0 stacks and increments by 1/kill, yielding 90 -> 93 -> 96.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(15),
        Seat::dire(HeroId::SVEN).east(600).item("item_manta"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control passing in both engines before learning L15L.
    s.observe(alch).attack_damage.assert_eq(90);

    s.hero(alch)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    // Base 2 bonus-gold stacks -> 90 + 6 = 96 in live Dota 7029 (dotaoss: 90).
    s.observe(alch).attack_damage.assert_eq(96);

    // Enemy illusion kill grants 0 Greed stacks (stays 96).
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(foe, 0);
    s.unit(ill).at(arena_east(120)).hold();
    s.advance(100.ms());
    s.set_unit_hp(ill, 10);
    s.hero(alch).attack(ill);
    s.wait_for_death(ill, 2.s());
    s.hero(alch).stop();
    s.advance(100.ms());
    s.observe(alch).attack_damage.assert_eq(96);

    // Kill 1 -> 4 bonus-gold stacks -> 90 + 12 = 102 (dotaoss: 93).
    let c1 = s.spawn_demo_melee_creep(alch, Team::Dire, arena_east(120));
    s.advance(100.ms());
    s.set_unit_hp(c1, 10);
    s.hero(alch).attack(c1);
    s.wait_for_death(c1, 2.s());
    s.hero(alch).stop();
    s.advance(100.ms());
    s.observe(alch).attack_damage.assert_eq(102);

    // Kill 2 -> 6 bonus-gold stacks -> 90 + 18 = 108 (dotaoss: 96).
    let c2 = s.spawn_demo_melee_creep(alch, Team::Dire, arena_east(120));
    s.advance(100.ms());
    s.set_unit_hp(c2, 10);
    s.hero(alch).attack(c2);
    s.wait_for_death(c2, 2.s());
    s.hero(alch).stop();
    s.advance(100.ms());
    s.observe(alch).attack_damage.assert_eq(108);

    // Under Break: killing an enemy creep grants no new Greed stacks (stays 108).
    let c3 = s.spawn_demo_melee_creep(alch, Team::Dire, arena_east(120));
    s.advance(100.ms());
    s.set_unit_hp(c3, 10);
    s.hero(foe).control(alch, ControlKind::Break, 3.s());
    s.advance(100.ms());
    s.observe(alch).broken.assert_true();
    s.hero(alch).attack(c3);
    s.wait_for_death(c3, 2.s());
    s.hero(alch).stop();
    s.wait_status_end(alch, StatusFlags::BROKEN);
    s.advance(100.ms());
    s.observe(alch).attack_damage.assert_eq(108);
}

#[test]
#[ignore = "pv3 RED: learning Greevil's Greed L15L after kills fails to update existing stack damage (dotaoss: 90 vs live Dota 7029: 108)"]
fn goblins_greed_l15l_learned_after_kills_updates_damage_retroactively() {
    // Kill 2 enemy creeps BEFORE learning L15L, then learn L15L (+3 dmg per Greed stack).
    // Live Dota 7029 updates damage immediately (90 -> 108 = +18 for 6 bonus-gold stacks).
    // dotaoss snapshots `per_stack` at kill time, leaving attack damage at 90.
    let (mut s, [alch, _]) = alch_vs_sven(15, &[], 600);
    s.advance(100.ms());
    // Control passing in both engines before learning L15L.
    s.observe(alch).attack_damage.assert_eq(90);

    for _ in 0..2 {
        let c = s.spawn_demo_melee_creep(alch, Team::Dire, arena_east(120));
        s.advance(100.ms());
        s.set_unit_hp(c, 10);
        s.hero(alch).attack(c);
        s.wait_for_death(c, 2.s());
        s.hero(alch).stop();
        s.advance(100.ms());
    }
    s.observe(alch).attack_damage.assert_eq(90);

    s.hero(alch)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.observe(alch).attack_damage.assert_eq(108);
}

#[test]
fn goblins_greed_scepter_synth_gifts_ally_globally_and_stacks_damage() {
    // Alchemist gifts Aghanim's Scepter globally (1500u) to Zeus (gains Nimbus level 0 -> 1)
    // and to a second ally Lion: Alchemist loses Scepter and gains +20 damage per gifted ally (+40 total).
    let (mut s, [alch, zeus, lion, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::ZEUS).level(6).east(1500),
        Seat::rad(HeroId::LION).level(6).east(200),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // L15 Alchemist (base avg 90) + Scepter (+10 STR = +10 dmg) = 100.
    s.observe(alch).attack_damage.assert_eq(100);
    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(0);

    s.hero(alch).use_item_on("item_ultimate_scepter", zeus);
    s.advance(300.ms());
    s.observe(alch)
        .item("item_ultimate_scepter")
        .has
        .assert_false();
    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(1);
    s.observe(alch).attack_damage.assert_eq(110);

    s.hero(alch).item("item_ultimate_scepter");
    s.advance(100.ms());
    s.hero(alch).use_item_on("item_ultimate_scepter", lion);
    s.advance(300.ms());
    s.observe(alch).attack_damage.assert_eq(130);
}

#[test]
#[ignore = "pv3 RED: Alchemist Scepter Synth +20/ally bonus damage is NOT suppressed by Break in live Dota 7029 (130), but dotaoss suppresses it (90)"]
fn goblins_greed_scepter_synth_bonus_damage_persists_through_break() {
    // Live Dota 7029: gifting 2 Scepters gives +40 damage (90 -> 130) that stays 130 under Break.
    // dotaoss (`stats/fold.rs:581`) checks `!wearer.broken`, wrongly dropping damage to 90.
    let (mut s, [alch, zeus, lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::ZEUS).level(6).east(200),
        Seat::rad(HeroId::LION).level(6).east(300),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Control passing in both engines: gifting 2 Scepters yields 130 damage.
    s.hero(alch).use_item_on("item_ultimate_scepter", zeus);
    s.advance(200.ms());
    s.hero(alch).item("item_ultimate_scepter");
    s.advance(100.ms());
    s.hero(alch).use_item_on("item_ultimate_scepter", lion);
    s.advance(200.ms());
    s.observe(alch).attack_damage.assert_eq(130);

    s.hero(foe).control(alch, ControlKind::Break, 3.s());
    s.advance(100.ms());
    s.observe(alch).broken.assert_true();
    s.observe(alch).attack_damage.assert_eq(130);
}

#[test]
#[ignore = "pv3 RED: Aghanim's Blessing from Greevil's Greed Scepter Synth grants none of the Scepter's stats in dotaoss: a self-consumed Scepter keeps +10 STR in live Dota 7029 (120), dotaoss drops it (110)"]
fn goblins_greed_scepter_synth_self_consume_retains_stats_and_enemy_rejected() {
    // Live Dota 7029: Alchemist self-melting Aghanim's Scepter grants Aghanim's Scepter Synth
    // (retaining +10 all attributes -> +10 STR dmg) PLUS +20 Synth bonus = 90 + 10 + 20 = 120 dmg!
    // dotaoss grants +20 Synth bonus without the +10 STR stats, yielding 110.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control passing in both engines: enemy target rejected, item kept.
    s.hero(alch)
        .try_use_item_on("item_ultimate_scepter", foe)
        .expect_any_rejected();
    s.observe(alch)
        .item("item_ultimate_scepter")
        .has
        .assert_true();

    s.hero(alch).use_item_on("item_ultimate_scepter", alch);
    s.advance(300.ms());
    s.observe(alch)
        .item("item_ultimate_scepter")
        .has
        .assert_false();
    s.observe(alch).attack_damage.assert_eq(120);
}

#[test]
#[ignore = "pv3 RED: Aghanim's Blessing gifted by Greevil's Greed Scepter Synth grants the ally the Scepter's +10 all attributes and +175 HP/mana in live Dota 7029 (Zeus 820 -> 1195 HP, 543 -> 838 mana, 76 -> 86 dmg), dotaoss grants no stats"]
fn goblins_greed_scepter_synth_gifted_ally_gains_scepter_stats() {
    // L6 Zeus: 820 HP, 543 mana, 76 avg dmg. A Blessing adds Scepter's stats:
    //   +10 STR * 20 HP + 175 = +375 HP -> 1195; +10 INT * 12 mana + 175 = +295 mana -> 838;
    //   +10 INT (primary) = +10 dmg -> 86.
    let (mut s, [alch, zeus, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::ZEUS).level(6).east(300),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(zeus).max_hp.assert_eq(820);
    s.observe(zeus).max_mana.assert_eq(543);
    s.observe(zeus).attack_damage.assert_eq(76);

    s.hero(alch).use_item_on("item_ultimate_scepter", zeus);
    s.advance(300.ms());
    // In-test controls passing in both engines: the gift landed (Nimbus unlocked, +20 Synth damage).
    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(1);
    s.observe(alch).attack_damage.assert_eq(110);
    s.observe(zeus).max_hp.assert_eq(1195);
    s.observe(zeus).max_mana.assert_eq(838);
    s.observe(zeus).attack_damage.assert_eq(86);
}

#[test]
#[ignore = "pv3 RED: Manta illusions of Alchemist inherit the Scepter Synth +20 damage per gifted Scepter in live Dota 7029 (illusion avg dmg 120 = hero), dotaoss drops it on illusions (100; stats/fold.rs `!wearer.illusion`)"]
fn goblins_greed_scepter_synth_bonus_damage_is_inherited_by_manta_illusion() {
    // L15 Alchemist (90) + Manta (+10 STR) + one gifted Scepter (+20 Synth) = 120 avg dmg.
    let (mut s, [alch, zeus, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .items(["item_ultimate_scepter", "item_manta"]),
        Seat::rad(HeroId::ZEUS).level(6).east(300),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(alch).use_item_on("item_ultimate_scepter", zeus);
    s.advance(300.ms());
    // In-test control passing in both engines: the hero has the +20 Synth bonus.
    s.observe(alch).attack_damage.assert_eq(120);

    s.hero(alch).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(alch, 0);
    s.observe(ill).attack_damage.assert_eq(120);
}

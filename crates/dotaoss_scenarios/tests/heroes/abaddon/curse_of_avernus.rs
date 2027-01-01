//! Curse of Avernus (E) tests for Abaddon: all ranks, slow, 0.5s DoT timeline, ally vs self AS,
//! L10R/L25R talents, Kaya, Manta illusions, Break, dispel, BKB, evasion, and attack cancel.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::abaddon_vs;
use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::arena_offset;

#[test]
fn curse_of_avernus_ranks_1_to_4_slow_dot_timeline_and_duration() {
    let (mut s, [a, foe]) = abaddon_vs(HeroId::PUDGE, 120, 7, &[]);
    // Pudge base MS = 280. Slows: 10% -> 252, 15% -> 238, 20% -> 224, 25% -> 210.
    // 0% MR creep DoT: DPS 12/20/28/36 every 0.5s for 3.0s -> 6/10/14/18 per beat.
    let ranks: [(u8, i32, i32); 4] = [(1, 252, 6), (2, 238, 10), (3, 224, 14), (4, 210, 18)];

    for (_, slowed_ms, beat_dmg) in ranks {
        s.hero(a).learn(Ab::CURSE_OF_AVERNUS, 1);
        s.hero(a)
            .attack(foe)
            .until_effect(foe, Ef::CURSE_OF_AVERNUS_DEBUFF)
            .stop();
        s.observe(foe).move_speed.assert_eq(fx(slowed_ms));
        s.observe(a)
            .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
            .assert_true();

        // Mid-duration & expiry check (3.0s).
        s.advance(2.6.s());
        s.observe(foe)
            .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
            .assert_true();
        s.advance(700.ms());
        s.observe(foe)
            .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
            .assert_false();
        s.observe(foe).move_speed.assert_eq(fx(280));

        // Exact 0.5s DoT timeline on a 0% MR Dire creep: mid-beats at 0.2s, 0.7s, 1.7s, 3.4s.
        let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(-120));
        s.unit(creep).hold();
        let m_dot = s.checkpoint();
        s.hero(a)
            .attack(creep)
            .until_effect(creep, Ef::CURSE_OF_AVERNUS_DEBUFF)
            .stop();
        s.advance(200.ms());
        s.observe_damage_since(m_dot, creep)
            .by_ability(Ab::CURSE_OF_AVERNUS)
            .assert_eq(0);
        s.advance(500.ms());
        s.observe_damage_since(m_dot, creep)
            .by_ability(Ab::CURSE_OF_AVERNUS)
            .assert_eq(beat_dmg);
        s.advance(1.s());
        s.observe_damage_since(m_dot, creep)
            .by_ability(Ab::CURSE_OF_AVERNUS)
            .assert_eq(beat_dmg * 3);
        s.advance(1.7.s());
        s.observe(creep)
            .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
            .assert_false();
        s.observe_damage_since(m_dot, creep)
            .by_ability(Ab::CURSE_OF_AVERNUS)
            .assert_eq(beat_dmg * 6);
        s.hero(a).destroy(creep);
    }
}

#[test]
fn curse_of_avernus_l10r_dps_l25r_as_kaya_and_ally_vs_self_cadence() {
    let (mut s, [a, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(25)
            .learn(Ab::CURSE_OF_AVERNUS, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .east(260)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(25)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. L10R (+20 DPS -> R4 36+20=56 DPS = 28/beat on 0% MR creep -> 6 beats = 168).
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(-120));
    s.unit(creep).hold();
    s.hero(a).talent(TalentSlot::of::<1>());
    let m1 = s.checkpoint();
    s.hero(a)
        .attack(creep)
        .until_effect(creep, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.advance(3.4.s());
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::CURSE_OF_AVERNUS)
        .assert_eq(168);
    s.hero(a).destroy(creep);

    // With Kaya (+6% spell amp in 7.42a): 28 * 1.06 = 29.68 -> 30/beat * 6 = 180!
    let creep2 = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(-120));
    s.unit(creep2).hold();
    s.hero(a).item("item_kaya");
    let m2 = s.checkpoint();
    s.hero(a)
        .attack(creep2)
        .until_effect(creep2, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.advance(3.4.s());
    s.observe_damage_since(m2, creep2)
        .by_ability(Ab::CURSE_OF_AVERNUS)
        .assert_eq(180);
    s.hero(a).destroy(creep2);

    // 2. Ally Lion attacking cursed Pudge gains Ef::CURSE_OF_AVERNUS_BUFF.
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.hero(ally)
        .attack(foe)
        .until_effect(ally, Ef::CURSE_OF_AVERNUS_BUFF)
        .stop();
    s.observe(ally)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_true();

    // 3. L25R (+75 self AS -> +120 total AS on Abaddon): measure attack cadence over 4.2s directly
    // from the 1st landed hit (both windows >= 6 ticks clear of every hit boundary):
    // Without L25R (203 AS, 0.739s/hit): 5 hits in 4.2s (5th at ~3.71s, 6th at ~4.45s -> ~380..445).
    // With L25R (278 AS, 0.540s/hit): 7 hits in 4.2s (7th at ~3.99s, 8th at ~4.53s -> ~530..625).
    s.wait_effect_end(a, Ef::CURSE_OF_AVERNUS_BUFF);
    s.wait_effect_end(foe, Ef::CURSE_OF_AVERNUS_DEBUFF);
    s.hero(a).attack(foe).until_hit_on(foe);
    let m_no_tal = s.checkpoint();
    s.advance(4.2.s());
    s.hero(a).stop();
    s.observe_damage_since(m_no_tal, foe)
        .by_attack()
        .assert_in(Interval::data(
            "5 attacks without L25R in 4.2s (~76..88/hit)",
            375..=450,
        ));

    s.hero(a).talent(TalentSlot::of::<7>());
    s.wait_effect_end(a, Ef::CURSE_OF_AVERNUS_BUFF);
    s.wait_effect_end(foe, Ef::CURSE_OF_AVERNUS_DEBUFF);
    s.hero(a).attack(foe).until_hit_on(foe);
    let m_with_tal = s.checkpoint();
    s.advance(4.2.s());
    s.hero(a).stop();
    s.observe_damage_since(m_with_tal, foe)
        .by_attack()
        .assert_in(Interval::data(
            "7 attacks with L25R (+75 self AS) in 4.2s (~76..88/hit)",
            525..=630,
        ));
}

#[test]
fn curse_of_avernus_break_dispel_bkb_evasion_and_cancel() {
    let (mut s, [a, wr]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::CURSE_OF_AVERNUS, 4)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(120)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Cancelled attack mid-windup (0.56s attack point -> cancel at 0.25s) does NOT apply Curse.
    s.hero(a).attack(wr);
    s.advance(250.ms());
    s.hero(a).stop();
    s.advance(400.ms());
    s.observe(wr)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_false();

    // 2. Missed attack (Windrun 100% evasion) does NOT apply Curse.
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(a).attack(wr);
    s.advance(900.ms());
    s.hero(a).stop();
    s.observe(wr)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_false();
    s.wait_effect_end(wr, Ef::WINDRUN);

    // 3. Basic dispel (Manta) removes Curse debuff on enemy.
    s.hero(a)
        .attack(wr)
        .until_effect(wr, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.hero(wr).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(wr)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_false();
    let ill0 = s.illusion(wr, 0);
    let ill1 = s.illusion(wr, 1);
    s.hero(wr).destroy(ill0);
    s.hero(wr).destroy(ill1);

    // 4. Enemy BKB (9.0s): Curse debuff attaches dormant while slow is suppressed!
    // Windrunner base MS 285 + Manta +6% = 302.1.
    s.hero(wr).use_item("item_black_king_bar").until_cast();
    s.observe(wr).debuff_immune.assert_true();
    s.hero(a).attack(wr).until_hit_on(wr);
    s.hero(a).stop();
    s.observe(wr)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_true();
    s.observe(wr).move_speed.assert_ratio(
        3021,
        10,
        "BKB suppresses Curse slow; WR+Manta MS = 302.1",
    );
    s.dispel(wr, true, false);
    s.advance(9.2.s());
    s.observe(wr).debuff_immune.assert_false();

    // 5. Break prevents Abaddon from applying Curse.
    s.apply_silver_edge_break(a);
    s.observe(a).broken.assert_true();
    s.hero(a).attack(wr).until_hit_on(wr);
    s.hero(a).stop();
    s.observe(wr)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_false();
    s.advance(4.2.s());
    s.observe(a).broken.assert_false();

    // 6. Abaddon Manta illusion does NOT apply Curse debuff.
    s.hero(a).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill = s.illusion(a, 0);
    s.unit(ill).hold();
    s.unit(ill).attack(wr).until_hit_on(wr);
    s.unit(ill).stop();
    s.observe(wr)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_false();
}

#[test]
fn curse_of_avernus_manta_illusion_does_not_gain_as_buff() {
    let (mut s, [a, ally, wr]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::CURSE_OF_AVERNUS, 4)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .east(260)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(120)
            .level(10)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: real Abaddon and real ally Lion gain Curse AS buff.
    s.hero(a)
        .attack(wr)
        .until_effect(wr, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.observe(a)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_true();
    s.hero(ally)
        .attack(wr)
        .until_effect(ally, Ef::CURSE_OF_AVERNUS_BUFF)
        .stop();
    s.observe(ally)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_true();

    // Manta illusion attacking already-cursed WR does NOT gain Curse AS buff on live Dota 7029!
    s.hero(a).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill = s.illusion(a, 0);
    s.unit(ill).hold();
    // The fresh illusion does not carry Abaddon's buff, so any later buff comes from its own attack.
    s.observe(ill)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_false();
    s.unit(ill).attack(wr).until_hit_on(wr);
    s.unit(ill).stop();
    s.observe(ill)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_false();
}

/// Live Dota 7029: an ally swinging at an already-cursed hero whose attack misses (Windrun) does
/// not gain the Curse of Avernus attack-speed buff on attack start or miss.
#[test]
fn curse_of_avernus_as_buff_requires_landed_hit_not_windrun_miss() {
    let (mut s, [a, ally, wr]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(12)
            .learn(Ab::CURSE_OF_AVERNUS, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(240)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(120)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Apply Curse debuff with Abaddon, then turn on Windrun on WR.
    s.hero(a)
        .attack(wr)
        .until_effect(wr, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(100.ms());

    // Ally Sven swings at cursed WR and misses: never gains Curse AS buff.
    s.hero(ally).attack(wr);
    s.advance(700.ms());
    s.hero(ally).stop();
    s.observe(ally)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_false();

    // Control: once Windrun is dispelled and Curse is reapplied, Sven's landed hit grants the buff.
    s.hero(wr).dispel(false, true);
    s.advance(100.ms());
    s.hero(a)
        .attack(wr)
        .until_effect(wr, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.hero(ally)
        .attack(wr)
        .until_effect(ally, Ef::CURSE_OF_AVERNUS_BUFF)
        .stop();
    s.observe(ally)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: allied creeps gain the Curse of Avernus attack speed"]
fn curse_of_avernus_gives_no_attack_speed_to_an_allied_creep() {
    let (mut s, [abaddon, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(20)
            .learn(Ab::CURSE_OF_AVERNUS, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).level(25).east(120),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(abaddon, Team::Radiant, arena_offset(120, 120));
    s.hero(abaddon)
        .attack(foe)
        .until_effect(foe, Ef::CURSE_OF_AVERNUS_DEBUFF)
        .stop();
    s.observe(abaddon)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_true();
    s.unit(creep).attack(foe).until_hit_on(foe);
    s.observe(foe)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_true();
    s.observe(creep)
        .has_effect(Ef::CURSE_OF_AVERNUS_BUFF)
        .assert_false();
}

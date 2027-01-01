//! Base stats, level 1–30 growth, and Admiral's Rum innate tests for Kunkka (7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{fx, kk_passive_vs, kk_vs};

#[test]
fn kunkka_base_stats_level_1_and_per_level_growth() {
    // Build 7029: STR primary, STR 24 (+3.6), AGI 14 (+1.6), INT 18 (+1.8),
    // base armor 2, base damage 30..=36 (avg 33 + 24 = 57), MS 315.
    // L1: HP = 200 + 24*20 = 680, Mana = 75 + 18*12 = 291, Armor = 2 + 14/6 = 4.3333 (13/3).
    let (mut s, [k, _]) = kk_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(k).max_hp.assert_eq(680);
    s.observe(k).max_mana.assert_eq(291);
    s.observe(k)
        .armor
        .assert_ratio(13, 3, "L1 Kunkka armor 2 + 14/6");
    s.observe(k).attack_damage.assert_eq(57);
    s.observe(k).move_speed.assert_eq(fx(315));
    s.observe(k).ability(Ab::ADMIRALS_RUM).level.assert_eq(1);
    s.observe(k).ability(Ab::TORRENT).level.assert_eq(0);

    // L6 (+5): HP=1040, Mana=399, avg dmg = 33 + 42 = 75.
    s.hero(k).level(6);
    s.advance(100.ms());
    s.observe(k).max_hp.assert_eq(1040);
    s.observe(k).max_mana.assert_eq(399);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 41.9999962 and loses the
    // point (live 74). The exact decimal is whole: 75.
    s.observe(k).attack_damage.assert_eq(75);

    // L10 (+9): STR 56.4 -> 56 (1320 HP, avg 89), INT 34.2 -> 34 (483 Mana).
    s.hero(k).level(10);
    s.advance(100.ms());
    s.observe(k).max_hp.assert_eq(1320);
    s.observe(k).max_mana.assert_eq(483);
    s.observe(k).attack_damage.assert_eq(89);

    // L11 (+10): HP=1400, Mana=507, avg dmg = 33 + 60 = 93.
    s.hero(k).level(11);
    s.advance(100.ms());
    s.observe(k).max_hp.assert_eq(1400);
    s.observe(k).max_mana.assert_eq(507);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 59.9999886 and loses the
    // point (live 92). The exact decimal is whole: 93.
    s.observe(k).attack_damage.assert_eq(93);

    // L20 (+19): STR 92.4 -> 92 (2040 HP, avg 125), INT 52.2 -> 52 (699 Mana).
    s.hero(k).level(20);
    s.advance(100.ms());
    s.observe(k).max_hp.assert_eq(2040);
    s.observe(k).max_mana.assert_eq(699);
    s.observe(k).attack_damage.assert_eq(125);

    // L21 (+20): HP=2120, Mana=723, avg dmg = 33 + 96 = 129.
    s.hero(k).level(21);
    s.advance(100.ms());
    s.observe(k).max_hp.assert_eq(2120);
    s.observe(k).max_mana.assert_eq(723);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 95.9999771 and loses the
    // point (live 128). The exact decimal is whole: 129.
    s.observe(k).attack_damage.assert_eq(129);

    // L30 (+29): STR 128.4 -> 128 (2760 HP, avg 161), INT 70.2 -> 70 (915 Mana).
    s.hero(k).level(30);
    s.advance(100.ms());
    s.observe(k).max_hp.assert_eq(2760);
    s.observe(k).max_mana.assert_eq(915);
    s.observe(k).attack_damage.assert_eq(161);
}

#[test]
fn kunkka_exact_l10_and_l20_armor_q16_precision() {
    let (mut s, [k, _]) = kk_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(k)
        .armor
        .assert_ratio(13, 3, "Control: L1 Kunkka armor 2 + 14/6 = 4.33333");

    s.hero(k).level(10);
    s.advance(100.ms());
    s.observe(k)
        .armor
        .assert_ratio(101, 15, "L10 Kunkka armor 2 + 28.4/6 = 6.73333");

    s.hero(k).level(20);
    s.advance(100.ms());
    s.observe(k)
        .armor
        .assert_ratio(47, 5, "L20 Kunkka armor 2 + 44.4/6 = 9.40000");
}

#[test]
fn admirals_rum_triggers_below_65pct_absorbs_18pct_scales_ms_cd_and_delays_non_lethally() {
    // Admiral's Rum (innate): triggers when enemy hero non-HP-removal damage drops Kunkka < 65% HP;
    // absorbs 18% damage for 5.0s, grants +(7.75 + 0.25*lvl)% MS (L6 = +9.25% -> 315 * 1.0925 = 344.1375),
    // CD = 50.5 - 0.5*lvl (L6 = 47.5s), then delays absorbed damage over 10s non-lethally (survives at 1 HP)!
    let (mut s, [kunkka, lion]) = kk_passive_vs(HeroId::LION, 400, 6, &[]);
    s.hero(lion).item(ItemId::DAGON_5);

    // L6 Kunkka HP = 1040 (65% = 676). Dagon 5 (800 raw vs ~29% MR = ~565) drops 1040 -> ~475 (< 65%)!
    s.hero(lion)
        .use_item_on(ItemId::DAGON_5, kunkka)
        .until_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
    s.observe(kunkka).move_speed.assert_ratio(
        137655,
        400,
        "L6 Admiral's Rum MS 315 * 1.0925 = 344.1375",
    );
    s.observe(kunkka)
        .ability(Ab::ADMIRALS_RUM)
        .cooldown
        .assert_in(Interval::data("L6 Admiral's Rum CD 47.5s", 46.s()..=48.s()));

    // Take another Dagon 5 hit while Rum Absorb is active: 18% absorbed!
    s.set_hp(kunkka, 900);
    s.hero(lion).refresh();
    let m_abs = s.checkpoint();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_5, kunkka)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_abs, kunkka)
        .by_item(ItemId::DAGON_5)
        .assert_in(Interval::data(
            "Dagon 5 reduced by 18% Admiral's Rum absorb (~470 vs ~573)",
            455..=485,
        ));

    // Drop HP to 15 and wait past 5.0s absorb -> 10.0s delay pool ticks non-lethally, Kunkka survives!
    s.set_hp(kunkka, 15);
    s.advance(5.2.s());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_DELAY)
        .assert_true();
    s.advance(10.5.s());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_DELAY)
        .assert_false();
    s.observe(kunkka).alive.assert_true();
}

#[test]
fn admirals_rum_l10_duration_talent_and_break_suppression() {
    // L10R (TalentSlot::of::<1>()): +1s Admiral's Rum duration (5.0s -> 6.0s).
    // Break suppresses Admiral's Rum from triggering below 65% HP!
    let (mut s, [kunkka, lion]) = kk_passive_vs(HeroId::LION, 400, 10, &[]);
    s.hero(kunkka).talent(TalentSlot::of::<1>());
    s.hero(lion).item(ItemId::DAGON_5);

    // 1. Break prevents Admiral's Rum trigger.
    s.apply_silver_edge_break(kunkka);
    s.observe(kunkka).broken.assert_true();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_5, kunkka)
        .until_cast();
    s.advance(150.ms());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();

    // 2. After Break ends, Dagon 5 triggers Admiral's Rum for 6.0s (still active at 5.5s, gone by 6.4s)!
    s.advance(4.2.s());
    s.hero(kunkka).refresh();
    s.hero(lion).refresh();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_5, kunkka)
        .until_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
    s.advance(5.5.s());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
    s.advance(900.ms());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();
}

#[test]
fn admirals_rum_ignores_lane_creeps_and_triggers_on_enemy_hero() {
    let (mut s, [kunkka, lion]) = kk_passive_vs(HeroId::LION, 300, 10, &[]);
    s.hero(lion).item(ItemId::DAGON);

    // 1. Enemy lane creep attack below 65% HP does NOT trigger Admiral's Rum.
    let creep = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(100));
    s.set_hp(kunkka, 660);
    s.unit(creep).attack(kunkka).until_hit_on(kunkka);
    s.unit(creep).stop();
    s.advance(100.ms());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();
    s.hero(kunkka).destroy(creep);

    // 2. Enemy hero damage (Dagon) below 65% HP DOES trigger Admiral's Rum!
    s.set_hp(kunkka, 660);
    s.hero(lion)
        .use_item_on(ItemId::DAGON, kunkka)
        .until_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
}

#[test]
fn admirals_rum_triggers_on_hero_hp_removal_heartstopper_aura() {
    // Control: enemy lane creep hit at 50% HP does NOT trigger Admiral's Rum in either engine.
    // Necrophos Heartstopper Aura (hero-sourced HP removal) below 65% HP triggers Admiral's Rum
    // on live Dota 7029 (true).
    let (mut s, [kunkka, necro]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(10),
        Seat::dire(HeroId::NECROPHOS)
            .east(1100) // outside Heartstopper 700u aura during creep control!
            .level(7)
            .learn(Ab::HEARTSTOPPER_AURA, 4),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(100));
    s.set_hp(kunkka, 660);
    s.unit(creep).attack(kunkka).until_hit_on(kunkka);
    s.unit(creep).stop();
    s.advance(100.ms());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();
    s.hero(kunkka).destroy(creep);

    // Move Necrophos into 300u Heartstopper range: triggers Admiral's Rum on live 7029!
    s.hero(necro).at(arena_east(300)).hold();
    s.set_hp(kunkka, 660);
    s.advance(1.s());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
}

#[test]
fn admirals_rum_triggers_on_allied_hero_spell_damage() {
    // Control: enemy lane creep hit at 50% HP does NOT trigger Admiral's Rum in either engine.
    // Allied hero non-HP-removal spell damage (Oracle Purifying Flames): triggers Admiral's Rum
    // on live Dota 7029 (true, absorbing 18% of the hit).
    let (mut s, [kunkka, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(10),
        Seat::rad(HeroId::ORACLE)
            .offset(0, 200)
            .level(7)
            .learn(Ab::PURIFYING_FLAMES, 1),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // Control: enemy lane creep hit below 65% HP does NOT trigger Rum.
    let creep = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(100));
    s.set_hp(kunkka, 660);
    s.unit(creep).attack(kunkka).until_hit_on(kunkka);
    s.unit(creep).stop();
    s.advance(100.ms());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();
    s.hero(kunkka).destroy(creep);

    // Allied hero spell damage (Oracle Purifying Flames): triggers Admiral's Rum on live Dota 7029!
    s.set_hp(kunkka, 660);
    s.hero(ally)
        .cast_on(Ab::PURIFYING_FLAMES, kunkka)
        .until_damage_on(kunkka);
    s.advance(100.ms());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
}

#[test]
fn admirals_rum_stays_ready_and_keeps_stronger_ghostship_rum_when_damaged_below_65pct() {
    // Ghostship Rum grants 2x Admiral's Rum (36% absorb, 10s duration, +18.5% MS at L6).
    // Taking heavy enemy spell damage below 65% HP during Ghostship Rum keeps Ghostship Rum
    // and leaves Admiral's Rum off cooldown!
    let (mut s, [kunkka, lion]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(6)
            .learn(Ab::GHOSTSHIP, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_offset(0, 650))
        .until_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
    // L6 Ghostship Rum MS = 315 * (1 + 2 * 0.0925) = 315 * 1.185 = 373.275!
    s.observe(kunkka).move_speed.assert_ratio(
        14931,
        40,
        "L6 Ghostship Rum MS 315 * 1.185 = 373.275",
    );

    // Heavy Finger of Death drops Kunkka well below 65% HP -> Admiral's Rum stays ready (0s CD) & MS stays 373.275!
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, kunkka)
        .until_damage_on(kunkka);
    s.advance(100.ms());
    s.observe(kunkka)
        .ability(Ab::ADMIRALS_RUM)
        .cooldown
        .assert_eq(0.s());
    s.observe(kunkka)
        .move_speed
        .assert_ratio(14931, 40, "Stronger Ghostship Rum MS preserved");
}

#[test]
fn kunkka_manta_illusion_does_not_trigger_tidebringer_cleave() {
    let (mut s, [kunkka, lion]) = kk_vs(HeroId::LION, 140, 10, &[(Ab::TIDEBRINGER, 4)]);
    s.hero(kunkka).item(ItemId::MANTA);
    s.hero(lion).item(ItemId::HEART);
    let behind = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(320));
    s.unit(behind).hold();
    s.advance(100.ms());

    s.hero(kunkka).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(kunkka, 0);
    let ill1 = s.illusion(kunkka, 1);
    s.hero(kunkka).destroy(ill1);
    s.hero(kunkka).at(arena_east(-250)).hold();
    s.unit(ill0).hold();

    let m = s.checkpoint();
    s.unit(ill0).attack(lion).until_hit_on(lion);
    s.unit(ill0).stop();
    s.advance(100.ms());
    s.observe_damage_since(m, behind)
        .by_ability(Ab::TIDEBRINGER)
        .assert_eq(0);
}

/// "Damage that would reduce Kunkka below 65% threshold causes him to douse himself with The
/// Admiral's Rum, receiving a delayed reaction to 18% of incoming damage": the blow that brings
/// the rum is the first it takes its share of.
#[test]
#[ignore = "pv3 RED: Admiral's Rum absorbs nothing of the blow that brings it"]
fn admirals_rum_absorbs_its_share_of_the_blow_that_brings_it() {
    let (mut s, [kunkka, foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(10),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .build();
    let first = s.checkpoint();
    s.hero(foe).hit(kunkka, 100, DamageKind::Pure);
    s.advance(66.ms());
    // Controls: a blow that leaves him above 65% is taken whole, and brings no rum.
    s.observe_damage_since(first, kunkka)
        .total()
        .assert_in(Interval::data("100 pure", 99..=101));
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_false();
    s.set_hp(kunkka, 700);
    let second = s.checkpoint();
    s.hero(foe).hit(kunkka, 300, DamageKind::Pure);
    s.advance(66.ms());
    s.observe(kunkka)
        .has_effect(Ef::GHOSTSHIP_RUM_ABSORB)
        .assert_true();
    s.observe_damage_since(second, kunkka)
        .total()
        .assert_in(Interval::data("300 pure less 18%", 245..=247));
}

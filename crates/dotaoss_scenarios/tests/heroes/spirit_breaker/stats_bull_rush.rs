//! Base stats, per-level growth, Q16.16 precision, Manta illusion, and Empowering Haste
//! innate (`spirit_breaker_bull_rush`, Dota 7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, StatusFlags as Sf, TalentSlot, Team,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_offset};

use super::fx;

#[test]
fn spirit_breaker_base_stats_level_1_per_level_growth_l10l_armor_and_manta_illusion() {
    // Base: Strength, STR 28 + 3.3, AGI 17 + 1.7, INT 14 + 1.8, base armor 1, dmg 34..44 (mid 39),
    // MS 295, attack range 170.
    // L1: HP 200+28*20=760, MP 75+14*12=243, DMG 39+28=67, ARM 1+17/6=3.833333.
    // L6: HP 1080, MP 351, DMG 83.
    // L10: HP 1340, MP 435, DMG 96.
    // L11 + L10L (+4 armor): HP 1420, MP 459, DMG 99, ARM 1+34/6+4=10.666667.
    // L20: HP 2000, MP 651, DMG 129.
    // L30: HP 2660, MP 867, DMG 162.
    let (mut s, [sb, _]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(sb).max_hp.assert_eq(760);
    s.observe(sb).max_mana.assert_eq(243);
    s.observe(sb).move_speed.assert_eq(fx(295));
    s.observe(sb).attack_damage.assert_eq(67);
    s.observe(sb).armor.assert_eq(Fixed::from_ratio(23, 6));
    s.observe(sb).ability(Ab::BULL_RUSH).level.assert_eq(1);
    s.observe(sb)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .level
        .assert_eq(0);

    s.hero(sb).level(6);
    s.advance(100.ms());
    s.observe(sb).max_hp.assert_eq(1080);
    s.observe(sb).max_mana.assert_eq(351);
    s.observe(sb).attack_damage.assert_eq(83);

    s.hero(sb).level(10);
    s.advance(100.ms());
    s.observe(sb).max_hp.assert_eq(1340);
    s.observe(sb).max_mana.assert_eq(435);
    s.observe(sb).attack_damage.assert_eq(96);

    // L10L (+4 armor); check at L11 where 17 + 10*1.7 = 34.0 exact AGI (1 + 34/6 + 4 = 10.666667).
    s.hero(sb).level(11).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(sb).max_hp.assert_eq(1420);
    s.observe(sb).max_mana.assert_eq(459);
    s.observe(sb).attack_damage.assert_eq(99);
    s.observe(sb).armor.assert_eq(Fixed::from_ratio(64, 6));

    s.hero(sb).level(20);
    s.advance(100.ms());
    s.observe(sb).max_hp.assert_eq(2000);
    s.observe(sb).max_mana.assert_eq(651);
    s.observe(sb).attack_damage.assert_eq(129);

    s.hero(sb).level(30);
    s.advance(100.ms());
    s.observe(sb).max_hp.assert_eq(2660);
    s.observe(sb).max_mana.assert_eq(867);
    s.observe(sb).attack_damage.assert_eq(162);

    // Manta Style (+10 STR/INT, +26 AGI, +6% MS): illusion inherits base STR damage + MS.
    s.hero(sb).item("item_manta").refresh();
    s.advance(100.ms());
    s.hero(sb).use_item("item_manta").until_cast();
    s.advance(250.ms());
    s.observe(s.illusion(sb, 0))
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 106, 100));
    // L30 base dmg 39 + STR 123 + Manta 10 STR = 172.
    s.observe(s.illusion(sb, 0)).attack_damage.assert_eq(172);
}

#[test]
#[ignore = "pv3 RED: Q16.16 1.7 AGI gain truncates L20/L30 armor to 9.21664 / 12.04997 in dotaoss vs live Dota 7029 9.216667 / 12.050000 (L1 control=3.833333 matches)"]
fn spirit_breaker_exact_l10_l20_l30_armor_q16_precision() {
    // Q16.16 truncation of 1.7 AGI/lvl:
    // L10: exact 1 + 32.3/6 = 6.383333 (live 6.383333 vs dotaoss 6.38331).
    // L20: exact 1 + 49.3/6 = 9.216667 (live 9.216667 vs dotaoss 9.21664).
    // L30: exact 1 + 66.3/6 = 12.050000 (live 12.050000 vs dotaoss 12.04997).
    let (mut s, [sb, _]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // L1 control matches in both engines.
    s.observe(sb).armor.assert_eq(Fixed::from_ratio(23, 6));

    s.hero(sb).level(10);
    s.advance(100.ms());
    // 6.383333 in Q16.16 = 418338.1 -> bracket [418337, 418339] excludes dotaoss 418336.
    s.observe(sb).armor.assert_in(Interval::data(
        "L10 Spirit Breaker exact armor 1+32.3/6 = 6.383333 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(418_337)..=Fixed::from_raw(418_339),
    ));

    s.hero(sb).level(20);
    s.advance(100.ms());
    // 9.216667 in Q16.16 = 604023.4 -> bracket [604023, 604025] excludes dotaoss 604022.
    s.observe(sb).armor.assert_in(Interval::data(
        "L20 Spirit Breaker exact armor 1+49.3/6 = 9.216667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(604_023)..=Fixed::from_raw(604_025),
    ));

    s.hero(sb).level(30);
    s.advance(100.ms());
    // 12.05 in Q16.16 = 789708.8 -> bracket [789708, 789710] excludes dotaoss 789707.
    s.observe(sb).armor.assert_in(Interval::data(
        "L30 Spirit Breaker exact armor 1+66.3/6 = 12.050000 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(789_708)..=Fixed::from_raw(789_710),
    ));
}

#[test]
fn empowering_haste_bull_rush_abyssal_stun_stack_duration_l20r_and_break() {
    // Empowering Haste (bull_rush innate): stunning a hero grants +8% MS for 2s (+16% with L20R),
    // stunning a creep grants +2% MS for 1s (+4% with L20R), disabled by Break (Silver Edge).
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(1)
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::AXE).east(110).level(15),
    ])
    .passive()
    .build();

    s.observe(sb).move_speed.assert_eq(fx(295));

    // Hero stun via Abyssal Blade -> +8% MS (295 * 1.08 = 318.6) for 2s (mid-beat 1.0s, expired 2.4s).
    s.hero(sb).use_item_on("item_abyssal_blade", foe);
    s.wait_status(foe, Sf::STUNNED);
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 108, 100));
    s.advance(1.s());
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();
    s.advance(1.4.s());
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_false();
    s.observe(sb).move_speed.assert_eq(fx(295));

    // Creep stun via Abyssal Blade -> +2% MS (295 * 1.02 = 300.9) for 1s.
    s.hero(sb).refresh();
    let creep = s.spawn_demo_melee_creep(sb, Team::Dire, arena_offset(0, 110));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(sb).use_item_on("item_abyssal_blade", creep);
    s.wait_status(creep, Sf::STUNNED);
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 102, 100));
    s.advance(1.3.s());
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_false();

    // L20R (+8% hero / +2% creep MS -> +16% hero MS = 342.2).
    s.hero(sb)
        .level(20)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    s.hero(sb).use_item_on("item_abyssal_blade", foe);
    s.wait_status(foe, Sf::STUNNED);
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 116, 100));
    s.advance(2.4.s());
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_false();

    // Break (Silver Edge) disables Empowering Haste procs on stun.
    s.hero(sb).refresh();
    s.hero(foe).refresh();
    s.apply_silver_edge_break(sb);
    s.observe(sb).broken.assert_true();

    s.hero(sb).use_item_on("item_abyssal_blade", foe);
    s.wait_status(foe, Sf::STUNNED);
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_false();
    s.observe(sb).move_speed.assert_eq(fx(295));
}

#[test]
#[ignore = "pv3 RED: Empowering Haste (bull_rush) is removed by basic dispel (Oracle Fortune's End) on live Dota 7029 (has_effect=false, MS=295) vs kept in dotaoss (has_effect=true, MS=318.6; undispeled +1.0s and rooted hit controls pass)"]
fn empowering_haste_bull_rush_is_removed_by_basic_dispel() {
    // In Dota 7.42a build 7029, Oracle's Fortune's End (basic dispel) removes
    // `modifier_spirit_breaker_bull_rush` immediately upon impact, whereas dotaoss keeps it.
    let (mut s, [sb, foe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(1)
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::AXE).east(110).level(15),
        Seat::dire(HeroId::ORACLE)
            .east(350)
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
    ])
    .passive()
    .build();

    // Control: undispeled hero stun keeps BULL_RUSH active past 1.0s (full duration 2.0s).
    s.hero(sb).use_item_on("item_abyssal_blade", foe);
    s.wait_status(foe, Sf::STUNNED);
    s.advance(1.s());
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 108, 100));
    s.advance(1.4.s());
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_false();

    // With basic dispel (Oracle Fortune's End; `.until_cast()` ensures 0.3s cast point finishes):
    // projectile hits SB (rooted=true control) within ~0.8s and dispels BULL_RUSH on live 7029!
    s.hero(sb).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    s.hero(sb).use_item_on("item_abyssal_blade", foe);
    s.wait_status(foe, Sf::STUNNED);
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, sb).until_cast();
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.wait_status(sb, Sf::ROOTED);
    s.observe(sb).rooted.assert_true();
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_false();
    s.observe(sb).move_speed.assert_eq(fx(295));
}

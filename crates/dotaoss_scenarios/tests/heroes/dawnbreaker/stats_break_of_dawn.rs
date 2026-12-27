//! Base stats, level growth, and Break of Dawn innate (`dawnbreaker_break_of_dawn`) tests
//! for Dawnbreaker (`npc_dota_hero_dawnbreaker`).

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{db_night_vs_lina, fx};

#[test]
fn dawnbreaker_base_stats_l1_to_l30_at_night() {
    // Dota 7.42a build 7029 (Strength primary), tested at Night so Break of Dawn is inactive:
    // STR 25 (+3.4), AGI 14 (+1.7), INT 20 (+2.0), base armor 2, dmg 30..34 (avg 32 + STR), MS 300.
    // L1:  STR 25    -> 700 HP,  AGI 14 -> armor 2 + 14/6 = 13/3 (4.3333), INT 20 -> 315 Mana, avg dmg 57.
    // L10: STR 55.6  -> 1300 HP, INT 38 -> 531 Mana, avg dmg 87.
    // L30: STR 123.6 -> 2660 HP, INT 78 -> 1011 Mana, avg dmg 155.
    let (mut s, [db, _]) = db_night_vs_lina(1, &[], 500);
    s.advance(100.ms());

    s.observe(db).max_hp.assert_eq(700);
    s.observe(db).max_mana.assert_eq(315);
    s.observe(db).move_speed.assert_eq(fx(300));
    s.observe(db)
        .armor
        .assert_ratio(13, 3, "L1 Dawnbreaker armor = 2 + 14/6");
    s.observe(db).attack_damage.assert_eq(57);

    s.hero(db).level(10);
    s.advance(100.ms());
    s.observe(db).max_hp.assert_eq(1300);
    s.observe(db).max_mana.assert_eq(531);
    s.observe(db).attack_damage.assert_eq(87);

    s.hero(db).level(30);
    s.advance(100.ms());
    s.observe(db).max_hp.assert_eq(2660);
    s.observe(db).max_mana.assert_eq(1011);
    s.observe(db).attack_damage.assert_eq(155);
}

#[test]
fn dawnbreaker_break_of_dawn_innate_level_is_1_at_spawn() {
    let (s, [db, _]) = db_night_vs_lina(1, &[], 500);
    // In-test controls passing in both engines.
    s.observe(db).max_hp.assert_eq(700);
    s.observe(db).ability(Ab::STARBREAKER).level.assert_eq(0);
    // Live Dota 7029 reports innate level 1; dotaoss reports 0.
    s.observe(db).ability(Ab::BREAK_OF_DAWN).level.assert_eq(1);
}

#[test]
fn break_of_dawn_solar_guardian_forced_day_damage_amp_and_break() {
    // At Night, Break of Dawn grants 0% bonus (L10 DB avg dmg = 87).
    // Casting Solar Guardian forces daytime for 6s -> Break of Dawn grants full bonus
    // (`max_dmg_pct`: 8% + 1%/level -> L10 = +17..18% -> avg dmg 102).
    // Under Break: Break of Dawn damage bonus is suppressed back to 87.
    // After 6s forced daytime expires: reverts to 87.
    let (mut s, [db, _ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::SOLAR_GUARDIAN, 1),
        Seat::rad(HeroId::SVEN)
            .offset(250, 0)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(450)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // Control at Night: Break of Dawn bonus inactive -> avg dmg = 87.
    s.observe(db).attack_damage.assert_eq(87);

    // Cast Solar Guardian onto ally (250u east) -> forces daytime for 6s -> Break of Dawn activates!
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(250));
    s.advance(300.ms());
    s.hero(db).stop();
    s.advance(100.ms());
    s.observe(db).attack_damage.assert_in(Interval::data(
        "L10 Break of Dawn dmg bonus (~102)",
        101..=104,
    ));

    // Break suppresses Break of Dawn damage bonus back to 87!
    s.hero(foe).control(db, ControlKind::Break, 2.s());
    s.advance(150.ms());
    s.observe(db).attack_damage.assert_eq(87);
    s.wait_status_end(db, StatusFlags::BROKEN);

    // Wait for forced daytime to end -> reverts to Night (87 dmg) and leaves clean Night state.
    s.advance(7.0.s());
    s.observe(db).attack_damage.assert_eq(87);
}

#[test]
fn break_of_dawn_scepter_heal_amp_boosts_solar_guardian_ally_heal() {
    // Both casts happen in daylight, so only the Scepter differs: 2 R1 pulses (45 + 45) plus Sven's
    // ~3 HP of regen heal 93; Scepter Break of Dawn turns its day damage bonus (17-18% at L10, as
    // `break_of_dawn_solar_guardian_forced_day_damage_amp_and_break` measures) into heal amp:
    // 90 * 1.17..=1.18 + ~3 regen = 108..=110 (live Dota 7029 logs 108 and 110; 100-101 at night,
    // where only the pulse after Solar Guardian's own dawn is amplified).
    let (mut s, [db, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::SOLAR_GUARDIAN, 1),
        Seat::rad(HeroId::SVEN)
            .offset(250, 0)
            .item("item_vitality_booster"),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: without Scepter, 2 R1 day pulses heal 93.
    s.set_hp(ally, 300);
    s.advance(100.ms());
    let hp_no_scep = s.observe(ally).hp;
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(250));
    s.advance(750.ms());
    s.hero(db).stop();
    (s.observe(ally).hp - hp_no_scep).assert_in(Interval::data(
        "Control: non-Scepter 2 R1 Solar Guardian day pulses (45 + 45 + ~3 regen)",
        91..=95,
    ));

    // With Scepter in daylight the 2 pulses gain 18% (110).
    s.advance(8.5.s());
    s.hero(db)
        .scepter()
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.set_hp(ally, 300);
    s.advance(100.ms());
    let hp_scep = s.observe(ally).hp;
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(250));
    s.advance(750.ms());
    s.hero(db).stop();
    (s.observe(ally).hp - hp_scep).assert_in(Interval::data(
        "Scepter Break of Dawn 17-18% heal amp on 2 R1 day pulses (90 * 1.17..=1.18 + ~3 regen)",
        107..=113,
    ));
    s.advance(9.0.s());
}

#[test]
#[ignore = "pv3 RED: Manta illusions do not inherit Break of Dawn daytime bonus attack damage (live act: illusion attack_damage=140; dotaoss SOFT: attack_damage=114)"]
fn break_of_dawn_daytime_damage_is_inherited_by_manta_illusions() {
    // Break of Dawn grants bonus attack damage during daytime to both Dawnbreaker and her Manta
    // illusions (at L15 with Manta +10 STR: bare night base dmg = 114, day bonus ~+23% -> ~140).
    let (mut s, [db, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER).level(15).item("item_manta"),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .day()
    .passive()
    .build();
    s.advance(200.ms());

    // Control: hero Dawnbreaker receives Break of Dawn daytime bonus damage (~140, vs 114 at night).
    s.observe(db).attack_damage.assert_in(Interval::data(
        "L15 Dawnbreaker + Manta daytime damage with Break of Dawn",
        136..=144,
    ));

    // Cast Manta: illusion inherits Break of Dawn daytime bonus damage as well.
    s.hero(db).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(db, 0);
    s.observe(ill).attack_damage.assert_in(Interval::data(
        "L15 Dawnbreaker Manta illusion daytime damage with Break of Dawn",
        136..=144,
    ));
}

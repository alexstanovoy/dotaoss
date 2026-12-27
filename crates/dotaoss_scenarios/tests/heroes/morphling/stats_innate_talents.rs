//! Base stats, level growth, Ebb and Flow innate, Break, and stat talents for Morphling.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn morphling_base_stats_growth_ebb_and_flow_break_and_stat_talents() {
    // Morphling 7.42a (Agility): STR 16 (+2.8), AGI 33 (+4.2), INT 19 (+2.0), base armor -1,
    // base dmg 12..21 (avg 16.5 + 33 AGI = 49.5), range 350, MS 285.
    // Ebb and Flow Innate (breakable):
    //   +0.25 attack range / AGI, +0.15 MS / AGI (L1: 285 + 4.95 = 289.95),
    //   +0.25 cast range / STR, +0.25% slow resist / STR.
    // L1: HP 200 + 320 = 520, Mana 75 + 228 = 303, Armor -1 + 33/6 = 4.5.
    // Stat talents:
    //   L10R (`TalentSlot::of::<1>()`): +15% Magic Resistance
    //   L15L (`TalentSlot::of::<2>()`): +75 Attack Range
    //   L20L (`TalentSlot::of::<4>()`): +15 Agility (+2.5 armor, +15 dmg, +2.25 MS via Ebb & Flow)
    //   L25L (`TalentSlot::of::<6>()`): +35 Strength (+700 HP)
    let (mut s, [morph, nyx, cm]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .east(120)
            .skills(&[(Ab::VENDETTA, 1)]),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .level(7)
            .east(450)
            .skills(&[(Ab::CRYSTAL_NOVA, 4)]),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(520);
    s.observe(morph).max_mana.assert_eq(303);
    s.observe(morph).armor.assert_in(Interval::data(
        "L1 Morphling armor -1 + 33/6 = 4.5",
        Fixed::from_ratio(448, 100)..=Fixed::from_ratio(452, 100),
    ));
    s.observe(morph).attack_damage.assert_in(Interval::data(
        "L1 Morphling avg dmg 16.5 + 33 = 49.5",
        49..=50,
    ));
    s.observe(morph).move_speed.assert_in(Interval::data(
        "L1 Ebb & Flow MS: 285 + 0.15 * 33 = 289.95",
        Fixed::from_ratio(2895, 10)..=Fixed::from_ratio(2905, 10),
    ));

    // Break via Nyx Vendetta (4s pure Break, 0 slow) suppresses Ebb & Flow -> MS drops to 285.0!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(morph).until_hit_on(morph);
    s.hero(nyx).stop();
    s.observe(morph).move_speed.assert_eq(fx(285));
    s.advance(4.2.s());
    s.observe(morph).move_speed.assert_in(Interval::data(
        "Ebb & Flow MS returns after Break expires",
        Fixed::from_ratio(2895, 10)..=Fixed::from_ratio(2905, 10),
    ));

    // L10R (+15% Magic Resistance): test with Crystal Nova R4 (260 Magical):
    // At L25 (INT = 19 + 24*2 = 67 -> base MR = 25 + 67*0.125 = 33.375% -> 260 * 0.66625 = 173.2).
    // With L10R (+15% multiplicative MR -> 1 - 0.66625 * 0.85 = 43.37% -> 260 * 0.56631 = 147.2)!
    s.hero(morph).level(25).refresh_hero(true, true);
    let m_base = s.checkpoint();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_base, morph)
        .by_ability(Ab::CRYSTAL_NOVA)
        .assert_in(Interval::data(
            "L25 base MR (33.375%): 260 * 0.66625 = 173.2",
            171..=176,
        ));

    // Also verify L25 slow resist from STR (STR = 16 + 24*2.8 = 83.2 -> 20.8% slow resist)!
    s.hero(morph).talent(TalentSlot::of::<1>());
    s.hero(cm).refresh_hero(true, true);
    let m_mr = s.checkpoint();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_mr, morph)
        .by_ability(Ab::CRYSTAL_NOVA)
        .assert_in(Interval::data(
            "L25 + L10R +15% MR: 260 * 0.5663 = 147.2",
            145..=150,
        ));

    // L20L (+15 AGI -> avg dmg 150 -> 165) & L25L (+35 STR -> max_hp 1860 -> 2560)!
    // L25: STR = 16 + 24*2.8 = 83.2 (max_hp = 200 + 83*20 = 1860); AGI = 33 + 24*4.2 = 133.8 (avg dmg = 16.5 + 133 = 149..151).
    s.advance(4.6.s());
    s.observe(morph).max_hp.assert_eq(1860);
    s.observe(morph)
        .attack_damage
        .assert_in(Interval::data("L25 base avg dmg = 149..151", 149..=151));
    s.hero(morph).talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(morph).attack_damage.assert_in(Interval::data(
        "L20L +15 AGI raises L25 avg dmg to 164..166",
        164..=166,
    ));
    s.hero(morph).talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(2560);

    // L15L (+75 attack range): verify Morphling can attack a foe at 440u without moving after L15L!
    // L25 AGI = 33 + 24*4.2 + 15 = 148.8 -> Ebb&Flow +37.2 -> range 387.2; +L15L 75 -> 462.2!
    s.hero(morph).talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.hero(morph).attack(cm).until_hit_on(cm);
    s.hero(morph).stop();
    s.observe(morph).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "L15L +75 range hits CM at 450u without walking",
            fx(0)..=fx(5),
        ),
    );
}

#[test]
fn morphling_exact_str_agi_growth_at_l6_l11_and_l21() {
    // Probes fractional STR (+2.8) and AGI (+4.2) growth at exact integer milestones L6, L11, L21!
    // L6:  STR 30 (HP 800),  AGI 54 (armor 8.0),  INT 29 (Mana 423)
    // L11: STR 44 (HP 1080), AGI 75 (armor 11.5), INT 39 (Mana 543)
    // L21: STR 72 (HP 1640), AGI 117 (armor 18.5), INT 59 (Mana 783)
    let (mut s, [morph, _]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    // Control: L1 exact stats (HP 520, Mana 303).
    s.observe(morph).max_hp.assert_eq(520);
    s.observe(morph).max_mana.assert_eq(303);

    s.hero(morph).level(6);
    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(800);
    s.observe(morph).max_mana.assert_eq(423);
    s.observe(morph).armor.assert_in(Interval::data(
        "L6 Morphling armor = 8.0",
        Fixed::from_ratio(798, 100)..=Fixed::from_ratio(802, 100),
    ));

    s.hero(morph).level(11);
    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(1080);
    s.observe(morph).max_mana.assert_eq(543);
    s.observe(morph).armor.assert_in(Interval::data(
        "L11 Morphling armor = 11.5",
        Fixed::from_ratio(1148, 100)..=Fixed::from_ratio(1152, 100),
    ));

    s.hero(morph).level(21);
    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(1640);
    s.observe(morph).max_mana.assert_eq(783);
    s.observe(morph).armor.assert_in(Interval::data(
        "L21 Morphling armor = 18.5",
        Fixed::from_ratio(1848, 100)..=Fixed::from_ratio(1852, 100),
    ));
}

#[test]
fn morphling_ebb_and_flow_innate_reports_level_1_at_spawn() {
    // Live Dota 7029 PASS: `morphling_ebb_and_flow` innate reports level 1 at L1 spawn.
    // dotaoss FAIL: reports `ability_level.morphling_ebb_and_flow == 0` (in-test control: max_hp == 520).
    let (mut s, [morph, _]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(520);
    s.observe(morph)
        .ability(Ab::EBB_AND_FLOW)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Ebb and Flow agility move speed is added after percentage bonuses instead of before (live act 338.217; dotaoss 335.97)"]
fn ebb_and_flow_move_speed_scales_with_percentage_bonuses() {
    // Ebb and Flow's +0.15 MS per Agility is added BEFORE percentage move-speed bonuses
    // (Sange and Yasha +10% MS, +16 AGI).
    // L25 Morphling: base MS 285, AGI = 133.8 -> bare MS = 285 + 0.15*133.8 = 305.07.
    // With Sange and Yasha (AGI = 149.8 -> +22.47):
    //   before %: (285 + 22.47) * 1.10 = 338.217
    //   after  %: 285 * 1.10 + 22.47   = 335.97
    let (mut s, [morph, _]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(25),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: bare L25 Ebb and Flow MS = 305.07 in both engines.
    s.observe(morph).move_speed.assert_in(Interval::data(
        "Control: L25 bare Ebb & Flow MS = 285 + 0.15*133.8 = 305.07",
        Fixed::from_ratio(30500, 100)..=Fixed::from_ratio(30515, 100),
    ));

    s.hero(morph).item("item_sange_and_yasha");
    s.advance(100.ms());
    s.observe(morph).move_speed.assert_in(Interval::data(
        "(285 + 0.15*149.8) * 1.10 = 338.217",
        Fixed::from_ratio(33815, 100)..=Fixed::from_ratio(33830, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: Ebb and Flow agility move speed is applied after the 550 standard move speed cap (live act 550.0; dotaoss 572.47)"]
fn ebb_and_flow_move_speed_obeys_the_550_speed_cap() {
    // Ebb and Flow's +0.15 MS per Agility obeys the 550 standard move-speed cap instead of
    // stacking on top of 550.
    let (mut s, [morph, _]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(25),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: bare L25 Ebb and Flow MS = 305.07 (> 285) in both engines.
    s.observe(morph).move_speed.assert_in(Interval::data(
        "Control: L25 bare Ebb & Flow MS = 305.07",
        Fixed::from_ratio(30500, 100)..=Fixed::from_ratio(30515, 100),
    ));

    // Travel Boots 2 (+110) + Wind Waker (+30) + Eul's (+20) + Sange and Yasha (+10%) + Drums active (+13%):
    // uncapped (285 + 110 + 30 + 20 + 22.47) * 1.23 = 575 -> capped at exactly 550.0.
    s.hero(morph)
        .item("item_travel_boots_2")
        .item("item_wind_waker")
        .item("item_cyclone")
        .item("item_sange_and_yasha")
        .item("item_ancient_janggo");
    s.advance(100.ms());
    s.hero(morph).use_item("item_ancient_janggo").until_cast();
    s.advance(100.ms());
    s.observe(morph).move_speed.assert_in(Interval::data(
        "550 move speed cap (live 550.0)",
        Fixed::from_ratio(54990, 100)..=Fixed::from_ratio(55010, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: Ebb and Flow strength slow resistance is written after slowed move speed is derived (live act 212.863; dotaoss 162.57)"]
fn ebb_and_flow_strength_slow_resistance_reduces_movement_slows() {
    // Ebb and Flow grants +0.25% slow resistance per point of Strength, reducing incoming
    // movement slows (Crystal Nova R4 -50% MS slow).
    // L25 Morphling + L25L (+35 STR) + Heart (+40 STR):
    //   STR = 83.2 + 35 + 40 = 158.2 -> 39.55% slow resist -> effective slow = 50% * (1 - 0.3955) = 30.225%.
    //   AGI = 133.8 -> pre-slow MS = 305.07 -> slowed MS = 305.07 * (1 - 0.30225) = ~212.86.
    let (mut s, [morph, cm]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(25)
            .talent(TalentSlot::of::<6>())
            .item("item_heart"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(450)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: pre-slow MS = 305.07 in both engines.
    s.observe(morph).move_speed.assert_in(Interval::data(
        "Control: pre-slow L25 Ebb & Flow MS = 305.07",
        Fixed::from_ratio(30500, 100)..=Fixed::from_ratio(30515, 100),
    ));

    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    s.observe(morph).move_speed.assert_in(Interval::data(
        "Slowed MS with 158.2 STR slow resist (~212.9)",
        Fixed::from_ratio(21100, 100)..=Fixed::from_ratio(21500, 100),
    ));
}

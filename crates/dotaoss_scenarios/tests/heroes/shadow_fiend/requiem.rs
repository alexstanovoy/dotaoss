//! Requiem of Souls (R) tests for Shadow Fiend:
//! - Ranks 1..=3 mana (150/175/200), CD (120/110/100s), 1.67s cast point, phased during windup,
//!   0 souls deals 0 yet spends CD/mana, keeps souls on cast, single-line fear (1.2/1.5/1.8s + L20L +0.5s)
//!   & slow (-20/-25/-30%), basic dispel, BKB blocks fear/slow & reduces Magical damage,
//!   Kaya drop mid-flight check, Scepter (-30s CD, return lines + heal), and death release without fear.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    effect,
};

use dotaoss_scenarios::helpers::{assert_dealt, fx, mark_at};

#[test]
fn requiem_ranks_1_to_3_phased_windup_zero_souls_fear_slow_l20l_bkb_dispel_and_kaya_drop() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(20)
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(18)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. 0 souls: Requiem still casts (phased during 1.67s windup!), spends R1 120s CD, deals 0!
    s.hero(sf).learn(Ab::REQUIEM, 1).refresh_hero(true, true);
    let m0 = s.checkpoint();
    s.hero(sf).cast(Ab::REQUIEM);
    s.advance(500.ms());
    s.observe(sf).phased.assert_true();
    s.advance(1.5.s());
    s.observe(sf)
        .ability(Ab::REQUIEM)
        .cooldown
        .assert_in(Interval::data("R1 Requiem 120s CD", 118.5.s()..=120.0.s()));
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::REQUIEM)
        .assert_eq(0);

    // Gather 4 souls by killing 4 lane creeps naturally (4 lines = 0, 90, 180, 270 deg; due east hits 350u!).
    for _ in 0..4 {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(200));
        s.advance(100.ms());
        s.hero(sf)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON_5, c)
            .until_cast();
        s.advance(150.ms());
    }

    // Ranks 1..=3 single east line on L18 Pudge (~29.8% MR -> 0.702 mult):
    // 80 / 120 / 160 raw -> ~56 / 84 / 112; CD 120 / 110 / 100s!
    for (rank_up, cd_secs, dmg_lo, dmg_hi) in [
        (false, 120u64, 52, 62),
        (true, 110, 79, 90),
        (true, 100, 106, 120),
    ] {
        if rank_up {
            s.hero(sf).learn(Ab::REQUIEM, 1);
        }
        s.hero(foe).at(arena_east(350)).hold();
        s.dispel(foe, false, false);
        s.hero(sf).at(ARENA_WEST).hold().refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(sf).cast(Ab::REQUIEM).until_cast();
        s.observe(sf)
            .ability(Ab::REQUIEM)
            .cooldown
            .assert_in(Interval::data(
                "Requiem rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.advance(650.ms());
        s.observe(foe).has_effect(Ef::FEARED).assert_true();
        s.observe(foe).has_effect(Ef::REQUIEM_SLOW).assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::REQUIEM)
            .assert_in(Interval::data(
                "Requiem single line damage",
                dmg_lo..=dmg_hi,
            ));
        // Basic dispel removes fear & slow!
        s.dispel(foe, false, false);
        s.observe(foe).has_effect(Ef::FEARED).assert_false();
        s.observe(foe).has_effect(Ef::REQUIEM_SLOW).assert_false();
    }

    // L20L (+0.5s fear -> 1.8 + 0.5 = 2.3s at R3 on 1 line): hits at t~0.28s, so at t=2.30s (~2.02s elapsed,
    // strictly >1.8s base and <2.3s L20L) still feared, and expired by t=2.85s!
    s.hero(sf)
        .talent(TalentSlot::of::<4>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(350)).hold();
    s.hero(sf).cast(Ab::REQUIEM).until_cast();
    s.advance(650.ms());
    s.observe(foe).has_effect(Ef::FEARED).assert_true();
    s.advance(1.65.s());
    s.observe(foe).has_effect(Ef::FEARED).assert_true();
    s.advance(0.65.s());
    s.observe(foe).has_effect(Ef::FEARED).assert_false();

    // BKB blocks Requiem fear movement & MS slow (dormant modifiers attach), and reduces Magical damage by 60% (~45)!
    s.hero(foe)
        .at(arena_east(350))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(sf).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(sf).cast(Ab::REQUIEM).until_cast();
    s.advance(650.ms());
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.observe(foe).pos.assert_within(
        arena_east(350),
        Interval::data(
            "BKB blocks Requiem fear movement",
            Fixed::ZERO..=Fixed::from_int(5),
        ),
    );
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::REQUIEM)
        .assert_in(Interval::data("R3 Requiem line vs BKB (~45)", 40..=52));
}

#[test]
fn requiem_kaya_drop_mid_flight_uses_current_spell_amp() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(18)
            .learn(Ab::REQUIEM, 3)
            .item(ItemId::DAGON_5)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(700)
            .level(18)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Gather 4 souls so line 0 travels due east to 700u (~0.8s flight at 700 speed).
    for _ in 0..4 {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(200));
        s.advance(100.ms());
        s.hero(sf)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON_5, c)
            .until_cast();
        s.advance(150.ms());
    }

    // Control WITH Kaya held: 160 * 1.08 * 0.702 = ~121 in both engines.
    s.observe(sf).max_mana.assert_eq(1473);
    let m_held = s.checkpoint();
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::REQUIEM)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_held, foe)
        .by_ability(Ab::REQUIEM)
        .assert_in(Interval::data(
            "Control: R3 Requiem with Kaya held (~121)",
            118..=125,
        ));

    // Drop Kaya immediately after cast (before line hits 700u): live deals unamped ~111.
    s.dispel(foe, false, false);
    s.hero(foe).at(arena_east(700)).hold();
    s.hero(sf).refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(sf).cast(Ab::REQUIEM).until_cast();
    s.hero(sf).drop_item(ItemId::KAYA, arena_offset(0, 60));
    s.advance(300.ms());
    // Kaya (+16 INT) has left the inventory before the line reaches Pudge at 700u.
    s.observe(sf).max_mana.assert_eq(1281);
    s.advance(900.ms());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::REQUIEM)
        .assert_in(Interval::data(
            "R3 Requiem after dropping Kaya mid-flight uses current amp (~111)",
            108..=115,
        ));
}

/// Level 18 Scepter Shadow Fiend (R3 Requiem, Dagon 5) facing a tanky Lion, holding `souls`
/// souls gathered by killing lane creeps with Dagon.
fn sf_with_souls_vs_lion(souls: usize) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(18)
            .learn(Ab::REQUIEM, 3)
            .scepter()
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    for _ in 0..souls {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(200));
        s.advance(100.ms());
        s.hero(sf)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON_5, c)
            .until_cast();
        s.advance(150.ms());
    }
    (s, [sf, foe])
}

#[test]
fn requiem_scepter_cd_return_heal_and_death_release_without_fear() {
    let (mut s, [sf, foe]) = sf_with_souls_vs_lion(6);

    // Scepter R3 Requiem: CD = 70s (100 - 30), outward + return hit Lion twice (2 x 105) and heal SF.
    s.hero(sf)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .set_vitals(Some(400), None);
    let m_scep = s.checkpoint();
    s.hero(sf).cast(Ab::REQUIEM).until_cast();
    s.observe(sf)
        .ability(Ab::REQUIEM)
        .cooldown
        .assert_in(Interval::data(
            "Scepter R3 Requiem 70s CD",
            69.5.s()..=70.1.s(),
        ));
    s.advance(2.6.s());
    s.observe_damage_since(m_scep, foe)
        .by_ability(Ab::REQUIEM)
        .assert_eq(210);
    s.observe(sf).hp.assert_in(Interval::data(
        "Return line heals SF + regen (live 593, dotaoss 538; the heal pinned by requiem_scepter_return_heal_uses_raw_line_damage)",
        536..=595,
    ));

    // Death release while Requiem is ON COOLDOWN: Lion at east(80) (clear of SF hull!) kills low-HP SF;
    // the point-blank lines never fear.
    s.dispel(foe, false, false);
    s.hero(foe)
        .at(arena_east(80))
        .hold()
        .refresh_hero(true, true);
    s.hero(sf).set_vitals(Some(10), None);
    let m_die = s.checkpoint();
    s.hero(foe).cast_on(Ab::FINGER_OF_DEATH, sf).until_cast();
    s.advance(500.ms());
    s.observe(sf).alive.assert_false();
    s.observe(foe).has_effect(Ef::FEARED).assert_false();
    s.observe_damage_since(m_die, foe)
        .by_ability(Ab::REQUIEM)
        .assert_in(Interval::data(
            "Death lines hit Lion for 104 each (live 3 lines, dotaoss 2; pinned by requiem_death_release_with_six_souls_fires_three_lines)",
            208..=312,
        ));
}

#[test]
fn requiem_death_release_with_six_souls_fires_three_lines() {
    let (mut s, [sf, foe]) = sf_with_souls_vs_lion(6);
    s.hero(foe)
        .at(arena_east(80))
        .hold()
        .refresh_hero(true, true);
    s.hero(sf).set_vitals(Some(10), None);
    let m = s.checkpoint();
    s.hero(foe).cast_on(Ab::FINGER_OF_DEATH, sf).until_cast();
    s.advance(500.ms());
    // Control: Shadow Fiend dies and his death lines never fear in either engine.
    s.observe(sf).alive.assert_false();
    s.observe(foe).has_effect(Ef::FEARED).assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::REQUIEM)
        .assert_eq(312);
}

#[test]
fn requiem_scepter_return_heal_uses_raw_line_damage() {
    let (mut s, [sf, foe]) = sf_with_souls_vs_lion(6);
    s.hero(sf)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .set_vitals(Some(400), None);
    let m = s.checkpoint();
    s.hero(sf).cast(Ab::REQUIEM).until_cast();
    s.advance(2.6.s());
    // Control: the outward and the returning line each hit Lion for 105 in both engines.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::REQUIEM)
        .assert_eq(210);
    s.observe(sf).hp.assert_in(Interval::data(
        "400 HP + 160 raw-damage return heal + regen (live 593)",
        591..=595,
    ));
}

/// A level 18 Shadow Fiend with Requiem of Souls, who gathers `souls` souls with a Dagon on lane
/// creeps beside him.
fn fiend_with_souls<const N: usize>(
    souls: usize,
    marks: [(i32, i32); N],
) -> (TestServer, SeatHandle, Vec<SeatHandle>) {
    let fiend = Seat::rad(HeroId::SHADOW_FIEND)
        .east(0)
        .level(18)
        .learn(Ab::REQUIEM, 3)
        .item(ItemId::DAGON_5);
    let seats = std::iter::once(fiend).chain(marks.map(mark_at)).collect();
    let (mut s, seats) = TestServer::builder()
        .arena_defaults()
        .passive()
        .seats_vec(seats)
        .build();
    s.advance(100.ms());
    for _ in 0..souls {
        let creep = s.spawn_demo_melee_creep(seats[0], Team::Dire, arena_offset(-200, 0));
        s.advance(100.ms());
        s.hero(seats[0])
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON_5, creep)
            .until_cast();
        s.advance(100.ms());
    }
    s.hero(seats[0]).at(arena_east(0)).refresh_hero(true, true);
    s.advance(100.ms());
    (s, seats[0], seats[1..].to_vec())
}

/// A line of Requiem is 125 units wide to each side as it sets out and 300 at the end, and Dota
/// asks where the middle of a unit stands, not its hull: 300 units out it catches up to 182 to
/// the side, 700 out fewer than 256, 900 out fewer than 294.
#[test]
#[ignore = "pv3 RED: a line of Requiem asks for the middle of a unit (live none at 200 aside; dotaoss adds the hull)"]
fn requiem_line_leaves_a_hero_alone_who_only_reaches_into_it_with_his_hull() {
    let (mut s, fiend, marks) =
        fiend_with_souls(1, [(300, 170), (300, -200), (700, 262), (900, 300)]);
    let each = [(marks[0], 103), (marks[1], 0), (marks[2], 0), (marks[3], 0)];
    assert_dealt(&mut s, fiend, (Ab::REQUIEM, None), 2.s(), each);
}

/// Of the twenty lines of a full Requiem five cross a hero who stands 200 units from Shadow Fiend.
#[test]
#[ignore = "pv3 RED: five lines of a full Requiem cross a hero 200 away (live 515; dotaoss 618)"]
fn requiem_of_twenty_souls_strikes_a_hero_two_hundred_units_off_with_five_lines() {
    let (mut s, fiend, marks) = fiend_with_souls(20, [(0, 200)]);
    let each = [(marks[0], 515)];
    assert_dealt(&mut s, fiend, (Ab::REQUIEM, None), 2.s(), each);
}

/// Nine lines of Requiem frighten for 1.8 seconds and eight times a tenth, and 16% of status
/// resistance leaves 2.184 of these 2.6 seconds: no line loses the rest of a tick on its own.
#[test]
#[ignore = "pv3 RED: the fear of nine lines of Requiem is resisted as a whole (live 2.184 s at 16%; dotaoss cuts each line to whole ticks)"]
fn requiem_fear_of_nine_lines_is_resisted_as_a_whole() {
    let fear = effect("modifier_nevermore_requiem_fear");
    let (mut s, fiend, marks) = fiend_with_souls(20, [(120, 0)]);
    s.hero(marks[0]).item("item_sange_and_yasha");
    s.advance(100.ms());
    s.hero(fiend).cast(Ab::REQUIEM).until_effect(marks[0], fear);
    s.advance(2100.ms());
    s.observe(marks[0]).has_effect(fear).assert_true();
    s.advance(200.ms());
    s.observe(marks[0]).has_effect(fear).assert_false();
}

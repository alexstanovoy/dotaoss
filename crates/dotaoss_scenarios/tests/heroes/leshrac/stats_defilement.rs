//! Base stats (L1–30), L10 talents (+4 Armor, +1.5 Mana Regen), and Defilement innate for Leshrac.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, leshrac_passive_vs_axe};

#[test]
fn leshrac_base_stats_levels_1_to_30_and_l10_talents() {
    // Leshrac 7.42a build 7029 (Intelligence):
    // STR 20 (+2.5), AGI 17 (+2.5), INT 22 (+3.5), base armor 1, base dmg 27..33 (avg 30),
    // base HP 200 (20/STR), base mana 75 (12/INT), MS 325, attack_range 575.
    // All three attribute gains end in .5 -> exact binary float32 across all 30 levels!
    let (mut s, [lesh, _foe]) = leshrac_passive_vs_axe(1, &[], 500);
    s.observe(lesh).move_speed.assert_eq(fx(325));
    s.observe(lesh)
        .ability(Ab::GREATER_LIGHTNING_STORM)
        .level
        .assert_eq(0);

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(lesh).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let sf = (200 + n * 25) / 10;
        let inf = (220 + n * 35) / 10;
        let exp_hp = 200 + sf * 20;
        let exp_mana = 75 + inf * 12;
        let exp_avg_dmg = 30 + inf;
        // armor = 1.0 + (17 + 2.5*n) / 6 = (230 + 25*n) / 60
        let exp_armor_raw = (i64::from(230 + 25 * n) * 65536 / 60) as i32;
        let lo_armor = Fixed {
            raw: exp_armor_raw - 4,
        };
        let hi_armor = Fixed {
            raw: exp_armor_raw + 4,
        };
        s.observe(lesh)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(lesh)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        s.observe(lesh).attack_damage.assert_in(Interval::data(
            "L1-30 INT avg attack_damage",
            exp_avg_dmg..=exp_avg_dmg,
        ));
        s.observe(lesh)
            .armor
            .assert_in(Interval::data("L1-30 AGI armor", lo_armor..=hi_armor));
    }

    // L10L TalentSlot::of::<0>(): +4 Armor (L30 base armor = 1 + 89.5/6 = 15.9167 -> 19.9167).
    s.hero(lesh).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    let l30_plus4_raw = (i64::from(230 + 25 * 29) * 65536 / 60) as i32 + 4 * 65536;
    s.observe(lesh).armor.assert_in(Interval::data(
        "L10L +4 armor at L30",
        Fixed {
            raw: l30_plus4_raw - 4,
        }..=Fixed {
            raw: l30_plus4_raw + 4,
        },
    ));

    // L10R TalentSlot::of::<1>(): +1.5 mana regen (+15 mana over 10s).
    // L30 base mana regen = 0.05 * 123.5 = 6.175/s; with L10R = 7.675/s -> +77 mana in 10s from 50% mana.
    s.hero(lesh).set_pools(100, 50);
    s.advance(100.ms());
    let mp_base_max = 75 + 123 * 12; // 1551 -> 50% = 775
    s.advance(10.s());
    // Bare 10s gain ~62 mana -> ~837
    s.observe(lesh).mana.assert_in(Interval::data(
        "Control: L30 10s mana regen without L10R (~62 from 50%)",
        (mp_base_max / 2 + 57)..=(mp_base_max / 2 + 68),
    ));

    s.hero(lesh)
        .talent(TalentSlot::of::<1>())
        .set_pools(100, 50);
    s.advance(100.ms());
    s.advance(10.s());
    // With L10R +1.5/s -> 10s gain ~77 mana -> ~852
    s.observe(lesh).mana.assert_in(Interval::data(
        "L10R +1.5/s adds +15 mana over 10s (~77 from 50%)",
        (mp_base_max / 2 + 72)..=(mp_base_max / 2 + 83),
    ));
}

#[test]
fn leshrac_defilement_innate_level_is_1_at_spawn() {
    let (s, [lesh, _foe]) = leshrac_passive_vs_axe(1, &[], 500);
    s.observe(lesh).max_hp.assert_eq(600);
    s.observe(lesh).ability(Ab::DEFILEMENT).level.assert_eq(1);
}

#[test]
fn leshrac_defilement_int_aoe_scaling_gleipnir_and_break() {
    // Defilement innate: +0.6 AoE per Intelligence (breakable!).
    // Split Earth R4 base radius = 210.
    // L10 Leshrac INT = floor(22 + 9*3.5) = 53 -> Defilement = floor/float 53 * 0.6 = 31.8 -> radius ~242 (+24 hull = 266).
    // With 2x Mystic Staff (+50 INT -> 103 INT): Defilement = 61.8 -> radius ~272 (+24 hull = 296).
    // With Gleipnir (+60 AoE + 15 INT -> 118 INT -> +70.8 + 60 = +131): radius ~341 (+24 hull = 365).
    // Under Silver Edge Break: Defilement suppressed -> radius back to 210 (+24 hull = 234)!
    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .skills(&[(Ab::SPLIT_EARTH, 4)]),
        Seat::dire(HeroId::AXE)
            .east(280)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::SILVER_EDGE),
    ])
    .passive()
    .build();

    // 1. Bare L10 (radius ~242 + 24 hull = 266u): Split Earth at ARENA_WEST misses Axe at 280u!
    let m0 = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(0))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_eq(0);

    // 2. Add 2x Mystic Staff (+50 INT -> +30 AoE -> radius ~272 + 24 = 296u): NOW hits Axe at 280u!
    s.hero(lesh)
        .item("item_mystic_staff")
        .item("item_mystic_staff")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(0))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "2x Mystic Staff Defilement hits at 280u (~205)",
            198..=212,
        ));

    // 3. Move Axe to 335u (outside 296u), add Gleipnir (+60 AoE + INT -> ~365u): hits Axe at 335u!
    s.advance(2.0.s());
    s.hero(axe).at(arena_east(335)).hold().set_pools(100, 100);
    s.hero(lesh).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(0))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Defilement + Gleipnir stacks additively to hit at 335u",
            198..=212,
        ));

    // 4. Silver Edge Break disables Defilement (keeps Gleipnir +60 -> 210+60+24 = 294u < 335u -> MISSES!).
    s.advance(2.0.s());
    s.hero(axe).at(arena_east(120)).hold();
    s.hero(lesh).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(axe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(axe).attack(lesh).until_hit_on(lesh);
    s.hero(axe).stop();
    s.observe(lesh).broken.assert_true();

    s.hero(axe).at(arena_east(335)).hold().set_pools(100, 100);
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(0))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_brk, axe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_eq(0);
}

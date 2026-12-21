//! Spectre base stats, fractional growth precision, and Desolate innate scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn spectre_base_stats_level_1_and_growth_through_l30() {
    // Build 7029 Spectre (AGI primary):
    //   STR 22 + 2.3, AGI 29 + 2.3, INT 16 + 1.7, base armor 0, dmg 23..27, MS 295, range 150.
    //   L1:  640 HP, 267 mana, 4.83333 armor (29/6), 54 avg dmg, 295 MS.
    //   L30 (unspent attribute bonuses: STR 88.7->88, AGI 95.7->95, INT 65.3->65):
    //        1960 HP (+300 L20R -> 2260), 855 mana, 15.95 armor (95.7/6), 120 avg dmg.
    let (mut s, [spec, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    let obs1 = s.observe(spec);
    obs1.max_hp.assert_eq(640);
    obs1.max_mana.assert_eq(267);
    obs1.armor
        .assert_ratio(29, 6, "L1 Spectre armor 29/6 = 4.83333");
    obs1.attack_damage.assert_eq(54);
    obs1.move_speed.assert_eq(fx(295));

    s.hero(spec).level(30);
    let obs30 = s.observe(spec);
    obs30.max_hp.assert_eq(1960);
    obs30.max_mana.assert_eq(855);
    obs30.attack_damage.assert_eq(120);
    obs30.armor.assert_in(Interval::data(
        "L30 Spectre armor 95.7/6 = 15.95",
        Fixed::from_ratio(1593, 100)..=Fixed::from_ratio(1597, 100),
    ));

    // L20R (+300 Health) -> 1960 + 300 = 2260 HP.
    s.hero(spec).talent(TalentSlot::of::<5>());
    s.observe(spec).max_hp.assert_eq(2260);
}

#[test]
#[ignore = "pv3 RED: Q16.16 stores the 2.3 AGI gain as 2.29999, so L21 floor(AGI) and L11/L21 armor land low (99 dmg vs live 100; armor 8.6666412/12.4999542 vs live 8.6666660/12.5)"]
fn spectre_exact_fractional_growth_at_l11_and_l21() {
    // Live Dota 7029 stats at L11 & L21 (unspent attribute bonuses, avg base damage 25):
    //   L11 (STR 45.0, AGI 52.0, INT 33.0): 1100 HP, 471 mana, 52/6 armor.
    //   L21 (STR 68.0, AGI 75.0, INT 50.0): 1560 HP, 675 mana, 75/6 armor, 25 + 75 = 100 avg dmg.
    // Live adds the float32 gain once per level: AGI 51.9999924 at L11 (so floor -> 76 dmg, not 77,
    // in BOTH engines by coincidence) and exactly 75.0 at L21. dotaoss's Q16.16 AGI stays below the
    // integer at both levels (HP and mana still match), so it loses 1 L21 damage and 1-3 Q16.16
    // armor steps. Whole-point and armor `assert_eq` windows on live would accept dotaoss's values,
    // so damage uses exact single-value intervals and armor brackets the live float32 value.
    let (mut s, [spec, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    // Positive control at L6 (STR 33.5->33, AGI 40.5->40, INT 24.5->24): exact in both engines.
    s.hero(spec).level(6);
    s.observe(spec).max_hp.assert_eq(860);
    s.observe(spec).max_mana.assert_eq(363);
    s.observe(spec).attack_damage.assert_eq(65);

    s.hero(spec).level(11);
    s.observe(spec).max_hp.assert_eq(1100);
    s.observe(spec).max_mana.assert_eq(471);
    s.observe(spec).attack_damage.assert_in(Interval::data(
        "L11 avg base 25 + floor(live float32 AGI 51.9999924) = 76",
        76..=76,
    ));
    s.observe(spec).armor.assert_in(Interval::data(
        "L11 armor 52/6: live float32 8.6666660 between Q16.16 567978 and 567979",
        Fixed::from_raw(567_978)..=Fixed::from_raw(567_979),
    ));

    s.hero(spec).level(21);
    s.observe(spec).max_hp.assert_eq(1560);
    s.observe(spec).max_mana.assert_eq(675);
    s.observe(spec).attack_damage.assert_in(Interval::data(
        "L21 avg base 25 + AGI 75 = 100 (live 7029 exact)",
        100..=100,
    ));
    s.observe(spec).armor.assert_in(Interval::data(
        "L21 armor 75/6 = 12.5 exactly on live float32",
        Fixed::from_ratio(25, 2)..=Fixed::from_ratio(25, 2),
    ));
}

#[test]
fn spectre_desolate_scaling_l10l_isolation_bkb_windrun_and_break() {
    // Build 7029 Desolate (Innate):
    //   bonus_damage = 23.5 + 1.5 * hero_level (+10 L10L), Pure, pierces BKB, Breakable.
    //   L1 = 25 Pure, L10 = 38.5 (38..39 Pure), L10 + L10L = 48.5 (48..49 Pure).
    //   Blocked by enemy ally inside radius (340u), NOT blocked at 410u, misses on 100% evasion,
    //   disabled by Break.
    let (mut s, [spec, foe, ally, wr]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(720)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(-300)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. L1 isolated foe -> 25 Pure Desolate damage.
    let m1 = s.checkpoint();
    s.hero(spec).attack(foe).until_hit_on(foe);
    s.hero(spec).stop();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::DESOLATE)
        .assert_eq(25);

    // 2. L10 + L10L (+10 -> 48.5 Pure) with ally at 410u (isolated) -> 48..49 Pure, pierces BKB!
    s.hero(spec).level(10).talent(TalentSlot::of::<0>());
    s.hero(ally).at(arena_east(530)).stop(); // 530 - 120 = 410u
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m2 = s.checkpoint();
    s.hero(spec).attack(foe).until_hit_on(foe);
    s.hero(spec).stop();
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::DESOLATE)
        .assert_in(Interval::data(
            "L10 + L10L Desolate pierces BKB (48.5 Pure)",
            47..=50,
        ));

    // 3. Move ally within 340u (east(460)) -> NOT isolated -> 0 Desolate!
    s.hero(ally).at(arena_east(460)).stop();
    let m3 = s.checkpoint();
    s.hero(spec).attack(foe).until_hit_on(foe);
    s.hero(spec).stop();
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::DESOLATE)
        .assert_eq(0);

    // 4. Move ally back away (east(800)), Break Spectre -> 0 Desolate!
    s.hero(ally).at(arena_east(800)).stop();
    s.break_passives(spec, 4.s());
    let m4 = s.checkpoint();
    s.hero(spec).attack(foe).until_hit_on(foe);
    s.hero(spec).stop();
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::DESOLATE)
        .assert_eq(0);
    s.advance(4.2.s());

    // 5. Windrun 100% evasion (missed attack) -> 0 Desolate damage!
    s.hero(spec).at(arena_east(-180)).stop();
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m5 = s.checkpoint();
    s.hero(spec).attack(wr);
    s.advance(1.5.s());
    s.hero(spec).stop();
    s.observe_damage_since(m5, wr)
        .by_ability(Ab::DESOLATE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Desolate isolation check ignores target hull (350u vs live 350+24=374u)"]
fn spectre_desolate_isolation_radius_includes_unit_hull() {
    // Live Dota 7029: Desolate uses FindUnitsInRadius(350) which includes the ally's 24u collision
    // hull (effective boundary 374u): ally at 390u is isolated (~39 Pure), ally at 370u cancels
    // Desolate (0 Pure). DotaOSS (`systems/spectre.rs:1138`) checks center-to-center <= 350u and
    // wrongly deals 38 Pure Desolate damage at 370u!
    let (mut s, [spec, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(10).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(510) // 510 - 120 = 390u (> 374u)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: ally at 390u (> 374u) -> isolated -> procs Desolate (38..39 Pure).
    let m_ok = s.checkpoint();
    s.hero(spec).attack(foe).until_hit_on(foe);
    s.hero(spec).stop();
    s.observe_damage_since(m_ok, foe)
        .by_ability(Ab::DESOLATE)
        .assert_in(Interval::data(
            "Ally at 390u (> 374u) still procs Desolate",
            37..=40,
        ));

    // Ally at 370u (350 < 370 < 374): NOT isolated on live Dota 7029 (0 Pure); DotaOSS deals 38!
    s.hero(ally).at(arena_east(490)).stop();
    let m_hull = s.checkpoint();
    s.hero(spec).attack(foe).until_hit_on(foe);
    s.hero(spec).stop();
    s.observe_damage_since(m_hull, foe)
        .by_ability(Ab::DESOLATE)
        .assert_eq(0);
}

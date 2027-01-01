//! Spectre base stats, fractional growth precision, and Desolate innate scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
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
fn spectre_exact_fractional_growth_at_l11_and_l21() {
    // Live Dota 7029 stats at L11 & L21 (unspent attribute bonuses, avg base damage 25):
    //   L11 (STR 45.0, AGI 52.0, INT 33.0): 1100 HP, 471 mana, 52/6 armor.
    //   L21 (STR 68.0, AGI 75.0, INT 50.0): 1560 HP, 675 mana, 75/6 armor, 25 + 75 = 100 avg dmg.
    // Whole-point and armor `assert_eq` windows on live are wide, so the L21 damage check uses an
    // exact single-value interval and armor brackets the live float32 value.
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
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 51.9999924 and loses the
    // point (live 76). The exact decimal is whole: 77.
    s.observe(spec).attack_damage.assert_eq(77);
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

#[test]
fn desolate_keeps_fractional_damage_at_even_hero_level() {
    // Live Dota 7029: Desolate deals `23.5 + 1.5 * level` Pure damage. At L1 (odd) it is 25.0
    // (4 hits = 100). At L2 (even) it is 26.5 -> live deals 27 per hit (4 hits = 108 Pure), not
    // truncated to 26 (4 hits = 104).
    let (mut s, [spec, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(1)
            .items([dotaoss_testkit::item("item_hyperstone"); 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: at L1 (exact integer 25), 4 isolated attacks deal 100 Pure Desolate damage.
    let m1 = s.checkpoint();
    for _ in 0..4 {
        s.hero(spec).attack(foe).until_hit_on(foe);
        s.hero(spec).hold();
    }
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::DESOLATE)
        .assert_eq(100);

    // At L2 (26.5 per hit): 4 isolated attacks deal 108 Pure on live Dota 7029 (not 104).
    s.hero(spec).level(2);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    for _ in 0..4 {
        s.hero(spec).attack(foe).until_hit_on(foe);
        s.hero(spec).hold();
    }
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::DESOLATE)
        .assert_eq(108);
}

#[test]
#[ignore = "pv3 RED: an invulnerable neighbour does not stop Desolate (live 37; dotaoss 0)"]
fn desolate_strikes_a_target_whose_neighbour_is_invulnerable() {
    // Live: 37 of Desolate on Lion with Lina in her Eul's Scepter 200 units from him, none once
    // she is back.
    let (mut s, [spectre, lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(9),
        Seat::dire(HeroId::LION)
            .east(130)
            .level(10)
            .item("item_heart"),
        Seat::dire(HeroId::LINA)
            .east(330)
            .level(10)
            .item("item_cyclone"),
    ])
    .passive()
    .build();
    s.hero(lina).use_item_on("item_cyclone", lina).until_cast();
    let whirled = s.checkpoint();
    s.hero(spectre).attack(lion).until_hit_on(lion);
    s.hero(spectre).stop();
    s.observe(lina).invulnerable.assert_true();
    s.observe_damage_since(whirled, lion)
        .by_ability(Ab::DESOLATE)
        .assert_eq(37);
}

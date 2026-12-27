//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Ancient Rock Golem
//! (`npc_dota_neutral_rock_golem`) and its Weakening Aura (`ancient_rock_golem_weakening_aura`).

use dotaoss_core::{Laying, NeutralAbility, NeutralKind, effect_stat};
use dotaoss_proto::{ControlKind, Fixed, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

use dotaoss_scenarios::helpers::spell_fx;

/// Spawns a Rock Golem 150u east of `rad`, lets it initialize for 100ms (needed by live Dota
/// before `CAST_TARGET` on freshly created units), dominates it with Overlord, and parks it at `at`.
fn dominate_rock_golem(s: &mut TestServer, rad: SeatHandle, at: Vec2) -> UnitHandle {
    let rock = s.spawn_demo_neutral_at(rad, NeutralKind::RockGolem, arena_east(150));
    s.unit(rock).stop();
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, rock)
        .until_cast();
    s.advance(100.ms());
    s.unit(rock).at(at).hold();
    rock
}

#[test]
fn rock_golem_base_stats_weakening_aura_radius_linger_bkb_and_break() {
    // Live Dota 7029 `npc_dota_neutral_rock_golem`:
    //   HP 800, MP 400, Armor 4, MR 30%, dmg 22..24, MS 270, Ancient creep (requires Overlord to dominate).
    // `ancient_rock_golem_weakening_aura`:
    //   -3/-4/-5/-6 armor to enemies within 1200u (`creep_ability_level_increase = +1` under Helm
    //   of the Overlord -> Level 2 = -4 armor!), non-stacking, 0.5s linger, suppressed by BKB
    //   (debuff immunity), disabled by Break (`IsBreakable = 1`).
    let weak = spell_fx(NeutralAbility::WeakeningAura);
    let (mut s, [rad, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .offset(0, -250)
            .level(18)
            .item(ItemId::HELM_OF_THE_OVERLORD),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(1450), // > 1200u from ARENA_WEST and east(150)
    ])
    .passive()
    .build();

    // 1. Bare spawned Ancient Rock Golem base stats (before Overlord domination bonuses!).
    let bare_rock = s.spawn_demo_neutral_at(rad, NeutralKind::RockGolem, arena_offset(0, 600));
    s.unit(bare_rock).stop();
    s.advance(100.ms());
    s.observe(bare_rock).max_hp.assert_eq(800);
    s.observe(bare_rock).max_mana.assert_eq(400);
    s.observe(bare_rock).armor.assert_eq(Fixed::from_int(4));
    s.observe(bare_rock)
        .move_speed
        .assert_eq(Fixed::from_int(270));
    s.hero(rad).destroy(bare_rock);
    s.advance(600.ms()); // clear any aura linger

    // Baseline L1 Axe armor = 3.0, L1 Sven armor = 3.0.
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));
    s.observe(far_foe).armor.assert_eq(Fixed::from_int(3));

    // 2. Dominate Rock Golem via Helm of the Overlord (upgrades Weakening Aura to L2 = -4 armor!)
    //    at ARENA_WEST: Axe at 400u (< 1200u) drops 3 -> -1; Sven at 1350u (> 1200u) stays 3!
    let golem = dominate_rock_golem(&mut s, rad, ARENA_WEST);
    s.advance(300.ms());
    s.observe(foe).has_effect(weak).assert_true();
    s.observe(foe).armor.assert_eq(Fixed::from_int(-1));
    s.observe(far_foe).has_effect(weak).assert_false();
    s.observe(far_foe).armor.assert_eq(Fixed::from_int(3));

    // 3. Move Sven inside 1100u -> gets -4 armor (3 -> -1); move outside 1350u -> lingers 0.5s, gone by 0.8s!
    s.hero(far_foe).at(arena_east(1100)).stop();
    s.advance(300.ms());
    s.observe(far_foe).armor.assert_eq(Fixed::from_int(-1));
    s.hero(far_foe).at(arena_east(1350)).stop();
    s.advance(200.ms());
    s.observe(far_foe).has_effect(weak).assert_true();
    s.advance(600.ms());
    s.observe(far_foe).has_effect(weak).assert_false();
    s.observe(far_foe).armor.assert_eq(Fixed::from_int(3));

    // 4. BKB suppresses Weakening Aura's -4 armor on Axe (-1 -> 3 while BKB active)!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));

    // 5. Break on Rock Golem disables Weakening Aura (`IsBreakable = 1`) for non-BKB Sven!
    s.hero(far_foe).at(arena_east(500)).stop();
    s.advance(300.ms());
    s.observe(far_foe).armor.assert_eq(Fixed::from_int(-1));
    s.hero(foe).control(golem, ControlKind::Break, 3.s());
    s.advance(700.ms());
    s.observe(far_foe).armor.assert_eq(Fixed::from_int(3));
    s.advance(2.8.s());
    s.observe(far_foe).armor.assert_eq(Fixed::from_int(-1));
}

#[test]
fn rock_golem_ancient_cannot_be_dominated_by_plain_dominator() {
    // Live Dota 7029: Ancient Rock Golem cannot be dominated by regular Helm of the Dominator
    // (item stays off cooldown and Rock Golem does not receive Dominated), whereas Helm of the
    // Overlord succeeds (control).
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(18)
            .item(ItemId::HELM_OF_THE_DOMINATOR)
            .item(ItemId::HELM_OF_THE_OVERLORD),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();

    let rock = s.spawn_demo_neutral_at(rad, NeutralKind::RockGolem, arena_east(250));
    s.unit(rock).stop();
    s.advance(100.ms());

    // Plain Helm of the Dominator fails on Ancient Rock Golem (CD stays 0).
    s.hero(rad)
        .try_use_item_on(ItemId::HELM_OF_THE_DOMINATOR, rock)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(rad)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .cooldown
        .assert_eq(0.s());

    // Control: Helm of the Overlord dominates Ancient Rock Golem (CD ~45s).
    s.hero(rad)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, rock)
        .until_cast();
    s.advance(100.ms());
    s.observe(rad)
        .item(ItemId::HELM_OF_THE_OVERLORD)
        .cooldown
        .assert_in(Interval::data(
            "Overlord dominates Ancient Rock Golem (40s CD)",
            39.s()..=40.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: effect_stat has no row for Rock Golem Weakening Aura armor reduction (live Dota 7029 tooltip prints -3/-4/-5/-6; dotaoss None)"]
fn rock_golem_weakening_aura_has_a_stat_row_for_its_armor_reduction() {
    // Live Dota 7029 `DOTA_Tooltip_modifier_ancient_rock_golem_weakening_Description` prints
    // `%dMODIFIER_PROPERTY_PHYSICAL_ARMOR_BONUS%` (-3 / -4 / -5 / -6 armor).
    let laying = Laying::unbonused(0).with_neutral(NeutralAbility::WeakeningAura, 1);
    let row = effect_stat(spell_fx(NeutralAbility::WeakeningAura), &laying);
    assert_eq!(row.map(|s| s.armor), Some(Fixed::from_int(-3)));
}

#[test]
fn rock_golem_has_30_percent_magic_resistance() {
    // Live Dota 7029 `npc_dota_neutral_rock_golem`: `MagicalResistance = 30`.
    // Dagon 1 (400 Magical) deals 400 * 0.70 = 280 exact Magical damage!
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_dagon"),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();

    let rock = s.spawn_demo_neutral_at(rad, NeutralKind::RockGolem, arena_east(300));
    s.unit(rock).stop();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(rad).use_item_on("item_dagon", rock).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m, rock)
        .by_item("item_dagon")
        .assert_in(Interval::data("400 * (1 - 0.30) = 280", 279..=281));
}

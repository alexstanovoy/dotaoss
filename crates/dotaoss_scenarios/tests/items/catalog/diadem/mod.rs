//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Diadem (`item_diadem`).
//!
//! Build 7029 KV: cost `1000`, passive `bonus_all_stats = 6` (+6 STR / +6 AGI / +6 INT).

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, fixed};

/// Diadem grants `+6` all stats (`+120` max HP at 20 HP/STR, `+72` max mana, `+1.0` armor,
/// `+6` attack damage on STR/AGI/INT heroes, `+0.45 * 18 = +8.1` on Universal heroes,
/// `+0.75%` base MR from `+6` INT), and stacks linearly across multiple copies.
#[test]
fn diadem_grants_six_all_stats_scales_universal_and_stacks() {
    // L1 Axe (STR 25, AGI 18, INT 18): HP 700, Mana 291, Armor 3.0, AtkDmg 58 (33 + 25).
    // L1 Bane (Universal, 23/23/23 = 69 attrs): HP 660, Mana 351, Armor 23/6, AtkDmg 58 (27 + 31.05).
    let (mut s, [axe, bane, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::BANE).east(150),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .passive()
    .build();

    // Baseline controls: 0 Diadems.
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(bane).max_hp.assert_eq(660);
    s.observe(bane).max_mana.assert_eq(351);
    s.observe(bane).attack_damage.assert_eq(58);

    // 1 Diadem on Axe: +120 HP (820), +72 mana (363), +1.0 armor (4.0), +6 dmg (64).
    // INT 18 -> 24 => MR = 25% + 24 * 0.125% = 28.0% => 1000 magical = 720 exact.
    s.hero(axe).item("item_diadem").refresh_hero(true, true);
    s.hero(bane).item("item_diadem").refresh_hero(true, true);
    s.advance(100.ms());

    s.observe(axe).max_hp.assert_eq(820);
    s.observe(axe).max_mana.assert_eq(363);
    s.observe(axe).armor.assert_eq(fixed!(4));
    s.observe(axe).attack_damage.assert_eq(64);
    let m_mr = s.checkpoint();
    s.hero(foe).hit(axe, 1000, DamageKind::Magical);
    s.observe_damage_since(m_mr, axe).assert_eq(720);

    // 1 Diadem on Bane (Universal): 87 attrs * 0.45 = 39.15 -> 27 + 39 = 66 (+8 dmg),
    // HP 660 + 120 = 780, Mana 351 + 72 = 423, Armor (23+6)/6 = 29/6.
    s.observe(bane).max_hp.assert_eq(780);
    s.observe(bane).max_mana.assert_eq(423);
    s.observe(bane).armor.assert_eq(Fixed::from_ratio(29, 6));
    s.observe(bane).attack_damage.assert_eq(66);

    // 2nd Diadem on Axe stacks linearly: HP 940, Mana 435, Armor 5.0, AtkDmg 70.
    s.hero(axe).item("item_diadem").refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(940);
    s.observe(axe).max_mana.assert_eq(435);
    s.observe(axe).armor.assert_eq(fixed!(5));
    s.observe(axe).attack_damage.assert_eq(70);
}

/// Diadem stats persist under Mute and Break, drop immediately on backpack/ground-drop while
/// preserving HP and mana percentage ratios, and stay muted for 6s when returning from backpack.
///
/// Uses Mars (STR 23, AGI 18, INT 21 -> HP 660, Mana 327, Armor 3.0, AtkDmg 53, no STR-modifying
/// innate) so Break does not perturb base strength.
#[test]
fn diadem_mute_break_backpack_drop_and_hp_mana_ratio_preservation() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_diadem").pools(50, 50),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .build();

    // Mute and Break do not disable Diadem stats.
    // Mars + Diadem (+6 all): HP 660+120=780, Mana 327+72=399, Armor 4.0, AtkDmg 53+6=59.
    s.hero(mars).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(mars).muted.assert_true();
    s.observe(mars).broken.assert_true();
    s.observe(mars).max_hp.assert_eq(780);
    s.observe(mars).max_mana.assert_eq(399);
    s.observe(mars).armor.assert_eq(fixed!(4));
    s.observe(mars).attack_damage.assert_eq(59);

    // Reset to exact 50% HP/mana, move to backpack -> max HP 660, max mana 327, ~50% preserved.
    s.advance(2.1.s());
    s.hero(mars).set_pools(50, 50).backpack("item_diadem", 0);
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.observe(mars).attack_damage.assert_eq(53);
    s.observe(mars).hp.assert_in(Interval::data(
        "50% of 660 HP = 330 (+ ~0.3 regen in 0.1s)",
        330..=331,
    ));
    s.observe(mars).mana.assert_in(Interval::data(
        "50% of 327 mana = 163.5 (+ ~0.1 regen in 0.1s)",
        163..=164,
    ));

    // Wait >5s in backpack, then unbackpack outside fountain -> muted for 6s, then stats return.
    s.advance(5.5.s());
    s.hero(mars).unbackpack("item_diadem", 0);
    s.advance(2.s());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.advance(4.3.s());
    s.observe(mars).max_hp.assert_eq(780);
    s.observe(mars).max_mana.assert_eq(399);
    s.observe(mars).armor.assert_eq(fixed!(4));
    s.observe(mars).attack_damage.assert_eq(59);

    // Drop adjacent on ground -> immediately loses +6 all stats.
    s.hero(mars).drop_item("item_diadem", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).item("item_diadem").has.assert_false();
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.observe(mars).attack_damage.assert_eq(53);
}

/// Manta illusions inherit Diadem's full `+6` STR, `+6` AGI, and `+6` INT.
///
/// L1 Axe + Manta (+10 STR / +26 AGI / +10 INT) + Diadem (+6 all):
/// - STR 41 -> max HP `200 + 41*20 = 1020` (vs 900 with Manta alone)
/// - AGI 50 -> armor `50/6` (vs `44/6`)
/// - INT 34 -> max mana `75 + 34*12 = 483` (vs 411)
/// - Base damage avg `33 + 41 = 74` (vs 68).
#[test]
fn diadem_all_stats_are_inherited_by_manta_illusions() {
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item(ItemId::MANTA)
            .item("item_diadem"),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .build();

    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(axe, 0);
    s.advance(100.ms());

    s.observe(ill).max_hp.assert_eq(1020);
    s.observe(ill).max_mana.assert_eq(483);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(50, 6));
    s.observe(ill).attack_damage.assert_eq(74);
}

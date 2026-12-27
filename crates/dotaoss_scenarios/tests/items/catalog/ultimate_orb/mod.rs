//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Ultimate Orb (`item_ultimate_orb`).
//!
//! Build 7029 KV: cost `2800`, `SecretShop = 1`, passive `bonus_all_stats = 15`
//! (+15 STR / +15 AGI / +15 INT).

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, fixed};

/// Ultimate Orb grants `+15` all stats (`+300` max HP at 20 HP/STR, `+180` max mana, `+2.5` armor,
/// `+15` dmg on STR/AGI/INT heroes, `+0.45 * 45 = +20.25` on Universal heroes, `+1.875%` base MR
/// from `+15` INT) and stacks linearly across multiple copies.
#[test]
fn ultimate_orb_grants_fifteen_all_stats_scales_universal_and_stacks() {
    let (mut s, [axe, bane, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::BANE).east(150),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .passive()
    .build();

    // Baseline controls.
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(bane).max_hp.assert_eq(660);
    s.observe(bane).max_mana.assert_eq(351);
    s.observe(bane).attack_damage.assert_eq(58);

    // 1 Ultimate Orb on Axe: HP 1000, Mana 471, Armor 5.5, AtkDmg 73.
    // INT 18 -> 33 => MR = 25% + 33 * 0.125% = 29.125% => 1000 magical = 708.75 (708..=709).
    s.hero(axe)
        .item("item_ultimate_orb")
        .refresh_hero(true, true);
    s.hero(bane)
        .item("item_ultimate_orb")
        .refresh_hero(true, true);
    s.advance(100.ms());

    s.observe(axe).max_hp.assert_eq(1000);
    s.observe(axe).max_mana.assert_eq(471);
    s.observe(axe).armor.assert_eq(Fixed::from_ratio(11, 2));
    s.observe(axe).attack_damage.assert_eq(73);
    let m_mr = s.checkpoint();
    s.hero(foe).hit(axe, 1000, DamageKind::Magical);
    s.observe_damage_since(m_mr, axe).assert_in(Interval::data(
        "Axe + 1 Ultimate Orb (33 INT): 1000 * (1 - 0.29125) = 708.75",
        708..=709,
    ));

    // 1 Ultimate Orb on Bane (Universal): 69 + 45 = 114 attrs * 0.45 = 51.3 -> 27 + 51 = 78 dmg,
    // HP 660 + 300 = 960, Mana 351 + 180 = 531, Armor (23+15)/6 = 38/6.
    s.observe(bane).max_hp.assert_eq(960);
    s.observe(bane).max_mana.assert_eq(531);
    s.observe(bane).armor.assert_eq(Fixed::from_ratio(38, 6));
    s.observe(bane).attack_damage.assert_eq(78);

    // 2nd Ultimate Orb on Axe stacks linearly: HP 1300, Mana 651, Armor 8.0, AtkDmg 88.
    s.hero(axe)
        .item("item_ultimate_orb")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(1300);
    s.observe(axe).max_mana.assert_eq(651);
    s.observe(axe).armor.assert_eq(fixed!(8));
    s.observe(axe).attack_damage.assert_eq(88);
}

/// Ultimate Orb ignores Mute and Break, drops stats immediately on backpack or ground drop
/// (preserving HP/mana %), and waits out the 6s backpack mute outside fountain.
///
/// Uses Mars (STR 23, AGI 18, INT 21 -> HP 660, Mana 327, Armor 3.0, AtkDmg 53).
#[test]
fn ultimate_orb_mute_break_backpack_drop_and_ratio_preservation() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_ultimate_orb"),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .build();

    // Mars + Ultimate Orb (+15 all): HP 960, Mana 507, Armor 5.5, AtkDmg 68.
    s.hero(mars).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(mars).muted.assert_true();
    s.observe(mars).broken.assert_true();
    s.observe(mars).max_hp.assert_eq(960);
    s.observe(mars).max_mana.assert_eq(507);
    s.observe(mars).armor.assert_eq(Fixed::from_ratio(11, 2));
    s.observe(mars).attack_damage.assert_eq(68);

    s.advance(2.1.s());
    s.hero(mars)
        .set_pools(50, 50)
        .backpack("item_ultimate_orb", 0);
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

    // Wait >5s in backpack, then unbackpack -> muted 6s, then restored.
    s.advance(5.5.s());
    s.hero(mars).unbackpack("item_ultimate_orb", 0);
    s.advance(2.s());
    s.observe(mars).max_hp.assert_eq(660);
    s.advance(4.3.s());
    s.observe(mars).max_hp.assert_eq(960);
    s.observe(mars).max_mana.assert_eq(507);
    s.observe(mars).armor.assert_eq(Fixed::from_ratio(11, 2));
    s.observe(mars).attack_damage.assert_eq(68);

    // Drop adjacent on ground -> immediately loses +15 all stats.
    s.hero(mars).drop_item("item_ultimate_orb", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).item("item_ultimate_orb").has.assert_false();
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.observe(mars).attack_damage.assert_eq(53);
}

/// Manta illusions inherit Ultimate Orb's full `+15` all stats.
#[test]
fn ultimate_orb_all_stats_are_inherited_by_manta_illusions() {
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item(ItemId::MANTA)
            .item("item_ultimate_orb"),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .build();

    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(axe, 0);
    s.advance(100.ms());

    // Axe + Manta (+10 STR/+26 AGI/+10 INT) + Ultimate Orb (+15 all):
    // STR 50 -> HP 1200, AGI 59 -> armor 59/6, INT 43 -> mana 591, avg dmg 33 + 50 = 83.
    s.observe(ill).max_hp.assert_eq(1200);
    s.observe(ill).max_mana.assert_eq(591);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(59, 6));
    s.observe(ill).attack_damage.assert_eq(83);
}

//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Ogre Axe (`item_ogre_axe`).
//!
//! Build 7029 KV: cost `1000`, passive `bonus_strength = 10` (+200 max HP at 20 HP/STR,
//! +1.0 HP regen/s, +10 attack damage for STR heroes, +4.5 for Universal heroes, +0 for AGI/INT).

mod legacy_non_vscript;

use dotaoss_proto::{Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, fixed};

/// Ogre Axe grants `+10` STR (`+200` max HP, `+1.0` HP/s regen, `+10` damage on STR hero,
/// `+4.5` on Universal hero, `0` damage on INT hero) and stacks across multiple copies.
#[test]
fn ogre_axe_grants_ten_strength_across_hero_archetypes_and_stacks() {
    // L1 Axe (STR 25): HP 700, Mana 291, Armor 3.0, AtkDmg 58, HP regen 2.0 + 2.5 = 4.5/s.
    // L1 Lina (INT 30, STR 21): HP 620, AtkDmg 53.
    // L1 Bane (Universal 23/23/23 = 69): HP 660, AtkDmg 58 (27 + 31.05).
    let (mut s, [axe, lina, bane, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::LINA).east(150),
        Seat::rad(HeroId::BANE).east(300),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    // Baseline controls.
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).attack_damage.assert_eq(53);
    s.observe(bane).max_hp.assert_eq(660);
    s.observe(bane).attack_damage.assert_eq(58);

    // Equip 1 Ogre Axe on each hero.
    s.hero(axe).item("item_ogre_axe");
    s.hero(lina).item("item_ogre_axe");
    s.hero(bane).item("item_ogre_axe");
    s.advance(100.ms());

    // Axe (STR): +200 HP (900), +10 dmg (68), unchanged mana (291) and armor (3.0).
    s.observe(axe).max_hp.assert_eq(900);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(68);

    // Lina (INT): +200 HP (820), +0 dmg (53).
    s.observe(lina).max_hp.assert_eq(820);
    s.observe(lina).attack_damage.assert_eq(53);

    // Bane (Universal): +200 HP (860), 79 attrs * 0.45 = 35.55 -> 27 + 35 = 62 (62..=63).
    s.observe(bane).max_hp.assert_eq(860);
    s.observe(bane).attack_damage.assert_in(Interval::data(
        "Bane L1 (69+10=79 attrs) * 0.45 = 35.55 + 27 avg base = 62.55",
        62..=63,
    ));

    // HP regen delta over 10s: Axe + 1 Ogre Axe (4.5 + 1.0 = 5.5/s -> +55 HP from 100 = 155).
    s.hero(axe).set_vitals(Some(100), None);
    s.advance(10.s());
    s.observe(axe).hp.assert_eq(155);

    // 2nd Ogre Axe stacks linearly on Axe: HP 1100, AtkDmg 78, regen 6.5/s -> +65 HP from 100 = 165.
    s.hero(axe)
        .item("item_ogre_axe")
        .set_vitals(Some(100), None);
    s.advance(10.s());
    s.observe(axe).max_hp.assert_eq(1100);
    s.observe(axe).attack_damage.assert_eq(78);
    s.observe(axe).hp.assert_eq(165);
}

/// Ogre Axe ignores Mute and Break, loses its +10 STR immediately on backpack or ground drop
/// (preserving HP%), and stays muted for 6s after unbackpacking outside fountain.
///
/// Uses Mars (STR 23 -> HP 660, AtkDmg 53, no STR-from-armor innate).
#[test]
fn ogre_axe_ignores_mute_and_break_and_drops_on_backpack_or_drop() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_ogre_axe"),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .build();

    s.hero(mars).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(mars).muted.assert_true();
    s.observe(mars).broken.assert_true();
    s.observe(mars).max_hp.assert_eq(860);
    s.observe(mars).attack_damage.assert_eq(63);

    s.advance(2.1.s());
    s.hero(mars).set_pools(50, 100).backpack("item_ogre_axe", 0);
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).attack_damage.assert_eq(53);
    s.observe(mars).hp.assert_in(Interval::data(
        "50% of 660 HP = 330 (+ ~0.3 regen in 0.1s)",
        330..=331,
    ));

    // Wait >5s in backpack, then unbackpack -> muted 6s, then restored.
    s.advance(5.5.s());
    s.hero(mars).unbackpack("item_ogre_axe", 0);
    s.advance(2.s());
    s.observe(mars).max_hp.assert_eq(660);
    s.advance(4.3.s());
    s.observe(mars).max_hp.assert_eq(860);
    s.observe(mars).attack_damage.assert_eq(63);

    // Drop adjacent on ground -> immediately loses +10 STR.
    s.hero(mars).drop_item("item_ogre_axe", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).item("item_ogre_axe").has.assert_false();
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).attack_damage.assert_eq(53);
}

/// Manta illusions inherit Ogre Axe's `+10` STR (`+200` max HP and `+10` base damage on Axe).
#[test]
fn ogre_axe_strength_is_inherited_by_manta_illusions() {
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item(ItemId::MANTA)
            .item("item_ogre_axe"),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .build();

    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(axe, 0);
    s.advance(100.ms());

    // Axe + Manta (+10 STR, +26 AGI, +10 INT) + Ogre Axe (+10 STR) => STR 45 -> HP 1100,
    // avg dmg 33 + 45 = 78, armor 44/6 (unchanged by Ogre Axe).
    s.observe(ill).max_hp.assert_eq(1100);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(44, 6));
    s.observe(ill).attack_damage.assert_eq(78);
}

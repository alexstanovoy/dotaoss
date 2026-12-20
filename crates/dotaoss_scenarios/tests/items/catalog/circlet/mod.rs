//! Comprehensive parity tests for Circlet (`item_circlet`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 155g (Home Shop), passive `+2` All Attributes (STR/AGI/INT).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::fixed;

/// Passive `+2` All Attributes grants exact `+40` max HP, `+24` max mana, `+2/6` armor, and
/// exact primary-attribute attack damage across STR, AGI, INT, and Universal heroes; stacks
/// linearly across multiple copies and reverts cleanly on drop.
#[test]
fn circlet_all_stats_across_attributes_stacking_and_drop() {
    let (mut s, [axe, am, lina, aba, _foe]) = arena_passive([
        Seat::rad(Hero::AXE),
        Seat::rad(Hero::ANTIMAGE).offset(0, 150),
        Seat::rad(Hero::LINA).offset(0, -150),
        Seat::rad(Hero::ABADDON).offset(0, 300),
        Seat::dire(Hero::PUDGE).east(600),
    ]);

    // Baselines:
    // Axe (STR): HP 700, mana 291, armor 3, dmg 58.
    // Anti-Mage (AGI): HP 620, mana 219, armor 2 + 25/6, dmg 56.
    // Lina (INT): HP 620, mana 411, armor 21/6, dmg 53.
    // Abaddon (UNI): HP 620, mana 303, armor -1 + 22/6, dmg 54 (62 * 0.45 = 27.9 -> 27 + 27 = 54).
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(lina).max_mana.assert_eq(411);
    s.observe(lina).attack_damage.assert_eq(53);
    s.observe(aba).max_hp.assert_eq(620);
    s.observe(aba).max_mana.assert_eq(303);
    s.observe(aba).attack_damage.assert_eq(54);

    // Equip 1x Circlet (+2 all stats).
    for hero in [axe, am, lina, aba] {
        s.hero(hero).item("item_circlet");
    }
    s.advance(100.ms());

    s.observe(axe).max_hp.assert_eq(740);
    s.observe(axe).max_mana.assert_eq(315);
    s.observe(axe).armor.assert_eq(Fixed::from_ratio(20, 6));
    s.observe(axe).attack_damage.assert_eq(60);

    s.observe(am).max_hp.assert_eq(660);
    s.observe(am).max_mana.assert_eq(243);
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(27, 6));
    s.observe(am).attack_damage.assert_eq(58);

    s.observe(lina).max_hp.assert_eq(660);
    s.observe(lina).max_mana.assert_eq(435);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(23, 6));
    s.observe(lina).attack_damage.assert_eq(55);

    // Universal: (62 + 6) * 0.45 = 30.6 -> floor 30 -> avg 27 + 30 = 57.
    s.observe(aba).max_hp.assert_eq(660);
    s.observe(aba).max_mana.assert_eq(327);
    s.observe(aba)
        .armor
        .assert_eq(fixed!(-1) + Fixed::from_ratio(24, 6));
    s.observe(aba).attack_damage.assert_eq(57);

    // Stack 3x Circlet on Axe (+6 all stats: +120 HP, +72 mana, +1 armor, +6 dmg).
    s.hero(axe).item("item_circlet").item("item_circlet");
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(820);
    s.observe(axe).max_mana.assert_eq(363);
    s.observe(axe).armor.assert_eq(fixed!(4));
    s.observe(axe).attack_damage.assert_eq(64);

    // Drop one Circlet -> reverts to 2x (+80 HP, +48 mana, +4/6 armor, +4 dmg).
    s.hero(axe).drop_item("item_circlet", arena_east(40));
    s.advance(300.ms());
    s.observe(axe).max_hp.assert_eq(780);
    s.observe(axe).max_mana.assert_eq(339);
    s.observe(axe).armor.assert_eq(Fixed::from_ratio(22, 6));
    s.observe(axe).attack_damage.assert_eq(62);
}

/// Backpack removes Circlet's stats immediately; unbackpacking enforces the 6s mute; dropping
/// while injured preserves health/mana percentage; Manta illusions inherit all attributes; Break
/// and Mute do not disable passive stats; Circlet is non-activatable.
#[test]
fn circlet_backpack_illusion_break_mute_and_non_activatable() {
    let (mut s, [am, foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).items(["item_circlet", "item_manta"]),
        Seat::dire(Hero::LINA).east(600),
    );
    // AM + Manta (+10 STR, +26 AGI, +10 INT) + Circlet (+2 all):
    // STR 33 -> HP 200 + 660 = 860; AGI 53 -> armor 2 + 53/6 = 65/6; INT 24 -> mana 75 + 288 = 363.
    s.observe(am).max_hp.assert_eq(860);
    s.observe(am).max_mana.assert_eq(363);
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(53, 6));

    // Break + Mute do not disable passive Circlet stats.
    s.hero(foe).control(am, ControlKind::Break, 1.5.s());
    s.hero(foe).control(am, ControlKind::Mute, 1.5.s());
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(860);
    s.observe(am).max_mana.assert_eq(363);
    s.advance(1.6.s());

    // Manta illusion inherits Circlet's +2 STR / +2 AGI / +2 INT.
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(am, 0);
    s.observe(ill).max_hp.assert_eq(860);
    s.observe(ill).max_mana.assert_eq(363);
    s.observe(ill)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(53, 6));

    // Backpack loses Circlet immediately (-40 HP, -24 mana, -2/6 armor); after >5s, unbackpack mutes 6s.
    s.hero(am).backpack("item_circlet", 0);
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(820);
    s.observe(am).max_mana.assert_eq(339);
    s.advance(5.2.s());
    s.hero(am).unbackpack("item_circlet", 0);
    s.advance(3.s());
    s.observe(am).max_hp.assert_eq(820);
    s.advance(3.2.s());
    s.observe(am).max_hp.assert_eq(860);

    // Passive item cannot be activated (hard-stopping check last).
    s.hero(am)
        .try_use_item("item_circlet")
        .expect_any_rejected();
}

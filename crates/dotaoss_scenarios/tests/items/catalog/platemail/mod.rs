//! Comprehensive parity tests for Platemail (`item_platemail`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 1400g (Secret Shop), passive `+10` Armor.

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Passive `+10` armor grants exact armor, reduces incoming physical attack damage by Dota's
/// armor formula against a ranged hero (zero melee damage block), stacks linearly (`+20`), and
/// reverts cleanly on drop.
#[test]
fn platemail_armor_damage_reduction_stacking_and_drop() {
    // Lina L1: armor 3.5 (factor 1/(1+0.21) = 0.82645).
    // +1 Platemail: armor 13.5 (factor 1/(1+0.81) = 0.55249).
    // +2 Platemail: armor 23.5 (factor 1/(1+1.41) = 0.41494).
    // Pudge L1 attack damage: 70..76.
    //   at 3.5 armor:  57.85..62.81 -> 57..=63
    //   at 13.5 armor: 38.67..41.99 -> 38..=42
    //   at 23.5 armor: 29.05..31.54 -> 29..=32
    let (mut s, [lina, pudge]) = arena_facing([
        Seat::rad(Hero::LINA).passive(),
        Seat::dire(Hero::PUDGE).east(130).held().no_auto_attack(),
    ]);

    s.observe(lina).armor.assert_eq(Fixed::from_ratio(21, 6));
    let m0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(m0, lina)
        .by_attack()
        .assert_in(Interval::data("Pudge 70..76 vs Lina 3.5 armor", 57..=63));

    // Equip 1x Platemail (+10 -> 13.5 armor).
    s.hero(lina).set_pools(100, 100).item("item_platemail");
    s.advance(1.8.s());
    s.observe(lina)
        .armor
        .assert_eq(fixed!(10) + Fixed::from_ratio(21, 6));
    let m1 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(m1, lina)
        .by_attack()
        .assert_in(Interval::data("Pudge 70..76 vs Lina 13.5 armor", 38..=42));

    // Equip 2x Platemail (+20 -> 23.5 armor).
    s.hero(lina).set_pools(100, 100).item("item_platemail");
    s.advance(1.8.s());
    s.observe(lina)
        .armor
        .assert_eq(fixed!(20) + Fixed::from_ratio(21, 6));
    let m2 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(m2, lina)
        .by_attack()
        .assert_in(Interval::data("Pudge 70..76 vs Lina 23.5 armor", 29..=32));

    // Drop one Platemail -> reverts to 13.5 armor.
    s.hero(lina).drop_item("item_platemail", arena_east(-40));
    s.advance(300.ms());
    s.observe(lina)
        .armor
        .assert_eq(fixed!(10) + Fixed::from_ratio(21, 6));
}

/// Manta illusions do NOT inherit raw `+10` armor from Platemail (only Agility armor); backpack
/// removes armor immediately with 6s mute after >5s residence; Break/Mute do not disable it;
/// non-activatable.
#[test]
fn platemail_illusion_exclusion_backpack_break_mute_and_non_activatable() {
    let (mut s, [axe, foe]) = duel(
        Seat::rad(Hero::AXE).items(["item_platemail", "item_manta"]),
        Seat::dire(Hero::LINA).east(600),
    );
    // Axe L1 (AGI 18) + Manta (+26 AGI) = 44 AGI -> 44/6 = 7.3333 base armor.
    // Hero with Platemail: 10 + 44/6 = 104/6.
    s.observe(axe)
        .armor
        .assert_eq(fixed!(10) + Fixed::from_ratio(44, 6));

    // Break and Mute do not remove passive Platemail armor.
    s.hero(foe).control(axe, ControlKind::Break, 1.5.s());
    s.hero(foe).control(axe, ControlKind::Mute, 1.5.s());
    s.advance(100.ms());
    s.observe(axe)
        .armor
        .assert_eq(fixed!(10) + Fixed::from_ratio(44, 6));
    s.advance(1.6.s());

    // Manta illusion inherits Manta's +26 AGI armor (44/6), NOT Platemail's raw +10 armor!
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(axe, 0);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(44, 6));

    // Backpack removes +10 armor immediately; after >5s, unbackpack enforces 6s mute.
    s.hero(axe).backpack("item_platemail", 0);
    s.advance(100.ms());
    s.observe(axe).armor.assert_eq(Fixed::from_ratio(44, 6));
    s.advance(5.2.s());
    s.hero(axe).unbackpack("item_platemail", 0);
    s.advance(3.s());
    s.observe(axe).armor.assert_eq(Fixed::from_ratio(44, 6));
    s.advance(3.2.s());
    s.observe(axe)
        .armor
        .assert_eq(fixed!(10) + Fixed::from_ratio(44, 6));

    s.hero(axe)
        .try_use_item("item_platemail")
        .expect_any_rejected();
}

/// Spirit Bear carrying Platemail gains the full +10 armor bonus.
#[test]
fn platemail_spirit_bear_gains_full_10_armor() {
    let (mut s, [ld, _foe]) = TestServer::arena([
        Seat::rad(Hero::LONE_DRUID).level(7),
        Seat::dire(Hero::LINA).east(900),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.advance(100.ms());
    s.observe(bear).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.hero(ld)
        .item("item_platemail")
        .put_item("item_platemail", bear);
    s.advance(100.ms());
    s.observe(bear).armor.assert_eq(Fixed::from_ratio(27, 2));
}

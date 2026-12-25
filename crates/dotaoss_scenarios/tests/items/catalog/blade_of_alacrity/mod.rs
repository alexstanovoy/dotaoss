//! Comprehensive parity tests for Blade of Alacrity (`item_blade_of_alacrity`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 1000g (Home Shop), passive `+10` Agility.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Passive `+10` Agility grants exact armor (`+10/6`), primary-attribute attack damage
/// (AGI `+10`, STR `+0`, UNI `+floor(10 * 0.45)`), stacks across multiple copies, and reverts
/// cleanly on drop.
#[test]
fn blade_of_alacrity_agility_stats_stacking_and_drop() {
    // Anti-Mage (AGI): L1 AGI 25 -> base armor 2 + 25/6 = 37/6, avg dmg 29..33 + 25 = 56.
    // Axe (STR): L1 AGI 18 -> base armor 0 + 18/6 = 3, avg dmg 31..35 + 25 = 58.
    // Abaddon (UNI): L1 STR 21 AGI 22 INT 19 (sum 62, 62 * 0.45 = 27.9 -> +27), dmg 22..32 avg 27 -> 54.
    let (mut s, [am, axe, aba, _foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE),
        Seat::rad(Hero::AXE).offset(0, 200),
        Seat::rad(Hero::ABADDON).offset(0, -200),
        Seat::dire(Hero::LINA).east(600),
    ]);

    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(25, 6));
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(aba)
        .armor
        .assert_eq(fixed!(-1) + Fixed::from_ratio(22, 6));
    s.observe(aba).attack_damage.assert_eq(54);

    // Equip 1x Blade of Alacrity (+10 AGI).
    s.hero(am).item("item_blade_of_alacrity");
    s.hero(axe).item("item_blade_of_alacrity");
    s.hero(aba).item("item_blade_of_alacrity");
    s.advance(100.ms());

    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(35, 6));
    s.observe(am).attack_damage.assert_eq(66);
    s.observe(axe).armor.assert_eq(Fixed::from_ratio(28, 6));
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(aba)
        .armor
        .assert_eq(fixed!(-1) + Fixed::from_ratio(32, 6));
    // UNI: 72 * 0.45 = 32.4 -> floor 32, avg base 27 -> 59.
    s.observe(aba).attack_damage.assert_eq(59);

    // Second copy stacks linearly (+20 AGI total).
    s.hero(am).item("item_blade_of_alacrity");
    s.advance(100.ms());
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(45, 6));
    s.observe(am).attack_damage.assert_eq(76);

    // Drop one copy adjacent -> reverts to +10 AGI.
    s.hero(am)
        .drop_item("item_blade_of_alacrity", arena_east(40));
    s.advance(300.ms());
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(35, 6));
    s.observe(am).attack_damage.assert_eq(66);
}

/// Backpack removes `+10` Agility immediately; after staying in the backpack past 5s, returning
/// to an active slot outside a shop enforces the 6s backpack mute before restoring stats.
#[test]
fn blade_of_alacrity_backpack_loss_and_six_second_mute() {
    let (mut s, [am, _foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).item("item_blade_of_alacrity"),
        Seat::dire(Hero::LINA).east(600),
    );
    s.observe(am).attack_damage.assert_eq(66);
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(35, 6));

    s.hero(am).backpack("item_blade_of_alacrity", 0);
    s.advance(100.ms());
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(25, 6));

    // Stay in backpack >5s, then return to active slot 0 -> muted for 6s.
    s.advance(5.2.s());
    s.hero(am).unbackpack("item_blade_of_alacrity", 0);
    s.advance(3.s());
    s.observe(am).attack_damage.assert_eq(56);
    s.advance(3.2.s());
    s.observe(am).attack_damage.assert_eq(66);
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(35, 6));
}

/// Live Dota 7029: moving an item that was already active in inventory into the backpack and back
/// out 0.1s later (outside any shop) triggers the 6s backpack mute immediately (no 5s first-entry
/// grace for active->backpack swaps): `56`, not `66`.
#[test]
fn blade_of_alacrity_active_to_backpack_quick_return_applies_six_second_mute() {
    let (mut s, [am, _foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).item("item_blade_of_alacrity"),
        Seat::dire(Hero::LINA).east(600),
    );
    // Control (passes in both engines): active item grants +10 AGI (66 dmg), backpack loses it (56).
    s.observe(am).attack_damage.assert_eq(66);
    s.hero(am).backpack("item_blade_of_alacrity", 0);
    s.advance(100.ms());
    s.observe(am).attack_damage.assert_eq(56);

    // Quick return after 0.1s in backpack (outside any shop): live Dota 7029 applies 6s mute.
    s.hero(am).unbackpack("item_blade_of_alacrity", 0);
    s.advance(3.s());
    s.observe(am).attack_damage.assert_eq(56);
    s.advance(3.2.s());
    s.observe(am).attack_damage.assert_eq(66);
}

/// Manta illusions inherit `+10` Agility armor and attack-damage scaling, and Break/Mute do not
/// disable passive stats; passive Blade of Alacrity cannot be activated.
#[test]
fn blade_of_alacrity_illusion_inheritance_break_mute_and_non_activatable() {
    let (mut s, [am, foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).items(["item_blade_of_alacrity", "item_manta"]),
        Seat::dire(Hero::LINA).east(600),
    );
    // AM L1 with Manta (+10 STR, +26 AGI, +10 INT) + Blade (+10 AGI) = 61 AGI -> armor 2 + 61/6 = 73/6.
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(61, 6));

    // Break and Mute do NOT remove passive Blade of Alacrity stats.
    s.hero(foe).control(am, ControlKind::Break, 2.s());
    s.hero(foe).control(am, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.observe(am).broken.assert_true();
    s.observe(am).muted.assert_true();
    s.observe(am)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(61, 6));
    s.advance(2.1.s());

    // Manta illusion inherits Agility armor (2 + 61/6 = 12.1667).
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(am, 0);
    s.observe(ill)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(61, 6));

    s.hero(am)
        .try_use_item("item_blade_of_alacrity")
        .expect_any_rejected();
}

/// `+10` Agility also increases attack speed (+10 AS), measurably shortening melee hit cadence
/// against a ranged hero (Lina, zero innate melee damage block) using Pudge (zero L1 stat innate).
#[test]
fn blade_of_alacrity_agility_attack_speed_cadence() {
    // Pudge L1: BAT 1.7, base AS 100, AGI 13 -> AS 113 (1.5044s/hit), dmg 70..76.
    // With 5x Blade of Alacrity (+50 AGI -> AS 163): 1.7 / 1.63 = 1.0429s/hit.
    // Over 3.8s after first hit:
    //   bare (1.504s): 3 hits (t=0, 1.50, 3.01; next 4.51s).
    //   5x Blade (1.043s): 4 hits (t=0, 1.04, 2.09, 3.13; next 4.17s).
    // Pudge 70..76 vs Lina L1 armor 3.5 (factor 1/1.21 = 0.82645) -> 57.85..62.81/hit.
    // 3 hits = 173..=189; 4 hits = 231..=252 (cleanly disjoint, zero melee block or innate bias!).
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(130).passive(),
    ]);

    let m0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(3.8.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m0, lina)
        .by_attack()
        .assert_in(Interval::data(
            "3 Pudge hits vs Lina (3.5 armor) at 113 AS (1.504s period)",
            173..=189,
        ));

    s.hero(lina).set_pools(100, 100);
    for _ in 0..5 {
        s.hero(pudge).item("item_blade_of_alacrity");
    }
    s.advance(1.6.s());
    let m1 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(3.8.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m1, lina)
        .by_attack()
        .assert_in(Interval::data(
            "4 Pudge hits vs Lina (3.5 armor) at 163 AS (+50 AGI, 1.043s period)",
            231..=252,
        ));
}

/// Blade of Alacrity auto-combines with Band of Elvenskin + Recipe: Yasha into Yasha, and with
/// Point Booster + Ogre Axe + Staff of Wizardry into Aghanim's Scepter.
#[test]
fn blade_of_alacrity_auto_combines_into_yasha_and_aghanims_scepter() {
    let (mut s, [am, _foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).item("item_blade_of_alacrity"),
        Seat::dire(Hero::LINA).east(600),
    );
    s.hero(am)
        .item("item_boots_of_elves")
        .item("item_recipe_yasha");
    s.advance(200.ms());
    s.observe(am).item("item_yasha").has.assert_true();
    s.observe(am)
        .item("item_blade_of_alacrity")
        .has
        .assert_false();

    s.hero(am)
        .item("item_blade_of_alacrity")
        .item("item_point_booster")
        .item("item_ogre_axe")
        .item("item_staff_of_wizardry");
    s.advance(200.ms());
    s.observe(am)
        .item("item_ultimate_scepter")
        .has
        .assert_true();
    s.observe(am)
        .item("item_blade_of_alacrity")
        .has
        .assert_false();
}

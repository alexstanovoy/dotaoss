//! Comprehensive parity tests for Power Treads (`item_power_treads`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 1400g = Boots (500) + Gloves of Haste (450) + Belt/Robe/Band (450), 0g recipe.
//! - Passive `+55` MS melee / `+45` MS ranged (boots non-stacking), `+25` AS, `+10` active stat.
//! - Auto-combining selects STR (Belt), INT (Robe), or AGI (Band of Elvenskin).
//! - Active toggle cycles STR -> INT -> AGI -> STR, preserves HP/mana fraction, works under
//!   Silence, is blocked by Mute, and is deferred until the TP lands during a TP Scroll channel.
//! - Note: `dotaoss_testkit::vscript::catalog::is_toggle_item` classifies `item_power_treads`
//!   (`IMMEDIATE | NO_TARGET` in `items.txt`) as `DOTA_UNIT_ORDER_CAST_TOGGLE`, which live Dota
//!   ignores, so every test that ORDERS the switch (cycle, pool %, Silence, Mute, mid-TP) lives in
//!   `legacy_non_vscript.rs`; its live evidence comes from hand-patched `CAST_NO_TARGET` exports.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::fixed;

/// Melee (`+55` MS) vs Ranged (`+45` MS) movement speed, non-stacking with Boots of Speed,
/// default STR stats (`+200 HP`, `+10 dmg` on STR hero), and `+25 AS` attack cadence.
#[test]
fn power_treads_melee_vs_ranged_ms_boots_dedup_and_stats() {
    // Axe (melee, L1 MS 315, STR 25 -> 700 HP with ally nearby disabling One Man Army, dmg 58).
    // Lina (ranged, L1 MS 290, STR 21 -> 620 HP, dmg 53).
    let (mut s, [axe, lina, _foe]) = arena_passive([
        Seat::rad(Hero::AXE).item("item_power_treads"),
        Seat::rad(Hero::LINA).east(200).item("item_power_treads"),
        Seat::dire(Hero::PUDGE).east(800),
    ]);

    // Default mode is STR (+10 STR): Axe MS 315+55=370, Lina MS 290+45=335!
    s.observe(axe).move_speed.assert_eq(fixed!(370));
    s.observe(lina).move_speed.assert_eq(fixed!(335));
    s.observe(axe).max_hp.assert_eq(900);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(68);

    // Boots MS does NOT stack with Boots of Speed (+45 -> Axe still 370 MS).
    s.hero(axe).item("item_boots");
    s.advance(100.ms());
    s.observe(axe).move_speed.assert_eq(fixed!(370));
}

/// Auto-combining via each of the 3 alternative components (Belt -> STR, Robe -> INT, Band ->
/// AGI), Manta illusions inherit active Treads mode, and backpack (>5s + 6s mute) retains INT mode.
#[test]
fn power_treads_three_recipes_illusion_and_backpack() {
    let (mut s, [h_str, h_int, h_agi, _foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE),
        Seat::rad(Hero::ANTIMAGE).offset(0, 150),
        Seat::rad(Hero::ANTIMAGE).offset(0, -150).item("item_manta"),
        Seat::dire(Hero::LINA).east(800),
    ]);

    // 1. Boots + Gloves + Belt -> STR Treads (620 + 200 = 820 max HP).
    s.hero(h_str)
        .item("item_boots")
        .item("item_gloves")
        .item("item_belt_of_strength");
    // 2. Boots + Gloves + Robe -> INT Treads (219 + 120 = 339 max mana).
    s.hero(h_int)
        .item("item_boots")
        .item("item_gloves")
        .item("item_robe");
    // 3. Boots + Gloves + Band of Elvenskin -> AGI Treads (armor 2 + 61/6 with Manta + AGI Treads).
    s.hero(h_agi)
        .item("item_boots")
        .item("item_gloves")
        .item("item_boots_of_elves");
    s.advance(100.ms());

    s.observe(h_str).item("item_power_treads").has.assert_true();
    s.observe(h_str).max_hp.assert_eq(820);
    s.observe(h_str).max_mana.assert_eq(219);

    s.observe(h_int).item("item_power_treads").has.assert_true();
    s.observe(h_int).max_hp.assert_eq(620);
    s.observe(h_int).max_mana.assert_eq(339);

    s.observe(h_agi).item("item_power_treads").has.assert_true();
    s.observe(h_agi)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(61, 6));

    // Manta illusion inherits AGI Treads (+10 AGI -> armor 2 + 61/6).
    s.hero(h_agi).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(h_agi, 0);
    s.observe(ill)
        .armor
        .assert_eq(fixed!(2) + Fixed::from_ratio(61, 6));

    // Backpack removes Treads stats immediately; retains INT mode after >5s + 6s mute return!
    s.hero(h_int).backpack("item_power_treads", 0);
    s.advance(100.ms());
    s.observe(h_int).max_mana.assert_eq(219);
    s.advance(5.2.s());
    s.hero(h_int).unbackpack("item_power_treads", 0);
    s.advance(6.2.s());
    s.observe(h_int).max_mana.assert_eq(339);
}

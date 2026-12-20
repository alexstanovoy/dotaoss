//! Comprehensive parity tests for Clarity (`item_clarity`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 60g (Home Shop), stock 5/5, restock 120s, stackable consumable.
//! - Restores `+6` mana/s for `25s` (`+150` mana), cast range `250`, ally-castable at 100%.
//! - Dispellable (Basic), breaks on enemy hero damage, survives creep/self/barrier-absorbed damage.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Multi-beat mana timeline (`t = 5s, 12s, 20s, 25.5s, 28.5s`), charge stacking (`2 -> 1 -> 0`),
/// and recast refreshing duration without doubling the `+6/s` regen rate.
#[test]
fn clarity_mana_timeline_charges_and_recast_refresh() {
    // Anti-Mage L1: INT 12 -> max_mana 219, base mana_regen 0.6/s.
    // Clarity: +6.0 mana/s for 25s -> total 6.6/s while active.
    let (mut s, [am, _foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).item("item_clarity").pools(100, 0),
        Seat::dire(Hero::LINA).east(800),
    );
    // Grant second charge post-setup so both engines stack to 2 charges.
    s.hero(am).item("item_clarity");
    s.advance(100.ms());
    s.observe(am).item("item_clarity").charges.assert_eq(2);

    s.hero(am).use_item_on("item_clarity", am).until_cast();
    s.observe(am).item("item_clarity").charges.assert_eq(1);
    s.observe(am).has_effect(Ef::CLARITY).assert_true();

    // Mid-beat 1: t = 5s -> 5 * 6.6 = 33.0.
    s.advance(5.s());
    s.observe(am)
        .mana
        .assert_in(Interval::data("Clarity t=5s (5 * 6.6 = 33.0)", 31..=35));

    // Mid-beat 2: t = 12s -> 12 * 6.6 = 79.2.
    s.advance(7.s());
    s.observe(am)
        .mana
        .assert_in(Interval::data("Clarity t=12s (12 * 6.6 = 79.2)", 77..=82));

    // Mid-beat 3: t = 20s -> 20 * 6.6 = 132.0.
    s.advance(8.s());
    s.observe(am).mana.assert_in(Interval::data(
        "Clarity t=20s (20 * 6.6 = 132.0)",
        129..=135,
    ));

    // Recast second Clarity at t = 20s: refreshes 25s duration without stacking rate; item deleted at 0 charges.
    s.hero(am).set_vitals(None, Some(0));
    s.hero(am).use_item_on("item_clarity", am).until_cast();
    s.observe(am).item("item_clarity").has.assert_false();
    s.observe(am).has_effect(Ef::CLARITY).assert_true();

    // 10s after recast (past original 25s window): still active at single 6.6/s rate (~66 mana, not 126).
    s.advance(10.s());
    s.observe(am).has_effect(Ef::CLARITY).assert_true();
    s.observe(am).mana.assert_in(Interval::data(
        "Refreshed Clarity 10s after recast (single 6.6/s rate)",
        64..=69,
    ));

    // Wait past 25s from recast -> expires cleanly; +3s later gains only base 0.6/s regen (~1.8 mana).
    s.advance(15.5.s());
    s.observe(am).has_effect(Ef::CLARITY).assert_false();
    s.observe(am).mana.assert_in(Interval::data(
        "Refreshed Clarity expired at 25.5s (150 + 25.5 * 0.6 = 165.3)",
        162..=169,
    ));
    s.advance(3.s());
    s.observe(am).mana.assert_in(Interval::data(
        "3s post-expiry only base 0.6/s regen (+1.8 mana)",
        164..=171,
    ));
}

/// Casting Clarity on an allied hero grants the full `+6` mana/s rate for `25s`, and enemy basic
/// dispel removes Clarity.
#[test]
fn clarity_ally_cast_full_rate_and_basic_dispel() {
    // Axe L1: INT 18 -> max_mana 291, base mana_regen 0.9/s. With Clarity -> 6.9/s.
    let (mut s, [lina, axe, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_clarity"),
        Seat::rad(Hero::AXE).east(200).pools(100, 0),
        Seat::dire(Hero::LION).east(900),
    ]);

    s.hero(lina).use_item_on("item_clarity", axe).until_cast();
    s.observe(lina).item("item_clarity").has.assert_false();
    s.observe(axe).has_effect(Ef::CLARITY).assert_true();
    s.observe(lina).has_effect(Ef::CLARITY).assert_false();

    // After 10s ally gained ~69 mana (full 6.0/s + 0.9/s base).
    s.advance(10.s());
    s.observe(axe).mana.assert_in(Interval::data(
        "Ally Clarity t=10s (10 * 6.9 = 69)",
        67..=72,
    ));

    // Basic dispel removes Clarity immediately.
    s.dispel(axe, false, true);
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::CLARITY).assert_false();
}

/// Clarity breaks on enemy hero damage, but survives enemy lane creep damage, self HP-removal
/// (Soul Ring), and enemy hero magic damage fully absorbed by a Pipe barrier.
#[test]
fn clarity_breaks_on_hero_damage_survives_creep_self_and_barrier() {
    let (mut s, [am, lina]) = arena_facing([
        Seat::rad(Hero::ANTIMAGE)
            .items(["item_clarity", "item_soul_ring", "item_pipe"])
            .pools(100, 0)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(350)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Self HP-removal (Soul Ring) does NOT break Clarity.
    s.hero(am).use_item_on("item_clarity", am).until_cast();
    s.observe(am).has_effect(Ef::CLARITY).assert_true();
    s.hero(am).use_item("item_soul_ring").until_cast();
    s.advance(200.ms());
    s.observe(am).has_effect(Ef::CLARITY).assert_true();

    // 2. Enemy lane creep attack does NOT break Clarity.
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.unit(creep).attack(am).until_hit_on(am);
    s.unit(creep).stop();
    s.advance(100.ms());
    s.observe(am).has_effect(Ef::CLARITY).assert_true();
    s.hero(lina).destroy(creep);

    // 3. Enemy hero magic damage fully absorbed by Pipe barrier (450 vs 100 Dragon Slave) does NOT break Clarity.
    s.hero(am).use_item("item_pipe").until_cast();
    s.advance(100.ms());
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, am).until_cast();
    s.advance(600.ms());
    s.observe(am).has_effect(Ef::CLARITY).assert_true();

    // 4. Unblocked enemy hero attack breaks Clarity immediately.
    s.hero(lina).attack(am).until_hit_on(am);
    s.hero(lina).stop();
    s.advance(100.ms());
    s.observe(am).has_effect(Ef::CLARITY).assert_false();
}

/// Silence does NOT block Clarity while Mute blocks Clarity.
#[test]
fn clarity_silence_allows_and_mute_blocks() {
    let (mut s, [am, foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).item("item_clarity").pools(100, 0),
        Seat::dire(Hero::LINA).east(600),
    );
    s.hero(am).item("item_clarity");
    s.advance(100.ms());

    // Silence allows Clarity.
    s.hero(foe).control(am, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(am).silenced.assert_true();
    s.hero(am).use_item_on("item_clarity", am).until_cast();
    s.observe(am).has_effect(Ef::CLARITY).assert_true();
    s.advance(2.1.s());

    // Mute blocks Clarity (hard-stopping rejection last).
    s.hero(foe).control(am, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.observe(am).muted.assert_true();
    s.hero(am)
        .try_use_item_on("item_clarity", am)
        .expect_any_rejected();
}

/// Ordering Clarity on self (`UNIT_TARGET | IMMEDIATE`, no `IGNORE_CHANNEL`) while channeling a
/// Town Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP lands
/// (Clarity keeps its charge at `+0.1s`, the hero lands beside the Radiant fountain, then Clarity
/// consumes the charge right after landing); `dotaoss` breaks the channel and casts at once
/// (`match_world.rs` immediate-cast path calls `cancel_action` for every item without
/// `IGNORE_CHANNEL`).
#[test]
#[ignore = "pv3 RED: Clarity ordered mid-TP Scroll breaks the TP in dotaoss and consumes a charge at once (SOFT charges=0 at +0.1s, dist=11806) while live 7029 keeps the TP and consumes it only after the TP lands (act charges=1 at +0.1s, dist=200.57, item gone at +2.6s in both); match_world.rs immediate-cast path cancels channels for every non-IGNORE_CHANNEL item"]
fn clarity_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE).items(["item_clarity", "item_tpscroll"]),
        Seat::dire(Hero::LINA).east(800),
    );
    s.hero(axe).item("item_clarity");
    s.advance(100.ms());
    // Control (equal in both engines): ordered outside a channel it consumes one of two charges.
    s.hero(axe).use_item_on("item_clarity", axe).until_cast();
    s.observe(axe).item("item_clarity").charges.assert_eq(1);

    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item_on("item_clarity", axe);
    s.advance(100.ms());
    s.observe(axe).item("item_clarity").charges.assert_eq(1);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    // The deferred order spends the last charge right after the TP lands.
    s.observe(axe).item("item_clarity").has.assert_false();
}

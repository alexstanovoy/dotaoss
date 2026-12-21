//! Non-VScript shop economy, 3-recipe build, lock-combine, disassembly, and attribute-switch
//! order tests for Power Treads (`item_power_treads`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`, and
//! `player().gold()` are outside VScript oracle export, and because `dotaoss_testkit` exports the
//! Power Treads switch as `DOTA_UNIT_ORDER_CAST_TOGGLE` (`vscript/catalog.rs::is_toggle_item`),
//! which live Dota ignores for this `IMMEDIATE | NO_TARGET` item.

use dotaoss_proto::{Attribute, HeroId, ItemSlot, Order, RejectReason};
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn power_treads_three_shop_recipes_toggle_ends_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::AXE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(20_000);

    // 1. Boots (500) + Gloves (450) + Robe (450) = 1400g -> INT Treads; lock prevents combine.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_boots").buy("item_gloves");
    s.hero(hero).set_combine_lock("item_gloves", true);
    s.hero(hero).buy("item_robe");
    assert_eq!(g0 - s.player(hero).gold(), 1400);
    assert!(!s.view(hero).has_item("item_power_treads"));

    s.hero(hero).set_combine_lock("item_gloves", false);
    assert!(s.view(hero).has_item("item_power_treads"));
    assert_eq!(
        s.view(hero).try_item("item_power_treads").unwrap().mode,
        Some(Attribute::Intelligence)
    );

    // 2. Within 10s grace window (before toggling), disassembly succeeds and returns components.
    s.hero(hero).disassemble("item_power_treads");
    assert!(s.view(hero).has_item("item_boots"));
    assert!(s.view(hero).has_item("item_gloves"));
    assert!(s.view(hero).has_item("item_robe"));
    s.hero(hero)
        .set_combine_lock("item_boots", false)
        .set_combine_lock("item_gloves", false)
        .set_combine_lock("item_robe", false);
    assert!(s.view(hero).has_item("item_power_treads"));

    // 3. Toggling Power Treads ends the 10s disassemble window immediately!
    s.hero(hero).use_item("item_power_treads");
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 4. After 10s, sellback is 50% (700g).
    s.advance(11.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_power_treads");
    assert_eq!(s.player(hero).gold() - g1, 700);
}

/// STR -> INT -> AGI -> STR toggle cycle, 50% HP/mana pool fraction preservation on swap, and
/// toggling under Silence. Cross-verified live 20/20 + 13/13 against Dota 7029 using
/// `DOTA_UNIT_ORDER_CAST_NO_TARGET`; kept here because `dotaoss_testkit::vscript::catalog::is_toggle_item`
/// currently emits `DOTA_UNIT_ORDER_CAST_TOGGLE` for `item_power_treads`.
#[test]
fn power_treads_toggle_cycle_pool_percent_preservation_and_silence() {
    use dotaoss_scenarios::helpers::prelude::*;
    use dotaoss_testkit::{Interval, fixed};

    let (mut s, [axe, _ally, foe]) = arena_passive([
        Seat::rad(Hero::AXE).item("item_power_treads"),
        Seat::rad(Hero::LINA).east(200),
        Seat::dire(Hero::LINA).east(800),
    ]);

    // Set Axe to 50% HP (450/900) and 50% mana (145/291), toggle STR -> INT.
    s.hero(axe).set_vitals(Some(450), Some(145));
    s.hero(axe).use_item("item_power_treads");
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).max_mana.assert_eq(411);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(axe).hp.assert_in(Interval::data(
        "50% HP preserved on STR->INT swap (350/700)",
        349..=353,
    ));
    s.observe(axe).mana.assert_in(Interval::data(
        "50% mana preserved on STR->INT swap (205/411)",
        204..=208,
    ));

    // Silence still allows toggling INT -> AGI.
    s.hero(foe).control(axe, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(axe).use_item("item_power_treads");
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).armor.assert_eq(Fixed::from_ratio(28, 6));
    s.observe(axe).attack_damage.assert_eq(58);

    // Toggle AGI -> STR back to 900 HP, 3 armor, 68 dmg.
    s.hero(axe).use_item("item_power_treads");
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(900);
    s.observe(axe).armor.assert_eq(fixed!(3));
    s.observe(axe).attack_damage.assert_eq(68);
}

/// Ordering Power Treads (`IMMEDIATE | NO_TARGET`, no `IGNORE_CHANNEL`) while channeling a Town
/// Portal Scroll keeps the TP channel alive and defers the switch until the TP lands on live Dota 7029
/// (`max_hp` stays `920` at `+0.1s`, Axe lands `200.6u` from the Radiant fountain, then the switch to
/// INT runs: `720`). Live evidence comes from this test's export hand-patched to
/// `DOTA_UNIT_ORDER_CAST_NO_TARGET` (the unpatched `CAST_TOGGLE` export is ignored by live Dota, so it
/// passes vacuously; the same export's switch outside a channel moves `max_hp` `900 -> 700` live). In
/// `dotaoss`, the order cancels the TP channel and switches to INT at once (`max_hp = 720`, Axe stays
/// at `ARENA_WEST`, `distance = 11806`); oracle-replayable siblings with the same root cause:
/// `mekansm_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands` et al.
#[test]
#[ignore = "pv3 RED: Power Treads ordered mid-TP Scroll cancels the TP in dotaoss and switches at once (SOFT max_hp=720 at +0.1s, dist=11806) while live 7029 keeps the TP and switches only after it lands (act max_hp=920 at +0.1s, dist=200.57, max_hp=720 after landing; verified by a CAST_NO_TARGET-patched export, the CAST_TOGGLE export is vacuous)"]
fn power_treads_toggle_during_tp_scroll_does_not_cancel_tp() {
    use dotaoss_scenarios::helpers::prelude::*;
    use dotaoss_testkit::{Interval, fixed};

    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE).items(["item_power_treads", "item_tpscroll"]),
        Seat::dire(Hero::LINA).east(800),
    );
    s.hero(axe).refresh_hero(true, true);
    s.observe(axe).max_hp.assert_eq(920);

    // Start channeling TP Scroll to Radiant fountain (3s channel), order Power Treads at 1s.
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item("item_power_treads");
    s.advance(100.ms());
    // Live Dota 7029 defers non-IGNORE_CHANNEL Power Treads until the TP lands (stays STR 920 HP).
    s.observe(axe).max_hp.assert_eq(920);
    // TP completes at 3.0s -> Axe arrives near Radiant fountain!
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll completed near Radiant fountain",
            fixed!(0)..=fixed!(1200),
        ),
    );
    // The deferred switch to INT runs right after the TP lands (920 -> 720).
    s.observe(axe).max_hp.assert_eq(720);
}

/// Mute blocks the Power Treads switch (Silence does not, see the cycle test above). Kept here
/// because the oracle export orders the switch with `DOTA_UNIT_ORDER_CAST_TOGGLE`, which live Dota
/// ignores even when unmuted, so an exported rejection would pass vacuously.
#[test]
fn power_treads_mute_blocks_attribute_switch() {
    use dotaoss_scenarios::helpers::prelude::*;

    let (mut s, [axe, foe]) = arena_passive([
        Seat::rad(Hero::AXE).item("item_power_treads"),
        Seat::dire(Hero::LINA).east(800),
    ]);
    s.hero(foe).control(axe, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(axe)
        .try_use_item("item_power_treads")
        .expect_any_rejected();
}

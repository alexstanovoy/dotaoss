//! Comprehensive parity tests for Witch Doctor's innate Gris-Gris (`item_grisgris`).
//!
//! Verified against live Dota 7.42a (`build 7029`): Witch Doctor spawns with `item_grisgris` and
//! its passive counter modifier (`modifier_item_grisgris_counter`), other heroes do not spawn with
//! it, and `item_grisgris` persists across death and respawn. Consumption (`ItemCanBeConsumed = 1`,
//! which uses `DOTA_UNIT_ORDER_CONSUME_ITEM` rather than `CAST_NO_TARGET` in Source 2), exact
//! `+1g/3s` passive gold accrual, `100%` death-gold capture, non-droppable/non-backpackable rules,
//! and reliable-gold payout on consumption are verified in `legacy_non_vscript`.

mod legacy_non_vscript;

use dotaoss_proto::DamageKind;
use dotaoss_scenarios::helpers::prelude::*;

/// Witch Doctor spawns with `item_grisgris` and `modifier_item_grisgris_counter` (while Sven does
/// not), and `item_grisgris` persists across death and respawn (`ItemDroppable = 0`).
#[test]
fn grisgris_witch_doctor_spawn_counter_and_persists_on_death() {
    let (mut s, [wd, foe]) = duel(Seat::rad(Hero::WITCH_DOCTOR), sven_at(500));

    s.observe(wd).item("item_grisgris").has.assert_true();
    s.observe(wd).has_effect(Ef::GRISGRIS_COUNTER).assert_true();
    s.observe(foe).item("item_grisgris").has.assert_false();

    // Kill Witch Doctor -> Gris-Gris persists through death and respawn (unlike Gem/Rapier).
    s.hero(foe).hit(wd, 5000, DamageKind::Pure);
    s.wait_for_death(wd, 1.s());
    s.observe(wd).alive.assert_false();
    s.advance(16.s());
    s.observe(wd).alive.assert_true();
    s.observe(wd).item("item_grisgris").has.assert_true();
    s.observe(wd).has_effect(Ef::GRISGRIS_COUNTER).assert_true();
}

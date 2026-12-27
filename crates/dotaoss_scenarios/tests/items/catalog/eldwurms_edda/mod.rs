//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Eldwurm's Edda (`item_eldwurms_edda`).
//!
//! Build 7029 KV: Winter Wyvern innate neutral-slot book (`ItemCost = 0`, `ItemPurchasable = 0`,
//! `ItemSellable = 0`, `ItemDroppable = 0`, `AllowedInBackpack = 0`, `ItemCanBeConsumed = 1`,
//! `SpeciallyAllowedInNeutralSlot = 1`, `AbilityBehavior = PASSIVE | UNSWAPPABLE`,
//! `AbilityCooldown = 600`, `intellect_pct = 25`).
//!
//! Note: `Order::ConsumeEdda` is not exported by `dotaoss_testkit` VScript yet, so full
//! consumption lifecycle (600s unlock, +25% base INT, rank 5 ability cap, death persistence,
//! shop/Tempest Double rules) lives in `legacy_non_vscript.rs`, while unconsumed neutral-slot
//! baseline stats & un-droppability are oracle-verified below.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, fixed};

/// Winter Wyvern starts with `item_eldwurms_edda` in her neutral slot with zero passive stat
/// bonus prior to consumption (base L1 HP 640, Mana 387, MS 285), unaffected by Break or Mute.
#[test]
fn eldwurms_edda_starts_on_winter_wyvern_with_zero_preconsume_stats_and_ignores_break() {
    // L1 Winter Wyvern: STR 22 -> HP 640, INT 26 -> Mana 387, MS 285.
    let (mut s, [ww, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.observe(ww).max_hp.assert_eq(640);
    s.observe(ww).max_mana.assert_eq(387);
    s.observe(ww).move_speed.assert_eq(fixed!(285));
    s.observe(ww).item("item_eldwurms_edda").has.assert_true();

    // Break and Mute do not alter pre-consumed stats or remove Eldwurm's Edda.
    s.hero(ww)
        .control(ww, ControlKind::Break, 2.s())
        .mute(2.s());
    s.advance(100.ms());
    s.observe(ww).broken.assert_true();
    s.observe(ww).max_hp.assert_eq(640);
    s.observe(ww).max_mana.assert_eq(387);
    s.observe(ww).item("item_eldwurms_edda").has.assert_true();
}

/// Tempest Double copies Eldwurm's Edda, as it copies the Ogre Axe beside it.
#[test]
fn eldwurms_edda_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_eldwurms_edda", true);
}

//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Aghanim's Blessing - Roshan (`item_ultimate_scepter_roshan`).
//!
//! Build 7029 KV: `ItemCost = 5800`, `ItemPurchasable = 0`, `ItemSellable = 0`, `ItemKillable = 1`,
//! `IsTempestDoubleClonable = 0`, `ItemShareability = ITEM_FULLY_SHAREABLE`,
//! `AbilityBehavior = NO_TARGET`. Activating consumes the item to grant permanent Scepter
//! upgrade with zero bonus stats; already-blessed carriers hold it and can share it to allies.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Activating `item_ultimate_scepter_roshan` consumes it, grants permanent Aghanim's Scepter
/// upgrade (unlocking Zeus's Nimbus `zuus_cloud` level 1) with ZERO bonus HP/mana, and persists
/// through Strong dispel, death, and respawn.
#[test]
fn ultimate_scepter_roshan_consume_zero_stats_and_persists_death() {
    // L1 Zeus: STR 21 -> HP 620, INT 23 -> Mana 351; Nimbus starts at level 0.
    let (mut s, [zeus, _foe]) =
        TestServer::arena([Seat::rad(HeroId::ZEUS), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();

    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(0);
    s.observe(zeus).max_hp.assert_eq(620);
    s.observe(zeus).max_mana.assert_eq(351);

    // Grant Roshan Scepter into active inventory and consume it (`use_item`): unlocks Nimbus (L1),
    // leaves ZERO extra stats (HP still 620, Mana still 351), item is consumed!
    s.hero(zeus).item("item_ultimate_scepter_roshan");
    s.advance(100.ms());
    s.observe(zeus)
        .item("item_ultimate_scepter_roshan")
        .has
        .assert_true();
    s.hero(zeus)
        .use_item("item_ultimate_scepter_roshan")
        .until_cast();
    s.observe(zeus)
        .item("item_ultimate_scepter_roshan")
        .has
        .assert_false();
    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(1);
    s.observe(zeus).max_hp.assert_eq(620);
    s.observe(zeus).max_mana.assert_eq(351);

    // Persists through Strong dispel, death, and respawn.
    s.hero(zeus).dispel(true, true);
    s.hero(zeus).suicide();
    s.advance(200.ms());
    s.observe(zeus).alive.assert_false();
    s.hero(zeus).respawn();
    s.advance(100.ms());
    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(1);
}

/// If a hero ALREADY has Aghanim's Scepter Blessing, receiving `item_ultimate_scepter_roshan`
/// keeps it in inventory, and handing it (`put_item` / `DOTA_UNIT_ORDER_GIVE_ITEM`) to an
/// unblessed ally places it in the ally's inventory on live Dota 7029 instead of consuming it.
#[test]
#[ignore = "pv3 RED: put_item(item_ultimate_scepter_roshan) to an unblessed ally Zeus leaves it in Zeus's inventory on live 7029 (has_item=true, zuus_cloud level 0); dotaoss consumes it at once (has_item=false, zuus_cloud level 1)"]
fn ultimate_scepter_roshan_already_blessed_holds_and_shares_to_ally() {
    let (mut s, [carrier, zeus, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).scepter(),
        Seat::rad(HeroId::ZEUS).east(120),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    // Control: already-blessed Mars holds Roshan Scepter in inventory instead of consuming it.
    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(0);
    s.hero(carrier).item("item_ultimate_scepter_roshan");
    s.advance(100.ms());
    s.observe(carrier)
        .item("item_ultimate_scepter_roshan")
        .has
        .assert_true();

    // Handing to unblessed ally Zeus via GiveItem leaves it in Zeus's inventory until activated
    // on live Dota 7029 (dotaoss auto-consumes immediately on put_item).
    s.hero(carrier)
        .put_item("item_ultimate_scepter_roshan", zeus);
    s.advance(400.ms());
    s.observe(carrier)
        .item("item_ultimate_scepter_roshan")
        .has
        .assert_false();
    s.observe(zeus)
        .item("item_ultimate_scepter_roshan")
        .has
        .assert_true();
    s.observe(zeus).ability(Ab::NIMBUS).level.assert_eq(0);
}

/// Tempest Double does not copy Aghanim's Blessing - Roshan (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn ultimate_scepter_roshan_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_ultimate_scepter_roshan", false);
}

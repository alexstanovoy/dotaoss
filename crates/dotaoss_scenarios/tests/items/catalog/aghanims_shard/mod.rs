//! Comprehensive parity scenarios for Aghanim's Shard (`item_aghanims_shard`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 1400, permanent consumed upgrade (`ItemPermanent = 0`),
//! `ItemStockInitial = 0`, `ItemStockMax = 1`, `ItemInitialStockTime = 990.0` (15:00 match clock),
//! `ItemStockTime = 1`.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn aghanims_shard_grants_no_stats_unlocks_abilities_and_persists_through_death() {
    // Crystal Maiden L1: STR 17 (HP 540), AGI 16 (armor 16/6), INT 20 (mana 315), MS 280.
    // Aghanim's Shard grants zero passive stat bonuses, unlocks Shard abilities at level 1
    // (Crystal Clone, Dead in the Water, Voodoo Switcheroo), and persists through death.
    let (mut s, [cm, tide, wd, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).shard(),
        Seat::rad(HeroId::TIDEHUNTER).east(-150).shard(),
        Seat::rad(HeroId::WITCH_DOCTOR).east(-300).shard(),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();

    s.observe(cm).item("item_aghanims_shard").has.assert_false();
    s.observe(cm).ability(Ab::CRYSTAL_CLONE).level.assert_eq(1);
    s.observe(cm).max_hp.assert_eq(540);
    s.observe(cm).max_mana.assert_eq(315);
    s.observe(cm)
        .armor
        .assert_ratio(16, 6, "Shard adds zero armor to L1 Crystal Maiden");
    s.observe(cm).move_speed.assert_eq(fx(280));

    s.observe(tide)
        .ability(Ab::DEAD_IN_THE_WATER)
        .level
        .assert_eq(1);
    s.observe(wd)
        .ability(Ab::VOODOO_SWITCHEROO)
        .level
        .assert_eq(1);

    // Crystal Clone is immediately castable and enters 12 s cooldown.
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(100))
        .until_cast();
    s.observe(cm)
        .ability(Ab::CRYSTAL_CLONE)
        .cooldown
        .assert_in(Interval::data(
            "Crystal Clone 12 s cooldown",
            11.s()..=12.1.s(),
        ));

    // Permanent upgrade survives death and respawn.
    s.hero(foe).destroy(wd);
    s.wait_death(wd);
    s.observe(wd).alive.assert_false();
    s.hero(wd).respawn();
    s.advance(200.ms());
    s.observe(wd).alive.assert_true();
    s.observe(wd)
        .ability(Ab::VOODOO_SWITCHEROO)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Cheat::Item(item_aghanims_shard) leaves item_aghanims_shard unconsumed in inventory (live Dota 7029 consumes immediately -> has_item=false; dotaoss has_item=true)"]
fn aghanims_shard_grant_item_auto_consumes_immediately_out_of_inventory() {
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(cm).ability(Ab::CRYSTAL_CLONE).level.assert_eq(0);

    // Granting item_aghanims_shard unlocks Crystal Clone (control passes in both engines) AND
    // must immediately consume the item out of inventory (live Dota 7029: false; dotaoss: true).
    s.hero(cm).item("item_aghanims_shard");
    s.advance(100.ms());
    s.observe(cm).ability(Ab::CRYSTAL_CLONE).level.assert_eq(1);
    s.observe(cm).item("item_aghanims_shard").has.assert_false();
}

#[test]
#[ignore = "pv3 RED: granting item_aghanims_shard with 6 full slots overflows to backpack without consuming or unlocking shard ability (live Dota 7029: has_item=false, voodoo_switcheroo=1; dotaoss: has_item=true, level=0)"]
fn aghanims_shard_grant_item_consumes_cleanly_with_six_full_active_slots() {
    let (mut s, [wd, tide]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR).items([
            ItemId::IRON_BRANCH,
            ItemId::IRON_BRANCH,
            ItemId::IRON_BRANCH,
            ItemId::IRON_BRANCH,
            ItemId::IRON_BRANCH,
            ItemId::IRON_BRANCH,
        ]),
        Seat::rad(HeroId::TIDEHUNTER).east(300),
    ])
    .passive()
    .build();

    // Control: Tidehunter with empty bag unlocks Dead in the Water when granted item_aghanims_shard.
    s.hero(tide).item("item_aghanims_shard");
    s.hero(wd).item("item_aghanims_shard");
    s.advance(100.ms());
    s.observe(tide)
        .ability(Ab::DEAD_IN_THE_WATER)
        .level
        .assert_eq(1);

    // Witch Doctor with 6 full active slots must also consume the Shard and unlock Voodoo Switcheroo.
    s.observe(wd).item("item_aghanims_shard").has.assert_false();
    s.observe(wd)
        .ability(Ab::VOODOO_SWITCHEROO)
        .level
        .assert_eq(1);
}

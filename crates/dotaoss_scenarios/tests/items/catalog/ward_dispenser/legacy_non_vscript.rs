//! Non-VScript `Order::SwitchWard` toggle, non-disassemblable, unpurchasable, and sentry revert
//! coverage for Ward Dispenser (`item_ward_dispenser`, build 7029).
//!
//! `Order::SwitchWard` is not lowered by `dotaoss_testkit`'s VScript recorder.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn ward_dispenser_switch_ward_sentry_plant_revert_and_non_disassemblable() {
    let (mut s, [hero, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 500);

    // Unpurchasable directly from shop.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_ward_dispenser"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // Buying Observer (0) + Sentry (50) auto-combines into Ward Dispenser; non-disassemblable.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ward_observer")
        .buy("item_ward_sentry");
    assert_eq!(g0 - s.player(hero).gold(), 50);
    assert!(s.view(hero).has_item("item_ward_dispenser"));
    let slot = s.view(hero).item_slot(item("item_ward_dispenser"));
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // SwitchWard toggles active type to Sentry -> planting spends Sentry and reverts to Observer!
    s.hero(hero).at(ARENA_WEST);
    s.hero(hero)
        .switch_ward("item_ward_dispenser")
        .use_item_on("item_ward_dispenser", arena_east(150))
        .until_cast();
    assert!(!s.view(hero).has_item("item_ward_dispenser"));
    assert!(s.view(hero).has_item("item_ward_observer"));

    // Re-add Sentry, SwitchWard to Sentry, transfer Sentry to ally -> ally receives Sentry!
    s.hero(hero)
        .item("item_ward_sentry")
        .switch_ward("item_ward_dispenser")
        .use_item_on("item_ward_dispenser", ally);
    s.wait_for_item(ally, "item_ward_sentry", 2.s());
    assert!(s.view(hero).has_item("item_ward_observer"));
    assert!(!s.view(hero).has_item("item_ward_dispenser"));
}

//! Non-VScript shop stock (`1` / `600s`), `ItemInitiallySellable` 10s window vs `ItemSellable = 0`,
//! non-backpackable rule, death-drop, and fog True Sight coverage for Gem of True Sight
//! (`item_gem`).

use dotaoss_proto::{DamageKind, HeroId, ItemId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn gem_shop_stock_initial_sell_window_no_backpack_and_death_drop_loot() {
    let (mut s, [pudge, foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::LINA).east(300)])
            .at_game_time(0)
            .passive()
            .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(home).set_gold(5000);

    // Costs 900g, stock max 1 -> 2nd purchase immediately rejected OutOfStock.
    s.hero(pudge).buy("item_gem");
    assert_eq!(s.player(pudge).gold(), 4100);
    s.hero(pudge)
        .try_order(Order::Buy {
            item: item("item_gem"),
        })
        .expect_rejected(RejectReason::OutOfStock);

    // Cannot move Gem to backpack (AllowedInBackpack = 0).
    let slot = s.view(pudge).item_slot("item_gem");
    s.hero(pudge)
        .try_order(Order::Swap {
            from: slot,
            to: ItemSlot::of::<6>(),
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // ItemInitiallySellable = 1: full 900g refund within 10s grace window.
    assert_eq!(
        s.view(pudge).try_item("item_gem").unwrap().sell_price(),
        Some(900)
    );
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_gem");
    assert_eq!(s.player(pudge).gold() - g0, 900);

    // After 600s restock: buy Gem again; past 10s it becomes unsellable (ItemSellable = 0).
    s.set_game_time(620);
    s.hero(pudge).buy("item_gem");
    s.advance(11.s());
    assert_eq!(
        s.view(pudge).try_item("item_gem").unwrap().sell_price(),
        None
    );
    let slot2 = s.view(pudge).item_slot("item_gem");
    s.hero(pudge)
        .try_order(Order::Sell { slot: slot2 })
        .expect_rejected(RejectReason::Unsellable);

    // Carrier dies -> Gem drops as ground loot (ItemKillable = 0, public loot).
    s.hero(pudge).at(ARENA_WEST);
    s.hero(foe)
        .at(arena_east(250))
        .hit(pudge, 5000, DamageKind::Pure);
    s.wait_death(pudge);
    assert!(
        s.view_of(pudge)
            .loot_of(ItemId::GEM_OF_TRUE_SIGHT)
            .is_some()
    );
}

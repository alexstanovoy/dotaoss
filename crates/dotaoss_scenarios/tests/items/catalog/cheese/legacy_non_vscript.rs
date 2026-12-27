//! Non-VScript shop (unpurchasable), 500g sellback, and dropped net-worth exclusion parity tests
//! for Cheese (`item_cheese`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn cheese_unpurchasable_500g_sellback_and_dropped_net_worth_exclusion() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1).at(ARENA_WEST)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 5_000);

    // 1. Unpurchasable in shop (`ItemPurchasable = 0`).
    s.hero(axe)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_cheese").unwrap(),
        })
        .expect_any_rejected();

    // 2. Dropped Cheese exits net worth (`ItemContributesToNetWorthWhenDropped = 0`),
    //    and selling Cheese yields 500g (50% of 1000g).
    s.hero(axe).item("item_cheese");
    s.advance(100.ms());
    assert_eq!(
        s.view(axe).try_item("item_cheese").unwrap().sell_price(),
        Some(500)
    );
    let nw_with = s.player(axe).current_net_worth().unwrap();
    s.hero(axe)
        .drop_item("item_cheese", home + dotaoss_proto::Vec2::from_ints(40, 0));
    s.wait_for_loot(axe, "item_cheese", 1.s());
    assert!(s.player(axe).current_net_worth().unwrap() <= nw_with - 500);

    // Fresh Cheese sold at shop yields +500g.
    s.hero(axe).item("item_cheese");
    s.advance(100.ms());
    let g0 = s.player(axe).gold();
    s.hero(axe).sell("item_cheese");
    assert_eq!(s.player(axe).gold() - g0, 500);
}

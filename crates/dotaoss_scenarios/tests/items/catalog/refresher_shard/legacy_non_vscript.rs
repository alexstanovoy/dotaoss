//! Non-VScript shop (unpurchasable), 500g sellback, and dropped net-worth exclusion parity tests
//! for Refresher Shard (`item_refresher_shard`).

use dotaoss_proto::{HeroId, Order, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn refresher_shard_unpurchasable_500g_sellback_and_dropped_net_worth_exclusion() {
    let (mut s, [lina]) = TestServer::arena([Seat::rad(HeroId::LINA).level(6)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lina).at(home).stop();
    s.set_unreliable_gold(lina, 5_000);

    // 1. Unpurchasable in shop (`ItemPurchasable = 0`).
    s.hero(lina)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_refresher_shard").unwrap(),
        })
        .expect_any_rejected();

    // 2. Dropped Refresher Shard exits net worth (`ItemContributesToNetWorthWhenDropped = 0`),
    //    and selling yields 500g (50% of 1000g).
    s.hero(lina).item("item_refresher_shard");
    s.advance(100.ms());
    assert_eq!(
        s.view(lina)
            .try_item("item_refresher_shard")
            .unwrap()
            .sell_price(),
        Some(500)
    );
    let nw_with = s.player(lina).current_net_worth().unwrap();
    s.hero(lina)
        .drop_item("item_refresher_shard", home + Vec2::from_ints(40, 0));
    s.wait_for_loot(lina, "item_refresher_shard", 1.s());
    assert!(s.player(lina).current_net_worth().unwrap() <= nw_with - 500);

    s.hero(lina).item("item_refresher_shard");
    s.advance(100.ms());
    let g0 = s.player(lina).gold();
    s.hero(lina).sell("item_refresher_shard");
    assert_eq!(s.player(lina).gold() - g0, 500);
}

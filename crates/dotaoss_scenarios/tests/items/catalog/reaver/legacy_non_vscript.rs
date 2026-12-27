//! Non-VScript Secret Shop and sellback coverage for Reaver (`item_reaver`).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn reaver_secret_shop_only_cost_refund_and_sellback() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(sven).at(fountain).set_gold(6000);

    // Reaver is a Secret Shop item: buying at base fountain is rejected.
    s.hero(sven)
        .try_order(Order::Buy {
            item: item("item_reaver"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    assert_eq!(s.player(sven).gold(), 6000);

    // Buying at the Secret Shop succeeds and costs 2800 gold.
    s.hero(sven).at(secret).buy("item_reaver");
    assert_eq!(s.player(sven).gold(), 3200);
    assert!(s.view(sven).has_item("item_reaver"));

    // Within 10s grace window: full 2800 gold refund.
    s.advance(5.s());
    let g_before_refund = s.player(sven).gold();
    s.hero(sven).sell("item_reaver");
    assert_eq!(s.player(sven).gold() - g_before_refund, 2800);

    // Past 10s grace window: 50% sellback (1400 gold).
    s.hero(sven).buy("item_reaver");
    s.advance(11.s());
    let g_before_sell = s.player(sven).gold();
    s.hero(sven).sell("item_reaver");
    assert_eq!(s.player(sven).gold() - g_before_sell, 1400);
}

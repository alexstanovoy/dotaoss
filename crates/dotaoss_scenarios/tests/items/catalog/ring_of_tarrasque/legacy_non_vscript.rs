//! Non-VScript Secret Shop and sellback coverage for Ring of Tarrasque
//! (`item_ring_of_tarrasque`).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn ring_of_tarrasque_secret_shop_only_cost_refund_and_sellback() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(sven).at(fountain).set_gold(4000);

    // Ring of Tarrasque is a Secret Shop item: buying at base fountain is rejected.
    s.hero(sven)
        .try_order(Order::Buy {
            item: item("item_ring_of_tarrasque"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    assert_eq!(s.player(sven).gold(), 4000);

    // Buying at the Secret Shop succeeds and costs 1700 gold.
    s.hero(sven).at(secret).buy("item_ring_of_tarrasque");
    assert_eq!(s.player(sven).gold(), 2300);
    assert!(s.view(sven).has_item("item_ring_of_tarrasque"));

    // Within 10s grace window: full 1700 gold refund.
    s.advance(5.s());
    let g_before_refund = s.player(sven).gold();
    s.hero(sven).sell("item_ring_of_tarrasque");
    assert_eq!(s.player(sven).gold() - g_before_refund, 1700);

    // Past 10s grace window: 50% sellback (850 gold).
    s.hero(sven).buy("item_ring_of_tarrasque");
    s.advance(11.s());
    let g_before_sell = s.player(sven).gold();
    s.hero(sven).sell("item_ring_of_tarrasque");
    assert_eq!(s.player(sven).gold() - g_before_sell, 850);
}

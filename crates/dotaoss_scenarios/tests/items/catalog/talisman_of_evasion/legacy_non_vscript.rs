//! Non-VScript Secret Shop and sellback coverage for Talisman of Evasion
//! (`item_talisman_of_evasion`).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn talisman_of_evasion_secret_shop_only_cost_refund_and_sellback() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(sven).at(fountain).set_gold(3000);

    // Talisman of Evasion is a Secret Shop item: base fountain purchase is rejected.
    s.hero(sven)
        .try_order(Order::Buy {
            item: item("item_talisman_of_evasion"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    assert_eq!(s.player(sven).gold(), 3000);

    // Secret Shop purchase succeeds and costs 1300 gold.
    s.hero(sven).at(secret).buy("item_talisman_of_evasion");
    assert_eq!(s.player(sven).gold(), 1700);
    assert!(s.view(sven).has_item("item_talisman_of_evasion"));

    // Within 10s grace window: full 1300 gold refund.
    s.advance(5.s());
    let g_before_refund = s.player(sven).gold();
    s.hero(sven).sell("item_talisman_of_evasion");
    assert_eq!(s.player(sven).gold() - g_before_refund, 1300);

    // Past 10s grace window: 50% sellback (650 gold).
    s.hero(sven).buy("item_talisman_of_evasion");
    s.advance(11.s());
    let g_before_sell = s.player(sven).gold();
    s.hero(sven).sell("item_talisman_of_evasion");
    assert_eq!(s.player(sven).gold() - g_before_sell, 650);
}

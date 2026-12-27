//! Non-VScript Secret Shop enforcement, refund, and Radiance combine rules for Sacred Relic.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn relic_secret_shop_refund_and_radiance_combine() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 5000);

    // Secret Shop only: rejected at home fountain.
    let g0 = s.player(axe).gold();
    s.hero(axe)
        .try_order(Order::Buy {
            item: item("item_relic"),
        })
        .expect_any_rejected();
    assert_eq!(s.player(axe).gold(), g0);

    // Succeeds at Secret Shop for exact 3400g.
    s.hero(axe).at(secret).stop();
    s.advance(100.ms());
    let g_pre = s.player(axe).gold();
    s.hero(axe).buy("item_relic");
    assert_eq!(g_pre - s.player(axe).gold(), 3400);
    assert!(s.view(axe).has_item("item_relic"));

    // Within 10s: full 3400g refund.
    s.advance(4.s());
    assert_eq!(
        s.view(axe).try_item("item_relic").unwrap().sell_price(),
        Some(3400)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_relic");
    assert_eq!(s.player(axe).gold() - g_pre, 3400);

    // After 10s: 50% sellback (1700g).
    s.hero(axe).buy("item_relic");
    s.advance(11.s());
    assert_eq!(
        s.view(axe).try_item("item_relic").unwrap().sell_price(),
        Some(1700)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_relic");
    assert_eq!(s.player(axe).gold() - g_pre, 1700);

    // Combines with Talisman of Evasion (1300) into Radiance (4700 total, 0 recipe).
    s.set_unreliable_gold(axe, 5000);
    let g_pre = s.player(axe).gold();
    s.hero(axe)
        .buy("item_relic")
        .buy("item_talisman_of_evasion");
    assert!(s.view(axe).has_item("item_radiance"));
    assert_eq!(g_pre - s.player(axe).gold(), 4700);
}

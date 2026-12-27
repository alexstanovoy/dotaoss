//! Non-VScript shop, gold refund, and Desolator combine rules for Mithril Hammer.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn mithril_hammer_shop_cost_refund_and_desolator_combine() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 4000);

    // Exact cost: 1600g at home shop.
    let g_pre = s.player(axe).gold();
    s.hero(axe).buy("item_mithril_hammer");
    assert_eq!(g_pre - s.player(axe).gold(), 1600);
    assert!(s.view(axe).has_item("item_mithril_hammer"));

    // Within 10s: full 1600g refund.
    s.advance(4.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_mithril_hammer")
            .unwrap()
            .sell_price(),
        Some(1600)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_mithril_hammer");
    assert_eq!(s.player(axe).gold() - g_pre, 1600);

    // After 10s: 50% sellback (800g).
    s.hero(axe).buy("item_mithril_hammer");
    s.advance(11.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_mithril_hammer")
            .unwrap()
            .sell_price(),
        Some(800)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_mithril_hammer");
    assert_eq!(s.player(axe).gold() - g_pre, 800);

    // Combines 2x Mithril Hammer (3200) + Blight Stone (300) into Desolator (3500 total, 0 recipe).
    s.set_unreliable_gold(axe, 4000);
    let g_pre = s.player(axe).gold();
    s.hero(axe)
        .buy("item_mithril_hammer")
        .buy("item_mithril_hammer")
        .buy("item_blight_stone");
    assert!(s.view(axe).has_item("item_desolator"));
    assert_eq!(g_pre - s.player(axe).gold(), 3500);
}

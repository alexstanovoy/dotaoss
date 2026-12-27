//! Non-VScript shop, gold refund, and Headdress combine rules for Ring of Regen.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn ring_of_regen_shop_cost_refund_and_headdress_combine() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 1000);

    // Exact cost: 175g at home shop.
    let g_pre = s.player(axe).gold();
    s.hero(axe).buy("item_ring_of_regen");
    assert_eq!(g_pre - s.player(axe).gold(), 175);
    assert!(s.view(axe).has_item("item_ring_of_regen"));

    // Within 10s: full 175g refund.
    s.advance(4.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_ring_of_regen")
            .unwrap()
            .sell_price(),
        Some(175)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_ring_of_regen");
    assert_eq!(s.player(axe).gold() - g_pre, 175);

    // After 10s: 50% sellback (87g — floor(175/2) = 87).
    s.hero(axe).buy("item_ring_of_regen");
    s.advance(11.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_ring_of_regen")
            .unwrap()
            .sell_price(),
        Some(87)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_ring_of_regen");
    assert_eq!(s.player(axe).gold() - g_pre, 87);

    // Combines with Headdress recipe (250) into Headdress (425 total).
    s.set_unreliable_gold(axe, 1000);
    let g_pre = s.player(axe).gold();
    s.hero(axe)
        .buy("item_ring_of_regen")
        .buy("item_recipe_headdress");
    assert!(s.view(axe).has_item("item_headdress"));
    assert_eq!(g_pre - s.player(axe).gold(), 425);
}

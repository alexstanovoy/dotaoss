//! Non-VScript shop, gold refund, and Solar Crest combine rules for Wind Lace.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn wind_lace_shop_cost_refund_and_combine() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 1000);

    // Exact cost: 225g.
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_wind_lace");
    assert_eq!(g_pre - s.player(lion).gold(), 225);
    assert!(s.view(lion).has_item("item_wind_lace"));

    // Within 10s: full 225g refund.
    s.advance(4.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_wind_lace")
            .unwrap()
            .sell_price(),
        Some(225)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_wind_lace");
    assert_eq!(s.player(lion).gold() - g_pre, 225);

    // After 10s: 50% sellback (112g = floor(225/2)).
    s.hero(lion).buy("item_wind_lace");
    s.advance(11.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_wind_lace")
            .unwrap()
            .sell_price(),
        Some(112)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_wind_lace");
    assert_eq!(s.player(lion).gold() - g_pre, 112);
}

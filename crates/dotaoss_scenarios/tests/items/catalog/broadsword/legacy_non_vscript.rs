//! Non-VScript shop economy and combine-lock coverage for Broadsword (`item_broadsword`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn broadsword_shop_cost_refund_sellback_and_combine_lock() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(sven).at(fountain).set_gold(4000);

    s.hero(sven).buy("item_broadsword");
    assert_eq!(s.player(sven).gold(), 3000);

    // Full refund within 10s grace window.
    s.advance(5.s());
    let g_before_refund = s.player(sven).gold();
    s.hero(sven).sell("item_broadsword");
    assert_eq!(s.player(sven).gold() - g_before_refund, 1000);

    // 50% sellback (500 gold) past 10s grace window.
    s.hero(sven).buy("item_broadsword");
    s.advance(11.s());
    let g_before_sell = s.player(sven).gold();
    s.hero(sven).sell("item_broadsword");
    assert_eq!(s.player(sven).gold() - g_before_sell, 500);

    // Combine-lock prevents auto-combining into Blade Mail; unlocking combines immediately.
    s.hero(sven)
        .buy("item_broadsword")
        .set_combine_lock("item_broadsword", true)
        .buy("item_splintmail")
        .buy("item_recipe_blade_mail");
    assert!(s.view(sven).has_item("item_broadsword"));
    assert!(!s.view(sven).has_item("item_blade_mail"));

    s.hero(sven).set_combine_lock("item_broadsword", false);
    assert!(s.view(sven).has_item("item_blade_mail"));
}

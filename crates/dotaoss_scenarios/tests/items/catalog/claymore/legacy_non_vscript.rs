//! Non-VScript shop economy and combine-lock coverage for Claymore (`item_claymore`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn claymore_shop_cost_refund_sellback_and_combine_lock() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(sven).at(fountain).set_gold(4000);

    s.hero(sven).buy("item_claymore");
    assert_eq!(s.player(sven).gold(), 2650);

    s.advance(5.s());
    let g_before_refund = s.player(sven).gold();
    s.hero(sven).sell("item_claymore");
    assert_eq!(s.player(sven).gold() - g_before_refund, 1350);

    s.hero(sven).buy("item_claymore");
    s.advance(11.s());
    let g_before_sell = s.player(sven).gold();
    s.hero(sven).sell("item_claymore");
    assert_eq!(s.player(sven).gold() - g_before_sell, 675);

    // Combine-lock blocks Crystalys assembly; unlocking combines immediately.
    s.hero(sven)
        .buy("item_claymore")
        .set_combine_lock("item_claymore", true)
        .buy("item_blades_of_attack")
        .buy("item_recipe_lesser_crit");
    assert!(s.view(sven).has_item("item_claymore"));
    assert!(!s.view(sven).has_item("item_lesser_crit"));

    s.hero(sven).set_combine_lock("item_claymore", false);
    assert!(s.view(sven).has_item("item_lesser_crit"));
}

//! Non-VScript shop economy and combine-lock coverage for Boots of Speed (`item_boots`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn boots_shop_cost_refund_sellback_and_combine_lock() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(3000);

    s.hero(pudge).buy("item_boots");
    assert_eq!(s.player(pudge).gold(), 2500);

    // Full 500g refund within 10s grace window.
    s.advance(5.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_boots");
    assert_eq!(s.player(pudge).gold() - g0, 500);

    // 50% sellback (250g) past 10s grace window.
    s.hero(pudge).buy("item_boots");
    s.advance(11.s());
    let g1 = s.player(pudge).gold();
    s.hero(pudge).sell("item_boots");
    assert_eq!(s.player(pudge).gold() - g1, 250);

    // Combine-lock prevents Phase Boots assembly; unlocking combines immediately.
    s.hero(pudge)
        .buy("item_boots")
        .set_combine_lock("item_boots", true)
        .buy("item_chainmail")
        .buy("item_blades_of_attack");
    assert!(s.view(pudge).has_item("item_boots"));
    assert!(!s.view(pudge).has_item("item_phase_boots"));
    s.hero(pudge).set_combine_lock("item_boots", false);
    assert!(s.view(pudge).has_item("item_phase_boots"));
}

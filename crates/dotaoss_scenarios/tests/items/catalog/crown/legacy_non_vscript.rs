//! Non-VScript shop economy tests for Crown (`item_crown`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn crown_shop_cost_and_sellback_grace_window() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::EARTHSHAKER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(1000);
    s.advance(100.ms());

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_crown");
    assert_eq!(s.player(hero).gold(), g0 - 450);
    assert!(s.view(hero).has_item("item_crown"));

    // Full refund within 10 s grace.
    s.advance(4.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_crown");
    assert_eq!(s.player(hero).gold(), g1 + 450);

    // 50% refund (+225g) after 10 s grace.
    s.hero(hero).buy("item_crown");
    s.advance(10.5.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_crown");
    assert_eq!(s.player(hero).gold(), g2 + 225);
}

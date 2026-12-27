//! Non-VScript shop economy tests for Band of Elvenskin (`item_boots_of_elves`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn boots_of_elves_shop_cost_and_sellback_grace_window() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::SNIPER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(1000);
    s.advance(100.ms());

    // Costs exactly 450g from the main fountain shop (not Secret Shop exclusive).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_boots_of_elves");
    assert_eq!(s.player(hero).gold(), g0 - 450);
    assert!(s.view(hero).has_item("item_boots_of_elves"));

    // Full 100% refund (+450g) within the 10 s sellback grace window.
    s.advance(4.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_boots_of_elves");
    assert_eq!(s.player(hero).gold(), g1 + 450);

    // Re-buy and wait past 10 s grace -> 50% sellback (+225g).
    s.hero(hero).buy("item_boots_of_elves");
    s.advance(10.5.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_boots_of_elves");
    assert_eq!(s.player(hero).gold(), g2 + 225);
}

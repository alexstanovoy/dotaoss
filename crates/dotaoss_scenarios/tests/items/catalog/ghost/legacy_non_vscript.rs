//! Non-VScript shop cost (1500 g) and sellback grace tests for Ghost Scepter (`item_ghost`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn ghost_scepter_costs_1500_and_sellback_grace() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(2000);
    s.advance(100.ms());

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_ghost");
    assert_eq!(s.player(hero).gold(), g0 - 1500);
    assert!(s.view(hero).has_item("item_ghost"));

    s.advance(4.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_ghost");
    assert_eq!(s.player(hero).gold(), g1 + 1500);

    s.hero(hero).buy("item_ghost");
    s.advance(10.5.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_ghost");
    assert_eq!(s.player(hero).gold(), g2 + 750);
}

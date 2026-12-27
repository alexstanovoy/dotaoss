//! Non-VScript shop restriction test for obsolete `item_stout_shield`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn stout_shield_is_obsolete_and_unpurchasable() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(1000);
    s.advance(100.ms());

    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_stout_shield"),
        })
        .expect_any_rejected();
    assert!(!s.view(hero).has_item("item_stout_shield"));
}

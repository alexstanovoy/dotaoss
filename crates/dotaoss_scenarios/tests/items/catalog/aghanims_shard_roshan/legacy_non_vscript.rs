//! Non-VScript shop restriction tests for `item_aghanims_shard_roshan` (the Tempest Double check is
//! oracle-verified in `mod.rs`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn aghanims_shard_roshan_is_unpurchasable_and_unsellable() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(5000);
    s.advance(100.ms());

    // Cannot be bought from shop.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_aghanims_shard_roshan"),
        })
        .expect_any_rejected();
    assert!(!s.view(hero).has_item("item_aghanims_shard_roshan"));

    // Granted Roshan Shard cannot be sold at fountain.
    s.hero(hero).item("item_aghanims_shard_roshan");
    s.advance(100.ms());
    let slot = s.view(hero).item_slot("item_aghanims_shard_roshan");
    s.hero(hero)
        .try_order(Order::Sell { slot })
        .expect_any_rejected();
    assert!(s.view(hero).has_item("item_aghanims_shard_roshan"));
}

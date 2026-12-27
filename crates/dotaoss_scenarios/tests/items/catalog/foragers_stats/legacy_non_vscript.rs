//! Non-VScript shop (unpurchasable, unsellable) coverage for Forager's Pine Cone
//! (`item_foragers_stats`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn foragers_stats_unpurchasable_and_unsellable() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .item("item_foragers_stats"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 5000);

    // Unpurchasable and unsellable.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_foragers_stats"),
        })
        .expect_any_rejected();
    let slot = s.view(hero).slot_of(item("item_foragers_stats")).unwrap();
    s.hero(hero)
        .try_order(Order::Sell { slot })
        .expect_rejected(RejectReason::Unsellable);
}

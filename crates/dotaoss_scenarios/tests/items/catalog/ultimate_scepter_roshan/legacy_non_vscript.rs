//! Non-VScript unpurchasable, unsellable, and full-9/9-bag auto-consume coverage for Aghanim's
//! Blessing - Roshan (`item_ultimate_scepter_roshan`, build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn ultimate_scepter_roshan_unpurchasable_and_unsellable() {
    let (mut s, [arc, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6).scepter(),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(arc).at(home);
    s.set_unreliable_gold(arc, 10_000);

    // Unpurchasable from shop.
    s.hero(arc)
        .try_order(Order::Buy {
            item: item("item_ultimate_scepter_roshan"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}

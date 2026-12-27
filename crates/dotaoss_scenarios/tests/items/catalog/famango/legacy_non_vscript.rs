//! Non-VScript unpurchasable and combine-lock coverage for Healing Lotus (`item_famango`, Dota
//! 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn famango_unpurchasable_and_combine_lock() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 5000);

    // Unpurchasable from shop.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_famango"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // Combine lock prevents 3x Healing Lotus from auto-combining into Great Healing Lotus.
    s.hero(hero)
        .item("item_famango")
        .set_combine_lock("item_famango", true)
        .item("item_famango")
        .item("item_famango");
    assert!(s.view(hero).has_item("item_famango"));
    assert!(!s.view(hero).has_item("item_great_famango"));

    // Unlocking combines 3x Healing Lotus into Great Healing Lotus.
    s.hero(hero).set_combine_lock("item_famango", false);
    assert!(s.view(hero).has_item("item_great_famango"));
    assert!(!s.view(hero).has_item("item_famango"));
}

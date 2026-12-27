//! Non-VScript shop economy tests for Helm of Iron Will (`item_helm_of_iron_will`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold balance, and 10s vs 50% sellback are not
//! observable through the VScript oracle.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn helm_of_iron_will_shop_cost_and_sellback() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(2000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 2000);

    // Cost = 975 gold.
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_helm_of_iron_will");
    assert_eq!(before - s.player(lion).gold(), 975);

    // 10s post-horn full refund = +975g.
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_helm_of_iron_will");
    assert_eq!(s.player(lion).gold() - before, 975);

    // Post-10s 50% sellback = 975 / 2 = 487g.
    s.hero(lion).buy("item_helm_of_iron_will");
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_helm_of_iron_will");
    assert_eq!(s.player(lion).gold() - before, 487);
}

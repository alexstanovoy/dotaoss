//! Non-VScript shop economy tests for Sage's Mask (`item_sobi_mask`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold balance, and 10s vs 50% sellback are not
//! observable through the VScript oracle.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn sobi_mask_shop_cost_and_sellback() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(500),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 500);

    // Cost = 175 gold.
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_sobi_mask");
    assert_eq!(before - s.player(lion).gold(), 175);

    // 10s post-horn full refund = +175g.
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_sobi_mask");
    assert_eq!(s.player(lion).gold() - before, 175);

    // Post-10s 50% sellback = 175 / 2 = 87g.
    s.hero(lion).buy("item_sobi_mask");
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_sobi_mask");
    assert_eq!(s.player(lion).gold() - before, 87);
}

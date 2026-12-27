//! Non-VScript shop economy tests for Blink Dagger (`item_blink`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold balance, and 10s vs 50% sellback are not
//! observable through the VScript oracle.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn blink_shop_cost_and_sellback() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(5000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 5000);

    // Cost = 2250 gold.
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_blink");
    assert_eq!(before - s.player(lion).gold(), 2250);

    // 10s post-horn full refund = +2250g.
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_blink");
    assert_eq!(s.player(lion).gold() - before, 2250);

    // Post-10s 50% sellback = 2250 / 2 = 1125g.
    s.hero(lion).buy("item_blink");
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_blink");
    assert_eq!(s.player(lion).gold() - before, 1125);
}

//! Non-VScript shop economy tests for Wizard Hat (`item_wizard_hat`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold balance, and 10s vs 50% sellback are not
//! observable through the VScript oracle.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn wizard_hat_shop_cost_and_sellback() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(1000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 1000);

    // Cost = 250 gold.
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_wizard_hat");
    assert_eq!(before - s.player(lion).gold(), 250);

    // 10s post-horn full refund = +250g.
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_wizard_hat");
    assert_eq!(s.player(lion).gold() - before, 250);

    // Post-10s 50% sellback = 250 / 2 = 125g.
    s.hero(lion).buy("item_wizard_hat");
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_wizard_hat");
    assert_eq!(s.player(lion).gold() - before, 125);
}

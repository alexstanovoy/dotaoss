//! Non-VScript shop economy & combine-lock tests for Ring of Protection (`item_ring_of_protection`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold refunds, and `Order::SetCombineLock` are not
//! replayable in VScript oracle.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn ring_of_protection_shop_cost_sellback_and_combine_lock() {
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

    // Cost = 175 gold.
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_ring_of_protection");
    assert_eq!(before - s.player(lion).gold(), 175);

    // 10s post-horn grace full refund = +175g.
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_ring_of_protection");
    assert_eq!(s.player(lion).gold() - before, 175);

    // Post-10s 50% sellback = 175 / 2 = 87g.
    s.hero(lion).buy("item_ring_of_protection");
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_ring_of_protection");
    assert_eq!(s.player(lion).gold() - before, 87);

    // Combine-lock prevents auto-combining into Buckler until unlocked.
    s.set_unreliable_gold(lion, 2000);
    s.hero(lion).buy("item_ring_of_protection");
    s.hero(lion)
        .set_combine_lock("item_ring_of_protection", true);
    s.hero(lion).buy("item_recipe_buckler");
    assert!(s.view(lion).has_item("item_ring_of_protection"));
    assert!(!s.view(lion).has_item("item_buckler"));

    s.hero(lion)
        .set_combine_lock("item_ring_of_protection", false);
    assert!(s.view(lion).has_item("item_buckler"));
}

//! Non-VScript shop economy and combine-lock coverage for Belt of Strength
//! (`item_belt_of_strength`).
//!
//! Covers gold cost (450), 10 s full-refund vs 50% sellback, and combine-lock against Power
//! Treads — operations whose `Order::Buy`, `Order::SetCombineLock`, and gold reads are not
//! currently lowered into VScript IR.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn belt_of_strength_shop_cost_refund_sellback_and_combine_lock() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(sven).at(fountain).set_gold(2000);

    // Base shop purchase costs exactly 450 gold.
    s.hero(sven).buy("item_belt_of_strength");
    assert_eq!(s.player(sven).gold(), 1550);
    assert!(s.view(sven).has_item("item_belt_of_strength"));

    // Within 10s grace window: full 450 gold refund.
    s.advance(5.s());
    let g_before_refund = s.player(sven).gold();
    s.hero(sven).sell("item_belt_of_strength");
    assert_eq!(s.player(sven).gold() - g_before_refund, 450);

    // Past 10s grace window: 50% sellback (225 gold).
    s.hero(sven).buy("item_belt_of_strength");
    s.advance(11.s());
    let g_before_sell = s.player(sven).gold();
    s.hero(sven).sell("item_belt_of_strength");
    assert_eq!(s.player(sven).gold() - g_before_sell, 225);

    // Combine-lock prevents auto-combining into Power Treads; unlocking combines immediately.
    s.hero(sven)
        .buy("item_belt_of_strength")
        .set_combine_lock("item_belt_of_strength", true)
        .buy("item_boots")
        .buy("item_gloves");
    assert!(s.view(sven).has_item("item_belt_of_strength"));
    assert!(!s.view(sven).has_item("item_power_treads"));

    s.hero(sven)
        .set_combine_lock("item_belt_of_strength", false);
    assert!(s.view(sven).has_item("item_power_treads"));
    assert!(!s.view(sven).has_item("item_belt_of_strength"));
}

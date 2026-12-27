//! Non-VScript economy & planted-tree lifetime tests for Iron Branch (`item_branches`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, player gold/sellback refund checks, and `planted_trees`
//! wire list inspection are not observable through the VScript oracle.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn branches_shop_cost_full_vs_half_sellback_and_planted_tree_lifetime() {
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

    // Cost = 55 gold (Dota 7.42a).
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_branches");
    assert_eq!(before - s.player(lion).gold(), 55);

    // Sell within 10s post-horn grace window -> full 55g refund.
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_branches");
    assert_eq!(s.player(lion).gold() - before, 55);

    // Buy again, wait > 10s post-horn -> 50% sellback (55 / 2 = 27 gold).
    s.hero(lion).buy("item_branches");
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_branches");
    assert_eq!(s.player(lion).gold() - before, 27);

    // Planted tree exists for 20.0s, then expires.
    s.hero(lion).at(ARENA_WEST).item("item_branches");
    s.advance(100.ms());
    assert!(s.view_of(lion).planted_trees.is_empty());
    s.hero(lion)
        .use_item_on("item_branches", arena_east(200))
        .until_cast();
    assert_eq!(s.view_of(lion).planted_trees.len(), 1);
    s.advance(19.s());
    assert_eq!(s.view_of(lion).planted_trees.len(), 1);
    s.advance(1.5.s());
    assert!(s.view_of(lion).planted_trees.is_empty());
}

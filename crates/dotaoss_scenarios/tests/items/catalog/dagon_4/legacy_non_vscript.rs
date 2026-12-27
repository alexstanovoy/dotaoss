//! Non-VScript shop upgrade and sellback parity tests for Dagon 4 (`item_dagon_4`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn dagon_4_upgrade_cost_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop().item("item_dagon_3");
    s.set_unreliable_gold(lion, 5_000);

    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_dagon");
    assert_eq!(g0 - s.player(lion).gold(), 1100);
    assert!(s.view(lion).has_item("item_dagon_4"));
    assert!(!s.view(lion).has_item("item_dagon_3"));

    // Total cost 6300g -> 50% sellback = 3150g after 10s grace; disassemble rejected.
    s.advance(10.5.s());
    assert_eq!(
        s.view(lion).try_item("item_dagon_4").unwrap().sell_price(),
        Some(3150)
    );
    let slot = s.view(lion).slot_of("item_dagon_4").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
}

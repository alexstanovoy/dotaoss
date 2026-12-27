//! Non-VScript full 5-tier upgrade chain, combine-lock, Secret Shop component, and sellback tests
//! for Dagon 5 (`item_dagon_5`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn dagon_5_full_five_tier_upgrade_chain_costs_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 20_000);

    // Point Booster is Secret Shop (cannot be bought at Radiant home fountain); Crown (450) + Wizard Hat (250) + Recipe (1100) are Home Shop.
    s.hero(lion)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_point_booster").unwrap(),
        })
        .expect_any_rejected();

    s.hero(lion).item("item_point_booster");
    let g0 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_crown")
        .buy("item_wizard_hat")
        .buy("item_recipe_dagon");
    assert_eq!(g0 - s.player(lion).gold(), 450 + 250 + 1100);
    assert!(s.view(lion).has_item("item_dagon"));

    // Upgrade Dagon 1 -> 2 -> 3 -> 4 -> 5 via 4x `item_recipe_dagon` (1100g each = 4400g).
    for expected in [
        "item_dagon_2",
        "item_dagon_3",
        "item_dagon_4",
        "item_dagon_5",
    ] {
        let g = s.player(lion).gold();
        s.hero(lion).buy("item_recipe_dagon");
        assert_eq!(g - s.player(lion).gold(), 1100);
        assert!(s.view(lion).has_item(expected));
    }

    // Buying another `item_recipe_dagon` does NOT upgrade past Dagon 5 (stays standalone recipe).
    s.hero(lion).buy("item_recipe_dagon");
    assert!(s.view(lion).has_item("item_dagon_5"));
    assert!(s.view(lion).has_item("item_recipe_dagon"));
    s.hero(lion).sell("item_recipe_dagon");

    // Total cost 7400g -> 50% sellback = 3700g after 10s grace; disassemble rejected.
    s.advance(10.5.s());
    assert_eq!(
        s.view(lion).try_item("item_dagon_5").unwrap().sell_price(),
        Some(3700)
    );
    let slot = s.view(lion).slot_of("item_dagon_5").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
}

//! Economy, full 5-tier recipe upgrade cost, sellback, and disassemble tests for Dagon
//! (`item_dagon`..`item_dagon_5`, `item_recipe_dagon`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn dagon_shop_full_five_tier_recipe_costs_sellback_and_disassemble_window() {
    // Recipe: item_point_booster (1200, Secret Shop) + item_crown (450) +
    //         item_wizard_hat (250) + item_recipe_dagon (1100) = 3000.
    // Upgrades 2..5: +1100 each -> 4100, 5200, 6300, 7400.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1).gold(15000)])
        .at_game_time(1)
        .passive()
        .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    // Buy Point Booster at Secret Shop (1200g).
    s.hero(lion).at(secret);
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_point_booster");
    assert_eq!(g0 - s.player(lion).gold(), 1200);

    // Buy Crown (450) + Wizard Hat (250) + Recipe (1100) at fountain -> auto-combines to Dagon 1 (3000g total).
    s.hero(lion).at(fountain);
    let g1 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_crown")
        .buy("item_wizard_hat")
        .buy("item_recipe_dagon");
    assert_eq!(g1 - s.player(lion).gold(), 1800);
    assert!(s.view(lion).has_item("item_dagon"));

    // Upgrade Dagon 1 -> 2 -> 3 -> 4 -> 5 (+1100g each = 4400g total).
    for expected in [
        "item_dagon_2",
        "item_dagon_3",
        "item_dagon_4",
        "item_dagon_5",
    ] {
        s.set_unreliable_gold(lion, 2000);
        let before = s.player(lion).gold();
        s.hero(lion).buy("item_recipe_dagon");
        assert_eq!(before - s.player(lion).gold(), 1100);
        assert!(s.view(lion).has_item(expected));
    }

    // After 10s grace window: cannot disassemble; sells for 50% (7400 / 2 = 3700g).
    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(lion).gold();
    s.hero(lion).sell("item_dagon_5");
    assert_eq!(s.player(lion).gold() - g_sell, 3700);
    assert!(!s.view(lion).has_item("item_dagon_5"));
}

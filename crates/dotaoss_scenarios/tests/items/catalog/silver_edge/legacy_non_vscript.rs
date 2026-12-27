//! Non-VScript shop, Secret Shop Demon Edge, paid-recipe (`item_recipe_silver_edge`), combine-lock,
//! disassemble, and sellback parity tests for Silver Edge (`item_silver_edge`).

use dotaoss_proto::{HeroId, ItemId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn silver_edge_recipe_cost_secret_shop_combine_lock_disassemble_and_sellback() {
    let (mut s, [am]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE).level(1)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(am).at(home).stop();
    s.set_unreliable_gold(am, 15_000);

    // 1. Demon Edge (2200g) is Secret Shop (rejected at Radiant home shop).
    s.hero(am)
        .try_order(Order::Buy {
            item: ItemId::DEMON_EDGE,
        })
        .expect_any_rejected();

    // 2. Standalone `item_recipe_silver_edge`: 250g, non-activatable, 50% sellback (125g) after 10s grace.
    let g0 = s.player(am).gold();
    s.hero(am).buy("item_recipe_silver_edge");
    assert_eq!(g0 - s.player(am).gold(), 250);
    assert_eq!(
        s.view(am)
            .try_item("item_recipe_silver_edge")
            .unwrap()
            .sell_price(),
        Some(250)
    );
    s.hero(am)
        .try_use_item("item_recipe_silver_edge")
        .expect_any_rejected();
    s.advance(10.5.s());
    assert_eq!(
        s.view(am)
            .try_item("item_recipe_silver_edge")
            .unwrap()
            .sell_price(),
        Some(125)
    );
    s.hero(am).sell("item_recipe_silver_edge");

    // 3. Combine-lock on Shadow Blade prevents auto-combine when Demon Edge + Recipe are present; unlock combines!
    s.hero(am)
        .item("item_invis_sword")
        .item("item_demon_edge")
        .set_combine_lock("item_invis_sword", true)
        .buy("item_recipe_silver_edge");
    assert!(!s.view(am).has_item("item_silver_edge"));
    assert!(s.view(am).has_item("item_recipe_silver_edge"));

    s.hero(am).set_combine_lock("item_invis_sword", false);
    assert!(s.view(am).has_item("item_silver_edge"));

    // 4. 10s grace disassemble returns Shadow Blade + Demon Edge + Recipe; post-10s rejects disassemble & 50% sellback = 2850g.
    s.hero(am).disassemble("item_silver_edge");
    s.advance(100.ms());
    assert!(!s.view(am).has_item("item_silver_edge"));
    assert!(s.view(am).has_item("item_invis_sword"));
    assert!(s.view(am).has_item("item_demon_edge"));
    assert!(s.view(am).has_item("item_recipe_silver_edge"));

    s.hero(am)
        .set_combine_lock("item_invis_sword", false)
        .set_combine_lock("item_demon_edge", false)
        .set_combine_lock("item_recipe_silver_edge", false);
    assert!(s.view(am).has_item("item_silver_edge"));

    s.advance(10.5.s());
    assert_eq!(
        s.view(am)
            .try_item("item_silver_edge")
            .unwrap()
            .sell_price(),
        Some(2850)
    );
    let se_slot = s.view(am).slot_of("item_silver_edge").unwrap();
    s.hero(am)
        .try_order(Order::Disassemble { slot: se_slot })
        .expect_any_rejected();
}

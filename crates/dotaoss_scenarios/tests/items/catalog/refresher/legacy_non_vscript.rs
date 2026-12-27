//! Non-VScript shop, Secret Shop components, paid recipe (`item_recipe_refresher`), combine-lock,
//! disassemble, and sellback parity tests for Refresher Orb (`item_refresher`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn refresher_recipe_cost_secret_shop_combine_lock_disassemble_and_sellback() {
    let (mut s, [lina]) = TestServer::arena([Seat::rad(HeroId::LINA).level(6)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lina).at(home).stop();
    s.set_unreliable_gold(lina, 15_000);

    // 1. Both Ring of Tarrasque (1700) and Tiara of Selemene (1700) are Secret Shop (rejected at home shop).
    for secret in ["item_ring_of_tarrasque", "item_tiara_of_selemene"] {
        s.hero(lina)
            .try_order(Order::Buy {
                item: dotaoss_core::item_by_key(secret).unwrap(),
            })
            .expect_any_rejected();
    }

    // 2. Standalone `item_recipe_refresher`: 1600g, non-activatable, 50% sellback (800g) after 10s grace.
    let g0 = s.player(lina).gold();
    s.hero(lina).buy("item_recipe_refresher");
    assert_eq!(g0 - s.player(lina).gold(), 1600);
    assert_eq!(
        s.view(lina)
            .try_item("item_recipe_refresher")
            .unwrap()
            .sell_price(),
        Some(1600)
    );
    s.hero(lina)
        .try_use_item("item_recipe_refresher")
        .expect_any_rejected();
    s.advance(10.5.s());
    assert_eq!(
        s.view(lina)
            .try_item("item_recipe_refresher")
            .unwrap()
            .sell_price(),
        Some(800)
    );
    s.hero(lina).sell("item_recipe_refresher");

    // 3. Combine-lock prevents auto-combine; unlock combines into Refresher Orb (5000g).
    s.hero(lina)
        .item("item_ring_of_tarrasque")
        .item("item_tiara_of_selemene")
        .set_combine_lock("item_ring_of_tarrasque", true)
        .buy("item_recipe_refresher");
    assert!(!s.view(lina).has_item("item_refresher"));
    s.hero(lina)
        .set_combine_lock("item_ring_of_tarrasque", false);
    assert!(s.view(lina).has_item("item_refresher"));

    // 4. 10s grace disassemble returns Ring of Tarrasque + Tiara of Selemene + Recipe;
    //    post-10s rejects disassemble & 50% sellback = 2500g.
    s.hero(lina).disassemble("item_refresher");
    s.advance(100.ms());
    assert!(!s.view(lina).has_item("item_refresher"));
    assert!(s.view(lina).has_item("item_ring_of_tarrasque"));
    assert!(s.view(lina).has_item("item_tiara_of_selemene"));
    assert!(s.view(lina).has_item("item_recipe_refresher"));

    s.hero(lina)
        .set_combine_lock("item_ring_of_tarrasque", false)
        .set_combine_lock("item_tiara_of_selemene", false)
        .set_combine_lock("item_recipe_refresher", false);
    assert!(s.view(lina).has_item("item_refresher"));

    s.advance(10.5.s());
    assert_eq!(
        s.view(lina)
            .try_item("item_refresher")
            .unwrap()
            .sell_price(),
        Some(2500)
    );
    let slot = s.view(lina).slot_of("item_refresher").unwrap();
    s.hero(lina)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
}

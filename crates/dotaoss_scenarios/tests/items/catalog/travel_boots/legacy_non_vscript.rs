//! Shop cost, T1->T2 multi-tier upgrade, lock-combine, and disassemble grace tests for
//! `item_travel_boots` + `item_recipe_travel_boots`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn travel_boots_shop_recipe_cost_t1_t2_upgrade_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(15_000);

    // Boots (500) + Recipe (2000) = 2500 -> Travel Boots 1!
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_boots");
    assert_eq!(g0 - s.player(hero).gold(), 500);
    s.hero(hero).set_combine_lock("item_boots", true);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_travel_boots");
    assert_eq!(g1 - s.player(hero).gold(), 2000);
    assert!(!s.view(hero).has_item("item_travel_boots"));

    // Unlock -> combines into Travel Boots 1 (sell price 2500 within 10s).
    s.hero(hero).set_combine_lock("item_boots", false);
    s.wait_for_item(hero, "item_travel_boots", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_travel_boots")
            .unwrap()
            .sell_price(),
        Some(2500)
    );

    // Disassemble within 10s returns Boots + Recipe!
    s.advance(2.s());
    s.hero(hero).disassemble("item_travel_boots");
    s.wait_for_item_gone(hero, "item_travel_boots", 1.s());
    assert!(s.view(hero).has_item("item_boots"));
    assert!(s.view(hero).has_item("item_recipe_travel_boots"));

    // Re-combine into T1, then buy 2nd `item_recipe_travel_boots` (2000) -> upgrades to Travel Boots 2 (4500 total)!
    s.hero(hero)
        .set_combine_lock("item_boots", false)
        .set_combine_lock("item_recipe_travel_boots", false);
    s.wait_for_item(hero, "item_travel_boots", 1.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_travel_boots");
    assert_eq!(g2 - s.player(hero).gold(), 2000);
    s.wait_for_item(hero, "item_travel_boots_2", 1.s());
    assert!(!s.view(hero).has_item("item_travel_boots"));
    assert_eq!(
        s.view(hero)
            .try_item("item_travel_boots_2")
            .unwrap()
            .sell_price(),
        Some(4500)
    );

    // Wait >10s -> disassemble rejected, sell price = 2250 (50% of 4500).
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_travel_boots_2");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_travel_boots_2")
            .unwrap()
            .sell_price(),
        Some(2250)
    );
    s.hero(hero).sell("item_travel_boots_2");

    // Standalone recipe sellback: 2000 within 10s, 1000 after 10s.
    s.hero(hero).buy("item_recipe_travel_boots");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_travel_boots")
            .unwrap()
            .sell_price(),
        Some(2000)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_travel_boots")
            .unwrap()
            .sell_price(),
        Some(1000)
    );
}

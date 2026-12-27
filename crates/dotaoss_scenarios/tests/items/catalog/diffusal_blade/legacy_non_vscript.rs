//! Shop cost (Blade of Alacrity 1000 + Robe 450 + Recipe 1050 = 2500g), lock-combine,
//! disassemble grace, and standalone recipe sellback tests for `item_diffusal_blade` +
//! `item_recipe_diffusal_blade`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn diffusal_blade_shop_recipe_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_blade_of_alacrity");
    assert_eq!(g0 - s.player(hero).gold(), 1000);
    s.hero(hero)
        .set_combine_lock("item_blade_of_alacrity", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_robe");
    assert_eq!(g1 - s.player(hero).gold(), 450);

    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_diffusal_blade");
    assert_eq!(g2 - s.player(hero).gold(), 1050);
    assert!(!s.view(hero).has_item("item_diffusal_blade"));

    s.hero(hero)
        .set_combine_lock("item_blade_of_alacrity", false);
    s.wait_for_item(hero, "item_diffusal_blade", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_diffusal_blade")
            .unwrap()
            .sell_price(),
        Some(2500)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_diffusal_blade");
    s.wait_for_item_gone(hero, "item_diffusal_blade", 1.s());
    assert!(s.view(hero).has_item("item_blade_of_alacrity"));
    assert!(s.view(hero).has_item("item_robe"));
    assert!(s.view(hero).has_item("item_recipe_diffusal_blade"));

    s.hero(hero)
        .set_combine_lock("item_blade_of_alacrity", false)
        .set_combine_lock("item_robe", false)
        .set_combine_lock("item_recipe_diffusal_blade", false);
    s.wait_for_item(hero, "item_diffusal_blade", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_diffusal_blade");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_diffusal_blade")
            .unwrap()
            .sell_price(),
        Some(1250)
    );
    s.hero(hero).sell("item_diffusal_blade");

    // Standalone recipe: 1050 within 10s, 525 after 10s.
    s.hero(hero).buy("item_recipe_diffusal_blade");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_diffusal_blade")
            .unwrap()
            .sell_price(),
        Some(1050)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_diffusal_blade")
            .unwrap()
            .sell_price(),
        Some(525)
    );
}

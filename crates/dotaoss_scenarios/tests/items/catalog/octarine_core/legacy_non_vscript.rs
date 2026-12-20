//! Shop cost (Soul Booster 3000 + Tiara of Selemene 1700 + Recipe 400 = 5100g), Secret Shop
//! requirements, lock-combine, and 10s disassemble grace tests for `item_octarine_core` +
//! `item_recipe_octarine_core`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn octarine_core_shop_recipe_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(secret).set_gold(15_000);

    // Soul Booster (3000) + Tiara of Selemene (1700) at Secret Shop!
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_soul_booster");
    assert_eq!(g0 - s.player(hero).gold(), 3000);
    s.hero(hero).set_combine_lock("item_soul_booster", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_tiara_of_selemene");
    assert_eq!(g1 - s.player(hero).gold(), 1700);

    s.hero(hero).at(home);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_octarine_core");
    assert_eq!(g2 - s.player(hero).gold(), 400);
    assert!(!s.view(hero).has_item("item_octarine_core"));

    s.hero(hero).set_combine_lock("item_soul_booster", false);
    s.wait_for_item(hero, "item_octarine_core", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_octarine_core")
            .unwrap()
            .sell_price,
        Some(5100)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_octarine_core");
    s.wait_for_item_gone(hero, "item_octarine_core", 1.s());
    assert!(s.view(hero).has_item("item_soul_booster"));
    assert!(s.view(hero).has_item("item_tiara_of_selemene"));
    assert!(s.view(hero).has_item("item_recipe_octarine_core"));

    s.hero(hero)
        .set_combine_lock("item_soul_booster", false)
        .set_combine_lock("item_tiara_of_selemene", false)
        .set_combine_lock("item_recipe_octarine_core", false);
    s.wait_for_item(hero, "item_octarine_core", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_octarine_core");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_octarine_core")
            .unwrap()
            .sell_price,
        Some(2550)
    );
    s.hero(hero).sell("item_octarine_core");

    // Standalone recipe: 400 within 10s, 200 after 10s.
    s.hero(hero).buy("item_recipe_octarine_core");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_octarine_core")
            .unwrap()
            .sell_price,
        Some(400)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_octarine_core")
            .unwrap()
            .sell_price,
        Some(200)
    );
}

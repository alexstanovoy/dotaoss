//! Shop cost (Mystic Staff 2800 + Tiara of Selemene 1700 + Recipe 700 = 5200g), Secret Shop
//! requirements, lock-combine, and 10s disassemble grace tests for `item_sheepstick` +
//! `item_recipe_sheepstick`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn sheepstick_shop_recipe_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(secret).set_gold(15_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_mystic_staff");
    assert_eq!(g0 - s.player(hero).gold(), 2800);
    s.hero(hero).set_combine_lock("item_mystic_staff", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_tiara_of_selemene");
    assert_eq!(g1 - s.player(hero).gold(), 1700);

    s.hero(hero).at(home);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_sheepstick");
    assert_eq!(g2 - s.player(hero).gold(), 700);
    assert!(!s.view(hero).has_item("item_sheepstick"));

    s.hero(hero).set_combine_lock("item_mystic_staff", false);
    s.wait_for_item(hero, "item_sheepstick", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_sheepstick")
            .unwrap()
            .sell_price(),
        Some(5200)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_sheepstick");
    s.wait_for_item_gone(hero, "item_sheepstick", 1.s());
    assert!(s.view(hero).has_item("item_mystic_staff"));
    assert!(s.view(hero).has_item("item_tiara_of_selemene"));
    assert!(s.view(hero).has_item("item_recipe_sheepstick"));

    s.hero(hero)
        .set_combine_lock("item_mystic_staff", false)
        .set_combine_lock("item_tiara_of_selemene", false)
        .set_combine_lock("item_recipe_sheepstick", false);
    s.wait_for_item(hero, "item_sheepstick", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_sheepstick");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_sheepstick")
            .unwrap()
            .sell_price(),
        Some(2600)
    );
    s.hero(hero).sell("item_sheepstick");

    // Standalone recipe: 700 within 10s, 350 after 10s.
    s.hero(hero).buy("item_recipe_sheepstick");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_sheepstick")
            .unwrap()
            .sell_price(),
        Some(700)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_sheepstick")
            .unwrap()
            .sell_price(),
        Some(350)
    );
}

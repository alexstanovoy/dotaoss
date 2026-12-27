//! Shop, Secret Shop Mystic Staff, recipe cost (1750g), lock-combine, and 10s disassemble grace
//! tests for `item_arcane_blink` + `item_recipe_arcane_blink`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn arcane_blink_shop_recipe_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(15_000);

    // Blink Dagger (2250) + Mystic Staff (2800, Secret Shop) + Recipe (1750) = 6800!
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_blink");
    assert_eq!(g0 - s.player(hero).gold(), 2250);
    s.hero(hero).set_combine_lock("item_blink", true);

    s.hero(hero).at(secret);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_mystic_staff");
    assert_eq!(g1 - s.player(hero).gold(), 2800);

    s.hero(hero).at(home);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_arcane_blink");
    assert_eq!(g2 - s.player(hero).gold(), 1750);
    // Locked Blink prevents auto-combine.
    assert!(!s.view(hero).has_item("item_arcane_blink"));

    // Unlock -> combines into Arcane Blink (sell price 6800 within 10s, 3400 after 10s)!
    s.hero(hero).set_combine_lock("item_blink", false);
    s.wait_for_item(hero, "item_arcane_blink", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_arcane_blink")
            .unwrap()
            .sell_price(),
        Some(6800)
    );

    // Disassemble within 10s grace returns Blink + Mystic Staff + Recipe!
    s.advance(2.s());
    s.hero(hero).disassemble("item_arcane_blink");
    s.wait_for_item_gone(hero, "item_arcane_blink", 1.s());
    assert!(s.view(hero).has_item("item_blink"));
    assert!(s.view(hero).has_item("item_mystic_staff"));
    assert!(s.view(hero).has_item("item_recipe_arcane_blink"));

    // Re-combine, wait >10s -> disassemble rejected, sell price = 3400 (50% of 6800)!
    s.hero(hero)
        .set_combine_lock("item_blink", false)
        .set_combine_lock("item_mystic_staff", false)
        .set_combine_lock("item_recipe_arcane_blink", false);
    s.wait_for_item(hero, "item_arcane_blink", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_arcane_blink");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_arcane_blink")
            .unwrap()
            .sell_price(),
        Some(3400)
    );
    s.hero(hero).sell("item_arcane_blink");

    // Standalone recipe sellback: 1750 within 10s, 875 after 10s.
    s.hero(hero).buy("item_recipe_arcane_blink");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_arcane_blink")
            .unwrap()
            .sell_price(),
        Some(1750)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_arcane_blink")
            .unwrap()
            .sell_price(),
        Some(875)
    );
}

//! Shop, recipe cost, stash/courier combine, lock-combine, and disassemble grace tests for
//! `item_wraith_band` + `item_recipe_wraith_band` (uses `Order::Buy`, `SetCombineLock`, `Disassemble`).

use dotaoss_proto::{AbilityId, Fixed, HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, TestServer, arena_east, item};

#[test]
fn wraith_band_shop_recipe_cost_combine_lock_disassemble_and_stash_courier() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.hero(hero).at(home).set_gold(5000);

    // Exact component + recipe costs: Circlet (155) + Slippers (140) + Recipe (210) = 505!
    s.hero(hero).buy("item_circlet");
    assert_eq!(s.player(hero).gold(), 4845);
    s.hero(hero).buy("item_slippers");
    assert_eq!(s.player(hero).gold(), 4705);
    // Lock Slippers before buying recipe -> does NOT auto-combine while locked!
    s.hero(hero).set_combine_lock("item_slippers", true);
    s.hero(hero).buy("item_recipe_wraith_band");
    assert_eq!(s.player(hero).gold(), 4495);
    assert!(!s.view(hero).has_item("item_wraith_band"));
    assert!(s.view(hero).has_item("item_recipe_wraith_band"));

    // Unlock Slippers -> combines immediately into Wraith Band!
    s.hero(hero).set_combine_lock("item_slippers", false);
    s.wait_for_item(hero, "item_wraith_band", 1.s());
    assert!(!s.view(hero).has_item("item_circlet"));
    assert!(!s.view(hero).has_item("item_slippers"));
    assert!(!s.view(hero).has_item("item_recipe_wraith_band"));
    assert_eq!(s.view(hero).armor, Fixed::from_ratio(35, 4));

    // Disassemble within 10s grace window returns Circlet + Slippers + Recipe (locked)!
    s.advance(2.s());
    s.hero(hero).disassemble("item_wraith_band");
    s.wait_for_item_gone(hero, "item_wraith_band", 1.s());
    assert!(s.view(hero).has_item("item_circlet"));
    assert!(s.view(hero).has_item("item_slippers"));
    assert!(s.view(hero).has_item("item_recipe_wraith_band"));
    // Unlock to re-combine, wait >10s -> disassemble rejected after grace window!
    s.hero(hero)
        .set_combine_lock("item_circlet", false)
        .set_combine_lock("item_slippers", false)
        .set_combine_lock("item_recipe_wraith_band", false);
    s.wait_for_item(hero, "item_wraith_band", 1.s());
    s.advance(11.s());
    let wb_slot = s.view(hero).item_slot("item_wraith_band");
    assert!(
        !s.hero(hero)
            .try_order(dotaoss_proto::Order::Disassemble { slot: wb_slot })
            .is_accepted()
    );
    // Sell after 10s refunds 50% of 505 -> 252 gold!
    let g_before_sell = s.player(hero).gold();
    s.hero(hero).sell("item_wraith_band");
    assert_eq!(s.player(hero).gold(), g_before_sell + 252);

    // Buying standalone recipe: 10s full refund (210) vs >10s 50% sellback (105).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_wraith_band");
    assert_eq!(g0 - s.player(hero).gold(), 210);
    s.advance(2.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_wraith_band");
    assert_eq!(s.player(hero).gold() - g1, 210);
    s.hero(hero).buy("item_recipe_wraith_band");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_wraith_band");
    assert_eq!(s.player(hero).gold() - g2, 105);

    // Stash combine when hero is outside shop, plus courier delivery combine.
    s.hero(hero)
        .at(ARENA_WEST)
        .buy("item_circlet")
        .buy("item_slippers")
        .buy("item_recipe_wraith_band");
    assert_eq!(
        s.player(hero).stash_item_ids(),
        vec![item("item_wraith_band")]
    );
    s.hero(hero).sell("item_wraith_band");

    s.hero(hero).at(home).buy("item_circlet");
    s.hero(hero)
        .at(ARENA_WEST)
        .buy("item_slippers")
        .buy("item_recipe_wraith_band");
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier picked up parts", |s| {
        s.unit_view(cour).has_item("item_slippers")
    });
    s.unit(cour).at(arena_east(-120));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, "item_wraith_band", 5.s());
}

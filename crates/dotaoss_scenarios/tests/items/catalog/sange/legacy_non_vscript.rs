//! Non-VScript shop, recipe cost, lock-combine, disassemble, and sellback coverage for
//! Sange (`item_sange`) and Recipe: Sange (`item_recipe_sange`, build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn sange_recipe_cost_2000_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);

    // Exact costs: Ogre Axe (1000) + Belt of Strength (450) + Recipe: Sange (550) = 2000.
    s.set_unreliable_gold(hero, 3000);
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ogre_axe")
        .set_combine_lock("item_ogre_axe", true)
        .buy("item_belt_of_strength")
        .buy("item_recipe_sange");
    assert_eq!(g0 - s.player(hero).gold(), 2000);
    assert!(!s.view(hero).has_item("item_sange"));
    s.hero(hero)
        .try_use_item("item_recipe_sange")
        .expect_rejected(RejectReason::NotCastable);

    s.hero(hero).set_combine_lock("item_ogre_axe", false);
    assert!(s.view(hero).has_item("item_sange"));
    assert!(!s.view(hero).has_item("item_recipe_sange"));

    // Within 10s grace window: disassembles; after 10s: NotDisassemblable.
    s.advance(3.s());
    s.hero(hero).disassemble("item_sange");
    assert!(s.view(hero).has_item("item_ogre_axe"));
    assert!(s.view(hero).has_item("item_belt_of_strength"));
    assert!(s.view(hero).has_item("item_recipe_sange"));

    s.hero(hero)
        .set_combine_lock("item_ogre_axe", false)
        .set_combine_lock("item_belt_of_strength", false)
        .set_combine_lock("item_recipe_sange", false);
    assert!(s.view(hero).has_item("item_sange"));

    s.advance(11.s());
    let slot = s.view(hero).item_slot(item("item_sange"));
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 1000 gold.
    let before_sell = s.player(hero).gold();
    s.hero(hero).sell("item_sange");
    assert_eq!(s.player(hero).gold() - before_sell, 1000);

    // Standalone Recipe: Sange sells for 550 within 10s, 275 after 10s.
    s.set_unreliable_gold(hero, 1500);
    s.hero(hero).buy("item_recipe_sange");
    s.advance(2.s());
    let g_full = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_sange");
    assert_eq!(s.player(hero).gold() - g_full, 550);

    s.hero(hero).buy("item_recipe_sange");
    s.advance(11.s());
    let g_half = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_sange");
    assert_eq!(s.player(hero).gold() - g_half, 275);
}

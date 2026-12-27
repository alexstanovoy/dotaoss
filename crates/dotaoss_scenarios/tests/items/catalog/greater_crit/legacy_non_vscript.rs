//! Non-VScript shop, recipe cost, lock-combine, disassemble, and sellback coverage for
//! Daedalus (`item_greater_crit`) and Recipe: Daedalus (`item_recipe_greater_crit`, build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn greater_crit_recipe_cost_5200_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    // Exact costs: Crystalys (2000 Home) + Demon Edge (2200 Secret) + Recipe (1000 Home) = 5200.
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 6000);
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_lesser_crit")
        .set_combine_lock("item_lesser_crit", true)
        .buy("item_recipe_greater_crit");
    assert_eq!(g0 - s.player(hero).gold(), 3000);
    // Standalone recipe cannot be used.
    s.hero(hero)
        .try_use_item("item_recipe_greater_crit")
        .expect_rejected(RejectReason::NotCastable);

    let g1 = s.player(hero).gold();
    s.hero(hero).at(secret).buy("item_demon_edge");
    assert_eq!(g1 - s.player(hero).gold(), 2200);
    assert!(!s.view(hero).has_item("item_greater_crit"));

    // Unlock Crystalys -> auto-combines into Daedalus.
    s.hero(hero).set_combine_lock("item_lesser_crit", false);
    assert!(s.view(hero).has_item("item_greater_crit"));
    assert!(!s.view(hero).has_item("item_recipe_greater_crit"));

    // Disassemble within 10s returns all 3 parts; after 10s rejected NotDisassemblable.
    s.advance(3.s());
    s.hero(hero).disassemble("item_greater_crit");
    assert!(s.view(hero).has_item("item_lesser_crit"));
    assert!(s.view(hero).has_item("item_demon_edge"));
    assert!(s.view(hero).has_item("item_recipe_greater_crit"));

    s.hero(hero)
        .set_combine_lock("item_lesser_crit", false)
        .set_combine_lock("item_demon_edge", false)
        .set_combine_lock("item_recipe_greater_crit", false);
    assert!(s.view(hero).has_item("item_greater_crit"));

    s.advance(11.s());
    let slot = s.view(hero).item_slot(item("item_greater_crit"));
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback after 10s = 2600 gold.
    let before_sell = s.player(hero).gold();
    s.hero(hero).sell("item_greater_crit");
    assert_eq!(s.player(hero).gold() - before_sell, 2600);

    // Standalone Recipe: Daedalus sells for 1000 within 10s, 500 after 10s.
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 2000);
    s.hero(hero).buy("item_recipe_greater_crit");
    s.advance(2.s());
    let g_full = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_greater_crit");
    assert_eq!(s.player(hero).gold() - g_full, 1000);

    s.hero(hero).buy("item_recipe_greater_crit");
    s.advance(11.s());
    let g_half = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_greater_crit");
    assert_eq!(s.player(hero).gold() - g_half, 500);
}

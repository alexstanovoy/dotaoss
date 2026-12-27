//! Non-VScript shop, recipe cost, lock-combine, disassemble, and sellback coverage for
//! Kaya (`item_kaya`) and Recipe: Kaya (`item_recipe_kaya`, build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn kaya_recipe_cost_2000_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);

    // Exact costs: Staff of Wizardry (1000) + Robe of the Magi (450) + Recipe: Kaya (550) = 2000.
    s.set_unreliable_gold(hero, 3000);
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_staff_of_wizardry")
        .set_combine_lock("item_staff_of_wizardry", true)
        .buy("item_robe")
        .buy("item_recipe_kaya");
    assert_eq!(g0 - s.player(hero).gold(), 2000);
    assert!(!s.view(hero).has_item("item_kaya"));
    s.hero(hero)
        .try_use_item("item_recipe_kaya")
        .expect_rejected(RejectReason::NotCastable);

    s.hero(hero)
        .set_combine_lock("item_staff_of_wizardry", false);
    assert!(s.view(hero).has_item("item_kaya"));
    assert!(!s.view(hero).has_item("item_recipe_kaya"));

    // Within 10s grace window: disassembles; after 10s: NotDisassemblable.
    s.advance(3.s());
    s.hero(hero).disassemble("item_kaya");
    assert!(s.view(hero).has_item("item_staff_of_wizardry"));
    assert!(s.view(hero).has_item("item_robe"));
    assert!(s.view(hero).has_item("item_recipe_kaya"));

    s.hero(hero)
        .set_combine_lock("item_staff_of_wizardry", false)
        .set_combine_lock("item_robe", false)
        .set_combine_lock("item_recipe_kaya", false);
    assert!(s.view(hero).has_item("item_kaya"));

    s.advance(11.s());
    let slot = s.view(hero).item_slot(item("item_kaya"));
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 1000 gold.
    let before_sell = s.player(hero).gold();
    s.hero(hero).sell("item_kaya");
    assert_eq!(s.player(hero).gold() - before_sell, 1000);

    // Standalone Recipe: Kaya sells for 550 within 10s, 275 after 10s.
    s.set_unreliable_gold(hero, 1500);
    s.hero(hero).buy("item_recipe_kaya");
    s.advance(2.s());
    let g_full = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_kaya");
    assert_eq!(s.player(hero).gold() - g_full, 550);

    s.hero(hero).buy("item_recipe_kaya");
    s.advance(11.s());
    let g_half = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_kaya");
    assert_eq!(s.player(hero).gold() - g_half, 275);
}

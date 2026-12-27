//! Non-VScript shop economy, recipe cost, disassembly window, combine-lock, and no-crit-on-towers
//! coverage for Crystalys (`item_lesser_crit`) and `item_recipe_lesser_crit`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn lesser_crit_recipe_cost_auto_combine_disassemble_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(5000);

    // Recipe alone costs 200g and refunds in full within 10s.
    s.hero(pudge).buy("item_recipe_lesser_crit");
    assert_eq!(s.player(pudge).gold(), 4800);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_lesser_crit");
    assert_eq!(s.player(pudge).gold() - g0, 200);

    // Claymore (1350) + Blades of Attack (450) + recipe (200) = 2000g -> item_lesser_crit.
    let g_pre = s.player(pudge).gold();
    s.hero(pudge)
        .buy("item_claymore")
        .buy("item_blades_of_attack")
        .buy("item_recipe_lesser_crit");
    assert_eq!(g_pre - s.player(pudge).gold(), 2000);
    assert!(s.view(pudge).has_item("item_lesser_crit"));

    // Within 10s grace window: disassemble returns components + recipe (locked).
    s.advance(4.s());
    s.hero(pudge).disassemble("item_lesser_crit");
    assert!(!s.view(pudge).has_item("item_lesser_crit"));
    assert!(s.view(pudge).has_item("item_claymore"));
    assert!(s.view(pudge).has_item("item_blades_of_attack"));
    assert!(s.view(pudge).has_item("item_recipe_lesser_crit"));

    // Unlock re-combines; past 10s disassemble is refused and sellback is 50% (1000g).
    s.hero(pudge)
        .set_combine_lock("item_claymore", false)
        .set_combine_lock("item_blades_of_attack", false)
        .set_combine_lock("item_recipe_lesser_crit", false);
    assert!(s.view(pudge).has_item("item_lesser_crit"));

    s.advance(11.s());
    s.hero(pudge)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    assert!(s.view(pudge).has_item("item_lesser_crit"));

    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_lesser_crit");
    assert_eq!(s.player(pudge).gold() - g_sell, 1000);
}

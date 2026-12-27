//! Non-VScript shop economy, recipe cost, disassembly window, and combine-lock coverage for Skull
//! Basher (`item_basher`) and `item_recipe_basher`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn basher_recipe_cost_auto_combine_disassemble_window_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(8000);

    // Recipe alone costs 825g and refunds in full within 10s.
    s.hero(pudge).buy("item_recipe_basher");
    assert_eq!(s.player(pudge).gold(), 7175);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_basher");
    assert_eq!(s.player(pudge).gold() - g0, 825);

    // Mithril Hammer (1600) + Belt of Strength (450) + recipe (825) = 2875g -> item_basher.
    let g_pre = s.player(pudge).gold();
    s.hero(pudge)
        .buy("item_mithril_hammer")
        .buy("item_belt_of_strength")
        .buy("item_recipe_basher");
    assert_eq!(g_pre - s.player(pudge).gold(), 2875);
    assert!(s.view(pudge).has_item("item_basher"));

    // Within 10s grace window: disassemble returns components + recipe (locked).
    s.advance(4.s());
    s.hero(pudge).disassemble("item_basher");
    assert!(!s.view(pudge).has_item("item_basher"));
    assert!(s.view(pudge).has_item("item_mithril_hammer"));
    assert!(s.view(pudge).has_item("item_belt_of_strength"));
    assert!(s.view(pudge).has_item("item_recipe_basher"));

    // Unlocking re-combines into Basher; past 10s disassemble is refused and sellback is 50% (1437g).
    s.hero(pudge)
        .set_combine_lock("item_mithril_hammer", false)
        .set_combine_lock("item_belt_of_strength", false)
        .set_combine_lock("item_recipe_basher", false);
    assert!(s.view(pudge).has_item("item_basher"));

    s.advance(11.s());
    s.hero(pudge)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    assert!(s.view(pudge).has_item("item_basher"));

    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_basher");
    assert_eq!(s.player(pudge).gold() - g_sell, 1437);
}

//! Non-VScript shop economy, recipe cost, disassembly window, and combine-lock coverage for Soul
//! Ring (`item_soul_ring`) and `item_recipe_soul_ring`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn soul_ring_recipe_cost_auto_combine_disassemble_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(4000);

    // Recipe alone costs 350g and refunds in full within 10s.
    s.hero(pudge).buy("item_recipe_soul_ring");
    assert_eq!(s.player(pudge).gold(), 3650);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_soul_ring");
    assert_eq!(s.player(pudge).gold() - g0, 350);

    // Ring of Protection (175) + 2x Gauntlets of Strength (280) + recipe (350) = 805g -> item_soul_ring.
    s.hero(pudge)
        .buy("item_ring_of_protection")
        .buy("item_gauntlets")
        .buy("item_gauntlets")
        .buy("item_recipe_soul_ring");
    assert!(s.view(pudge).has_item("item_soul_ring"));

    // Within 10s grace window: disassemble returns components + recipe (locked).
    s.advance(4.s());
    s.hero(pudge).disassemble("item_soul_ring");
    assert!(!s.view(pudge).has_item("item_soul_ring"));
    assert!(s.view(pudge).has_item("item_ring_of_protection"));
    assert!(s.view(pudge).has_item("item_gauntlets"));
    assert!(s.view(pudge).has_item("item_recipe_soul_ring"));

    // Unlock all inventory slots so both Gauntlets + Ring of Protection + recipe re-combine;
    // past 10s disassemble is refused and sellback is 50% of 805g = 402g.
    for i in 0..6 {
        s.hero(pudge)
            .try_order(Order::SetCombineLock {
                slot: ItemSlot::new(i).expect("slot"),
                locked: false,
            })
            .allow_rejected();
    }
    assert!(s.view(pudge).has_item("item_soul_ring"));

    s.advance(11.s());
    s.hero(pudge)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_soul_ring");
    assert_eq!(s.player(pudge).gold() - g_sell, 402);
}

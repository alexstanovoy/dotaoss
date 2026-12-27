//! Non-VScript shop economy, recipe cost, disassembly, and combine-lock coverage for Headdress
//! (`item_headdress`) and `item_recipe_headdress`.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn headdress_recipe_cost_auto_combine_disassemble_window_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(3000);

    // Recipe alone costs 250g; Ring of Regen costs 175g; total = 425g.
    s.hero(pudge).buy("item_recipe_headdress");
    assert_eq!(s.player(pudge).gold(), 2750);
    // Standalone recipe full refund within 10s.
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_headdress");
    assert_eq!(s.player(pudge).gold() - g0, 250);

    // Buy Ring of Regen (175) + recipe (250) -> auto-combines into Headdress (425 total).
    let g_pre = s.player(pudge).gold();
    s.hero(pudge)
        .buy("item_ring_of_regen")
        .buy("item_recipe_headdress");
    assert_eq!(g_pre - s.player(pudge).gold(), 425);
    assert!(s.view(pudge).has_item("item_headdress"));

    // Within 10s window: disassemble returns Ring of Regen + recipe, both combine-locked.
    s.advance(4.s());
    s.hero(pudge).disassemble("item_headdress");
    assert!(!s.view(pudge).has_item("item_headdress"));
    assert!(s.view(pudge).has_item("item_ring_of_regen"));
    assert!(s.view(pudge).has_item("item_recipe_headdress"));

    // Unlocking re-combines into Headdress; past 10s disassemble is refused and sellback is 50% (212g).
    s.hero(pudge)
        .set_combine_lock("item_ring_of_regen", false)
        .set_combine_lock("item_recipe_headdress", false);
    assert!(s.view(pudge).has_item("item_headdress"));

    s.advance(11.s());
    s.hero(pudge)
        .try_order(dotaoss_proto::Order::Disassemble {
            slot: dotaoss_proto::ItemSlot::of::<0>(),
        })
        .expect_rejected(dotaoss_proto::RejectReason::NotDisassemblable);
    assert!(s.view(pudge).has_item("item_headdress"));

    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_headdress");
    assert_eq!(s.player(pudge).gold() - g_sell, 212);
}

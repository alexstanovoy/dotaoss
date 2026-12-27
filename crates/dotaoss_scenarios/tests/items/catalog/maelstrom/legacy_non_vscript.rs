//! Non-VScript shop economy, recipe cost, disassembly window, and combine-lock coverage for
//! Maelstrom (`item_maelstrom`) and `item_recipe_maelstrom`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn maelstrom_recipe_cost_auto_combine_disassemble_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(8000);

    // Recipe alone costs 900g and refunds in full within 10s.
    s.hero(pudge).buy("item_recipe_maelstrom");
    assert_eq!(s.player(pudge).gold(), 7100);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_maelstrom");
    assert_eq!(s.player(pudge).gold() - g0, 900);

    // Mithril Hammer (1600) + Gloves of Haste (450) + recipe (900) = 2950g -> item_maelstrom.
    let g_pre = s.player(pudge).gold();
    s.hero(pudge)
        .buy("item_mithril_hammer")
        .buy("item_gloves")
        .buy("item_recipe_maelstrom");
    assert_eq!(g_pre - s.player(pudge).gold(), 2950);
    assert!(s.view(pudge).has_item("item_maelstrom"));

    // Within 10s grace window: disassemble returns components + recipe (locked).
    s.advance(4.s());
    s.hero(pudge).disassemble("item_maelstrom");
    assert!(!s.view(pudge).has_item("item_maelstrom"));
    assert!(s.view(pudge).has_item("item_mithril_hammer"));
    assert!(s.view(pudge).has_item("item_gloves"));
    assert!(s.view(pudge).has_item("item_recipe_maelstrom"));

    // Unlock re-combines; past 10s disassemble is refused and sellback is 50% (1475g).
    s.hero(pudge)
        .set_combine_lock("item_mithril_hammer", false)
        .set_combine_lock("item_gloves", false)
        .set_combine_lock("item_recipe_maelstrom", false);
    assert!(s.view(pudge).has_item("item_maelstrom"));

    s.advance(11.s());
    s.hero(pudge)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    assert!(s.view(pudge).has_item("item_maelstrom"));

    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_maelstrom");
    assert_eq!(s.player(pudge).gold() - g_sell, 1475);
}

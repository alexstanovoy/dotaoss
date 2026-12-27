//! Non-VScript shop economy, recipe cost, disassembly window, and combine-lock coverage for Black
//! King Bar (`item_black_king_bar`) and `item_recipe_black_king_bar`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn black_king_bar_recipe_cost_auto_combine_disassemble_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(10000);

    // Recipe alone costs 1450g and refunds in full within 10s.
    s.hero(pudge).buy("item_recipe_black_king_bar");
    assert_eq!(s.player(pudge).gold(), 8550);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_black_king_bar");
    assert_eq!(s.player(pudge).gold() - g0, 1450);

    // Mithril Hammer (1600) + Ogre Axe (1000) + recipe (1450) = 4050g -> item_black_king_bar.
    s.hero(pudge)
        .buy("item_mithril_hammer")
        .buy("item_ogre_axe")
        .buy("item_recipe_black_king_bar");
    assert!(s.view(pudge).has_item("item_black_king_bar"));

    // Within 10s grace window: disassemble returns components + recipe (locked).
    s.advance(4.s());
    s.hero(pudge).disassemble("item_black_king_bar");
    assert!(!s.view(pudge).has_item("item_black_king_bar"));
    assert!(s.view(pudge).has_item("item_mithril_hammer"));
    assert!(s.view(pudge).has_item("item_ogre_axe"));
    assert!(s.view(pudge).has_item("item_recipe_black_king_bar"));

    // Unlock re-combines; past 10s disassemble is refused and sellback is 50% (2025g).
    s.hero(pudge)
        .set_combine_lock("item_mithril_hammer", false)
        .set_combine_lock("item_ogre_axe", false)
        .set_combine_lock("item_recipe_black_king_bar", false);
    assert!(s.view(pudge).has_item("item_black_king_bar"));

    s.advance(11.s());
    s.hero(pudge)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    assert!(s.view(pudge).has_item("item_black_king_bar"));

    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_black_king_bar");
    assert_eq!(s.player(pudge).gold() - g_sell, 2025);
}

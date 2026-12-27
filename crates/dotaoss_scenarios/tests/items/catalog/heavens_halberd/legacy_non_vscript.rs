//! Non-VScript shop economy & disassembly tests for Heaven's Halberd
//! (`item_heavens_halberd` + `item_recipe_heavens_halberd`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold/sellback accounting, and `Order::Disassemble` are
//! not replayable in VScript oracle.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn heavens_halberd_shop_recipe_cost_sellback_and_disassemble_window() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(5000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 5000);

    // Exact sum: Ogre Axe (1000) + Helm of Iron Will (975) + Recipe (425) = 2400g.
    let before = s.player(lion).gold();
    s.hero(lion)
        .buy("item_ogre_axe")
        .buy("item_helm_of_iron_will")
        .buy("item_recipe_heavens_halberd");
    assert!(s.view(lion).has_item("item_heavens_halberd"));
    assert_eq!(before - s.player(lion).gold(), 2400);

    // Disassemble within 10s grace window returns all 3 parts (combine-locked).
    s.hero(lion).disassemble("item_heavens_halberd");
    assert!(!s.view(lion).has_item("item_heavens_halberd"));
    assert!(s.view(lion).has_item("item_ogre_axe"));
    assert!(s.view(lion).has_item("item_helm_of_iron_will"));
    assert!(s.view(lion).has_item("item_recipe_heavens_halberd"));

    // Unlock to re-combine, wait >10s -> disassembly refused & 50% sellback = 1200g.
    s.hero(lion)
        .set_combine_lock("item_ogre_axe", false)
        .set_combine_lock("item_helm_of_iron_will", false)
        .set_combine_lock("item_recipe_heavens_halberd", false);
    assert!(s.view(lion).has_item("item_heavens_halberd"));
    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let before_sell = s.player(lion).gold();
    s.hero(lion).sell("item_heavens_halberd");
    assert_eq!(s.player(lion).gold() - before_sell, 1200);
}

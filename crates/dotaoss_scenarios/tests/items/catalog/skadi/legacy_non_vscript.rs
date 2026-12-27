//! Economy, 0-cost implicit recipe auto-combine, sellback, and disassemble-window tests for
//! Eye of Skadi (`item_skadi`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn skadi_shop_implicit_recipe_cost_sellback_and_disassemble_window() {
    // 0-cost implicit recipe: 2x item_ultimate_orb (2800 * 2 = 5600, Secret Shop) +
    //                         item_orb_of_frost (300) = 5900.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1).gold(10000)])
        .at_game_time(1)
        .passive()
        .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    s.hero(lion).at(secret);
    let g0 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_ultimate_orb")
        .buy("item_ultimate_orb");
    assert_eq!(g0 - s.player(lion).gold(), 5600);

    s.hero(lion).at(fountain);
    let g1 = s.player(lion).gold();
    s.hero(lion).buy("item_orb_of_frost");
    assert_eq!(g1 - s.player(lion).gold(), 300);
    assert!(s.view(lion).has_item("item_skadi"));

    // Within 10s grace window: disassembling returns 2x Ultimate Orb + Orb of Frost.
    s.hero(lion).disassemble("item_skadi");
    assert!(!s.view(lion).has_item("item_skadi"));
    assert!(s.view(lion).has_item("item_ultimate_orb"));
    assert!(s.view(lion).has_item("item_orb_of_frost"));

    // Unlock all 3 component slots by index (since two Ultimate Orbs share key) -> re-combines!
    for i in 0..3 {
        s.hero(lion).order(Order::SetCombineLock {
            slot: ItemSlot::new(i).expect("slot"),
            locked: false,
        });
    }
    assert!(s.view(lion).has_item("item_skadi"));

    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(lion).gold();
    s.hero(lion).sell("item_skadi");
    assert_eq!(s.player(lion).gold() - g_sell, 2950);
}

//! Non-VScript implicit recipe, shop economy, lock-combine, and disassembly tests for
//! Orb of Corrosion (`item_orb_of_corrosion`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn orb_of_corrosion_implicit_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);

    // 1. Implicit 0g recipe: Orb of Frost (300) + Blight Stone (300) + 2x Slippers (280) = 880g.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_orb_of_frost")
        .buy("item_blight_stone")
        .buy("item_slippers");
    s.hero(hero).set_combine_lock("item_blight_stone", true);
    s.hero(hero).buy("item_slippers");
    assert_eq!(g0 - s.player(hero).gold(), 880);
    assert!(!s.view(hero).has_item("item_orb_of_corrosion"));

    s.hero(hero).set_combine_lock("item_blight_stone", false);
    assert!(s.view(hero).has_item("item_orb_of_corrosion"));

    // 2. Disassemble within 10s grace window returns components.
    s.hero(hero).disassemble("item_orb_of_corrosion");
    assert!(s.view(hero).has_item("item_orb_of_frost"));
    assert!(s.view(hero).has_item("item_blight_stone"));
    assert!(s.view(hero).has_item("item_slippers"));
    for idx in 0..6 {
        let slot = ItemSlot::new(idx).expect("slot");
        if s.view(hero)
            .item_in(slot)
            .is_some_and(|it| it.locked == Some(true))
        {
            s.hero(hero)
                .try_order(Order::SetCombineLock {
                    slot,
                    locked: false,
                })
                .expect_accepted();
        }
    }
    assert!(s.view(hero).has_item("item_orb_of_corrosion"));

    // 3. After 10s grace window: not disassemblable, 50% sellback (440g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_orb_of_corrosion");
    assert_eq!(s.player(hero).gold() - g1, 440);
}

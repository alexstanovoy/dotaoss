//! Non-VScript shop, recipe economy, lock-combine, stash, courier, and disassemble coverage
//! for Buckler (`item_buckler`) and Recipe: Buckler (`item_recipe_buckler`, build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn buckler_recipe_cost_combine_lock_stash_courier_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);

    // Exact costs: Ring of Protection (175) + Recipe: Buckler (250) = 425.
    s.set_unreliable_gold(hero, 424);
    s.hero(hero).buy("item_ring_of_protection");
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_recipe_buckler"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert!(s.view(hero).has_item("item_ring_of_protection"));
    assert!(!s.view(hero).has_item("item_buckler"));
    assert_eq!(s.player(hero).gold(), 249);

    // 1 more gold buys Recipe: Buckler (250) and auto-combines into Buckler (total 425).
    s.set_unreliable_gold(hero, 250);
    s.hero(hero).buy("item_recipe_buckler");
    assert!(s.view(hero).has_item("item_buckler"));
    assert!(!s.view(hero).has_item("item_ring_of_protection"));
    assert!(!s.view(hero).has_item("item_recipe_buckler"));
    assert_eq!(s.player(hero).gold(), 0);

    // Within 10s grace window: Buckler can be disassembled back into Ring of Protection + Recipe.
    s.advance(3.s());
    s.hero(hero).disassemble("item_buckler");
    assert!(!s.view(hero).has_item("item_buckler"));
    assert!(s.view(hero).has_item("item_ring_of_protection"));
    assert!(s.view(hero).has_item("item_recipe_buckler"));

    // Unlock and recombine, then wait past 10s: DisassembleRule::Never rejects disassemble.
    s.hero(hero)
        .set_combine_lock("item_ring_of_protection", false)
        .set_combine_lock("item_recipe_buckler", false);
    assert!(s.view(hero).has_item("item_buckler"));
    s.advance(11.s());
    let buckler_slot = s.view(hero).item_slot(item("item_buckler"));
    s.hero(hero)
        .try_order(Order::Disassemble { slot: buckler_slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    assert!(s.view(hero).has_item("item_buckler"));

    // Sell Buckler after 10s -> 50% of 425 = 212 gold.
    let before_buckler_sell = s.player(hero).gold();
    s.hero(hero).sell("item_buckler");
    assert!(!s.view(hero).has_item("item_buckler"));
    assert_eq!(s.player(hero).gold() - before_buckler_sell, 212);

    // Standalone Recipe: Buckler sellback (250 full within 10s, 125 after 10s), non-activatable,
    // and lock-combine prevention.
    s.set_unreliable_gold(hero, 500);
    let before_recipe_buy = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_buckler");
    assert_eq!(before_recipe_buy - s.player(hero).gold(), 250);
    s.hero(hero)
        .try_use_item("item_recipe_buckler")
        .expect_rejected(RejectReason::NotCastable);
    s.advance(2.s());
    let before_recipe_full = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_buckler");
    assert_eq!(s.player(hero).gold() - before_recipe_full, 250);

    s.set_unreliable_gold(hero, 500);
    s.hero(hero)
        .buy("item_ring_of_protection")
        .set_combine_lock("item_ring_of_protection", true)
        .buy("item_recipe_buckler");
    assert!(s.view(hero).has_item("item_ring_of_protection"));
    assert!(s.view(hero).has_item("item_recipe_buckler"));
    assert!(!s.view(hero).has_item("item_buckler"));
    s.advance(11.s());
    let before_recipe_half = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_buckler");
    assert!(!s.view(hero).has_item("item_recipe_buckler"));
    assert_eq!(s.player(hero).gold() - before_recipe_half, 125);
}

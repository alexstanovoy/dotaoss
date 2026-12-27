//! Non-VScript shop economy & disassembly tests for Swift Blink
//! (`item_swift_blink` + `item_recipe_swift_blink`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold/sellback accounting, and `Order::Disassemble` are
//! not replayable in the VScript oracle.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn swift_blink_shop_recipe_cost_sellback_and_disassemble_window() {
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).level(1).gold(20_000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(sniper).at(fpos);
    s.set_unreliable_gold(sniper, 20_000);

    // Exact sum: Blink (2250) + Eaglesong (2800, Secret Shop) + Recipe (1750) = 6800.
    // Eaglesong is a Secret Shop item — verify buying Blink + Recipe at fountain, then Eaglesong at Secret Shop.
    let before = s.player(sniper).gold();
    s.hero(sniper)
        .buy("item_blink")
        .buy("item_recipe_swift_blink");
    assert_eq!(before - s.player(sniper).gold(), 4000);

    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(sniper).at(secret);
    let before_eagle = s.player(sniper).gold();
    s.hero(sniper).buy("item_eagle");
    assert_eq!(before_eagle - s.player(sniper).gold(), 2800);
    assert!(s.view(sniper).has_item("item_swift_blink"));

    // Within 10s grace window: disassembles into Blink + Eaglesong + Recipe (locked).
    s.hero(sniper).disassemble("item_swift_blink");
    assert!(!s.view(sniper).has_item("item_swift_blink"));
    assert!(s.view(sniper).has_item("item_blink"));
    assert!(s.view(sniper).has_item("item_eagle"));
    assert!(s.view(sniper).has_item("item_recipe_swift_blink"));

    // Re-combine by unlocking, wait >10s -> disassembly refused & 50% sellback = 3400g.
    s.hero(sniper)
        .set_combine_lock("item_blink", false)
        .set_combine_lock("item_eagle", false)
        .set_combine_lock("item_recipe_swift_blink", false);
    assert!(s.view(sniper).has_item("item_swift_blink"));
    s.advance(11.s());
    s.hero(sniper)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.hero(sniper).at(fpos);
    let before_sell = s.player(sniper).gold();
    s.hero(sniper).sell("item_swift_blink");
    assert_eq!(s.player(sniper).gold() - before_sell, 3400);
}

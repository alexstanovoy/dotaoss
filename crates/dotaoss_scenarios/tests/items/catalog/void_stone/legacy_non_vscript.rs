//! Non-VScript Secret Shop, sellback, and Perseverance disassembly coverage for Void Stone
//! (`item_void_stone`, Dota 7.42a build 7029).
//!
//! Uses `Order::Buy`, `Order::Disassemble`, and `PlayerSnap::gold()`, outside
//! `dotaoss_testkit`'s VScript oracle export.

use dotaoss_proto::{HeroId, ItemId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn void_stone_secret_shop_cost_700_sellback_and_perseverance_disassembly() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    // Home fountain rejects Secret Shop Void Stone.
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 700);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_void_stone"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    assert!(!s.view(hero).has_item("item_void_stone"));

    // Secret Shop rejects 699 gold, accepts 700 gold.
    s.hero(hero).at(secret);
    s.set_unreliable_gold(hero, 699);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_void_stone"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert!(!s.view(hero).has_item("item_void_stone"));

    s.set_unreliable_gold(hero, 700);
    s.hero(hero).buy("item_void_stone");
    assert!(s.view(hero).has_item("item_void_stone"));
    assert_eq!(s.player(hero).gold(), 0);

    // 10s full refund (700) vs >10s 50% sellback (350).
    s.advance(4.s());
    let before_full = s.player(hero).gold();
    s.hero(hero).sell("item_void_stone");
    assert_eq!(s.player(hero).gold() - before_full, 700);

    s.set_unreliable_gold(hero, 700);
    s.hero(hero).buy("item_void_stone");
    s.advance(11.s());
    let before_half = s.player(hero).gold();
    s.hero(hero).sell("item_void_stone");
    assert_eq!(s.player(hero).gold() - before_half, 350);

    // Combines with Ring of Health (700) into Perseverance (1400 total, 0 recipe),
    // which disassembles even after 10s grace window back into Ring of Health + Void Stone.
    s.set_unreliable_gold(hero, 1400);
    let before_pers = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ring_of_health")
        .buy("item_void_stone");
    assert!(s.view(hero).has_item(ItemId::PERSEVERANCE));
    assert_eq!(before_pers - s.player(hero).gold(), 1400);
    s.advance(12.s());
    s.hero(hero).disassemble(ItemId::PERSEVERANCE);
    assert!(!s.view(hero).has_item(ItemId::PERSEVERANCE));
    assert!(s.view(hero).has_item("item_ring_of_health"));
    assert!(s.view(hero).has_item("item_void_stone"));
}

//! Non-VScript shop economy & combine-lock coverage for Ogre Axe (`item_ogre_axe`, build 7029).
//!
//! Uses `Order::Buy`, `Order::SetCombineLock`, `Order::Disassemble`, and `PlayerSnap::gold()`,
//! outside `dotaoss_testkit`'s VScript oracle export.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn ogre_axe_shop_cost_1000_sellback_and_lock_combine_into_echo_sabre() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);

    // Exact 1000 gold cost; 999 rejected.
    s.set_unreliable_gold(hero, 999);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_ogre_axe"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert!(!s.view(hero).has_item("item_ogre_axe"));
    assert_eq!(s.player(hero).gold(), 999);

    // 10s full refund (1000) vs >10s 50% sellback (500).
    s.set_unreliable_gold(hero, 1000);
    s.hero(hero).buy("item_ogre_axe");
    assert!(s.view(hero).has_item("item_ogre_axe"));
    assert_eq!(s.player(hero).gold(), 0);
    s.advance(4.s());
    let before_full = s.player(hero).gold();
    s.hero(hero).sell("item_ogre_axe");
    assert_eq!(s.player(hero).gold() - before_full, 1000);

    s.set_unreliable_gold(hero, 1000);
    s.hero(hero).buy("item_ogre_axe");
    s.advance(11.s());
    let before_half = s.player(hero).gold();
    s.hero(hero).sell("item_ogre_axe");
    assert_eq!(s.player(hero).gold() - before_half, 500);

    // Combine lock prevents auto-combining Ogre Axe + Broadsword + Void Stone into Echo Sabre;
    // unlocking combines, and Echo Sabre can be disassembled back to its three components.
    let secret = s.secret_shop_pos(Team::Radiant);
    s.set_unreliable_gold(hero, 5000);
    s.hero(hero)
        .buy("item_ogre_axe")
        .set_combine_lock("item_ogre_axe", true)
        .buy("item_broadsword")
        .at(secret)
        .buy("item_void_stone");
    assert!(s.view(hero).has_item("item_ogre_axe"));
    assert!(s.view(hero).has_item("item_broadsword"));
    assert!(s.view(hero).has_item("item_void_stone"));
    assert!(!s.view(hero).has_item("item_echo_sabre"));

    s.hero(hero).set_combine_lock("item_ogre_axe", false);
    assert!(s.view(hero).has_item("item_echo_sabre"));
    assert!(!s.view(hero).has_item("item_ogre_axe"));

    s.hero(hero).disassemble("item_echo_sabre");
    assert!(!s.view(hero).has_item("item_echo_sabre"));
    assert!(s.view(hero).has_item("item_ogre_axe"));
    assert!(s.view(hero).has_item("item_broadsword"));
    assert!(s.view(hero).has_item("item_void_stone"));
}

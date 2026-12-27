//! Non-VScript shop, lock-combine, 10 s grace disassemble, and sellback tests for
//! Harpoon (`item_harpoon`, 0-cost recipe).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn harpoon_shop_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [tide, _]) = TestServer::fountain_duel(HeroId::TIDEHUNTER, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(tide).at(secret).set_gold(15_000);

    // Pre-horn (0 passive GPM): Echo Sabre (2700, needs Void Stone from Secret Shop) +
    // Dragon Lance (2000) = 4700 exact gold.
    let mut spent = 0i32;
    let g1 = s.player(tide).gold();
    s.hero(tide).buy("item_void_stone");
    spent += g1 - s.player(tide).gold();
    s.hero(tide).at(home);
    for part in ["item_ogre_axe", "item_broadsword"] {
        let g = s.player(tide).gold();
        s.hero(tide).buy(part);
        spent += g - s.player(tide).gold();
    }
    assert!(s.view(tide).has_item("item_echo_sabre"));
    s.hero(tide).set_combine_lock("item_echo_sabre", true);
    let g2 = s.player(tide).gold();
    s.hero(tide).buy("item_dragon_lance");
    spent += g2 - s.player(tide).gold();
    assert_eq!(spent, 4700);
    assert!(!s.view(tide).has_item("item_harpoon"));

    // Unlocking auto-combines into Harpoon.
    s.hero(tide).set_combine_lock("item_echo_sabre", false);
    s.advance(100.ms());
    assert!(s.view(tide).has_item("item_harpoon"));

    // Start match clock; disassemble succeeds inside 10 s grace window.
    s.start_game();
    s.advance(2.s());
    s.hero(tide).disassemble("item_harpoon");
    assert!(!s.view(tide).has_item("item_harpoon"));
    for part in ["item_echo_sabre", "item_dragon_lance"] {
        assert!(s.view(tide).has_item(part), "missing {part}");
        s.hero(tide).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(tide).has_item("item_harpoon"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (2350 gold).
    s.advance(11.s());
    let slot = s.view(tide).item_slot("item_harpoon");
    s.hero(tide)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(tide).gold();
    s.hero(tide).sell("item_harpoon");
    assert!((2350..=2351).contains(&(s.player(tide).gold() - g_pre)));
}

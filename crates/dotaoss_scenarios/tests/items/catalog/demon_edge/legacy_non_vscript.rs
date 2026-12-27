//! Non-VScript Secret Shop, cost, refund, sellback, courier buy, and disassembly tests for
//! Demon Edge (`item_demon_edge`).
//!
//! `dotaoss_testkit` VScript gaps: real shop/Secret Shop admission (`NotAtShop`), gold
//! balance/refund accounting, and `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn demon_edge_secret_shop_cost_refund_sellback_and_courier_purchase() {
    let (mut s, [sven, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    let cour = s.courier_unit(sven);
    s.hero(sven).at(home).set_gold(10_000);

    // Refused at main fountain shop because SecretShop = 1.
    s.hero(sven)
        .try_order(Order::Buy {
            item: item("item_demon_edge"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    // Succeeds at Secret Shop for 2200 gold.
    let g0 = s.player(sven).gold();
    s.hero(sven).at(secret).buy("item_demon_edge");
    assert_eq!(g0 - s.player(sven).gold(), 2200);
    assert!(s.view(sven).has_item("item_demon_edge"));

    // Cannot be disassembled.
    let slot = s.view(sven).item_slot("item_demon_edge");
    s.hero(sven)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Full 2200 gold refund within 10 s.
    s.advance(2.s());
    let g_pre = s.player(sven).gold();
    s.hero(sven).sell("item_demon_edge");
    assert_eq!(s.player(sven).gold() - g_pre, 2200);

    // Rebuy and sell after 10 s -> 50% sellback (1100 gold).
    s.hero(sven).buy("item_demon_edge");
    s.advance(11.s());
    let g_pre2 = s.player(sven).gold();
    s.hero(sven).sell("item_demon_edge");
    assert_eq!(s.player(sven).gold() - g_pre2, 1100);

    // Courier standing at Secret Shop can buy Demon Edge for hero standing at fountain.
    s.hero(sven).at(home);
    s.unit(cour).at(secret);
    s.advance(100.ms());
    let g1 = s.player(sven).gold();
    s.hero(sven).buy("item_demon_edge");
    assert_eq!(g1 - s.player(sven).gold(), 2200);
    assert!(s.unit_view(cour).has_item("item_demon_edge"));
}

//! Non-VScript shop economy & stock tests for Clarity (`item_clarity`).
//!
//! Kept separate because `Order::Buy`, `player().gold()`, and shop stock/restock timers are
//! outside VScript oracle export.

use dotaoss_proto::{HeroId, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn clarity_shop_cost_stock_restock_and_refund_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    // 60g per Clarity, initial stock 5 / max 5 -> buying 5 succeeds, 6th is out of stock.
    let g0 = s.player(hero).gold();
    for _ in 0..5 {
        s.hero(hero).buy("item_clarity");
    }
    assert_eq!(g0 - s.player(hero).gold(), 300);
    assert_eq!(s.view(hero).item_charges("item_clarity"), 5);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_clarity"),
        })
        .expect_rejected(RejectReason::OutOfStock);

    // 120s restock replenishes 1 stock.
    s.advance(121.s());
    s.hero(hero).buy("item_clarity");
    assert_eq!(s.view(hero).item_charges("item_clarity"), 6);

    // Selling after 10s refunds 50% (30g per charge -> wait: last bought charge had grace reset?
    // Test clean single purchase refund vs 50% sellback on a fresh hero).
    let (mut s2, [h2, _]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LINA);
    s2.start_game();
    s2.hero(h2).set_gold(5_000);
    s2.hero(h2).buy("item_clarity");
    let ga = s2.player(h2).gold();
    s2.hero(h2).sell("item_clarity");
    assert_eq!(s2.player(h2).gold() - ga, 60);

    s2.hero(h2).buy("item_clarity");
    s2.advance(11.s());
    let gb = s2.player(h2).gold();
    s2.hero(h2).sell("item_clarity");
    assert_eq!(s2.player(h2).gold() - gb, 30);
}

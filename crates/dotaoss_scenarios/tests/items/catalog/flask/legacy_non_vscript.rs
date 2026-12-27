//! Non-VScript shop economy & stock tests for Healing Salve (`item_flask`).
//!
//! Kept separate because `Order::Buy`, `player().gold()`, and shop stock/restock timers are
//! outside VScript oracle export.

use dotaoss_proto::{HeroId, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn flask_shop_cost_stock_restock_and_refund_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::AXE);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    let g0 = s.player(hero).gold();
    for _ in 0..5 {
        s.hero(hero).buy("item_flask");
    }
    assert_eq!(g0 - s.player(hero).gold(), 500);
    assert_eq!(s.view(hero).item_charges("item_flask"), 5);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_flask"),
        })
        .expect_rejected(RejectReason::OutOfStock);

    s.advance(121.s());
    s.hero(hero).buy("item_flask");
    assert_eq!(s.view(hero).item_charges("item_flask"), 6);

    let (mut s2, [h2, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::AXE);
    s2.start_game();
    s2.hero(h2).set_gold(5_000);
    s2.hero(h2).buy("item_flask");
    let ga = s2.player(h2).gold();
    s2.hero(h2).sell("item_flask");
    assert_eq!(s2.player(h2).gold() - ga, 100);

    s2.hero(h2).buy("item_flask");
    s2.advance(11.s());
    let gb = s2.player(h2).gold();
    s2.hero(h2).sell("item_flask");
    assert_eq!(s2.player(h2).gold() - gb, 50);
}

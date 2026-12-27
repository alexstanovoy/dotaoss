//! Non-VScript shop economy tests for Platemail (`item_platemail`).
//!
//! Kept separate because `Order::Buy`, `player().gold()`, and Secret Shop zone admission are
//! outside VScript oracle export.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn platemail_secret_shop_only_cost_refund_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::AXE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(10_000);

    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_platemail"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(secret);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_platemail");
    assert_eq!(g0 - s.player(hero).gold(), 1400);
    assert!(s.view(hero).has_item("item_platemail"));

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_platemail");
    assert_eq!(s.player(hero).gold() - g1, 1400);

    s.hero(hero).buy("item_platemail");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_platemail");
    assert_eq!(s.player(hero).gold() - g2, 700);
}
